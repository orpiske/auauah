//! The state of all the bots, kept in memory, and the loop that reads it.

use crate::{
    amaru_bot, attention,
    client::{self, Reading, Refused},
    github::{self, GitHub, GitHubView, Taken},
    metrics::{Insights, Period},
    pulls::{Pulls, PullsView},
    settings::Settings,
};
use anyhow::Result;
use chrono::{DateTime, TimeDelta, Utc};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// How often `amaru-bot` is asked which bots there are.
const DISCOVERY: Duration = Duration::from_secs(30);
/// How long a bot may not answer before the person has to look. A restart or
/// an update takes less.
const SILENCE: TimeDelta = TimeDelta::minutes(10);
const RUNNING: &str = "running";

/// Where a bot is, from `amaru-bot` or the settings file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    /// The container's state.
    state: String,
    url: Option<String>,
    image: Option<String>,
    /// Whether `amaru-bot` knows the bot, and so its token.
    local: bool,
}

#[derive(Clone, Debug)]
struct Bot {
    found: Found,
    token: Option<String>,
    /// The last good read, kept while the bot does not answer.
    last: Option<(DateTime<Utc>, Reading)>,
    /// Why the newest read failed.
    error: Option<String>,
    /// When the first of the failed reads was.
    failing_since: Option<DateTime<Utc>>,
}

impl Bot {
    const fn new(found: Found, token: Option<String>) -> Self {
        Self {
            found,
            token,
            last: None,
            error: None,
            failing_since: None,
        }
    }
}

#[derive(Debug, Default)]
struct State {
    bots: BTreeMap<String, Bot>,
    /// When the bots were last looked for, successfully or not.
    looked: Option<Instant>,
    discovery_error: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Its container does not run.
    Stopped,
    /// It has not been read yet.
    Connecting,
    /// It runs and did not answer the newest read.
    Offline,
    NeedsSetup,
    NeedsSignIn,
    Working,
    Idle,
}

/// A bot as the page shows it.
#[derive(Clone, Debug, Serialize)]
pub struct BotView {
    pub name: String,
    pub status: Status,
    pub error: Option<String>,
    pub url: Option<String>,
    pub image: Option<String>,
    pub seen_at: Option<DateTime<Utc>>,
    pub version: Option<String>,
    pub revision: Option<String>,
    pub repos: Vec<String>,
    /// Signed-out agents that keep the bot from working.
    pub sign_in: Vec<String>,
    /// The tickets it works on now.
    pub working: Vec<client::Ticket>,
    pub queued: usize,
    pub in_review: usize,
    pub blocked: usize,
}

#[derive(Debug, Serialize)]
pub struct FleetView {
    pub ready: bool,
    pub discovery_error: Option<String>,
    pub attention: Vec<attention::Item>,
    pub bots: Vec<BotView>,
    /// `None` when the settings turn it off.
    pub github: Option<GitHubView>,
    /// `None` too when the settings turn GitHub off.
    pub pulls: Option<PullsView>,
}

#[derive(Debug)]
pub struct Fleet {
    settings: Settings,
    http: reqwest::Client,
    state: Mutex<State>,
    github: Option<GitHub>,
    pulls: Pulls,
}

impl Fleet {
    pub fn new(settings: Settings) -> Result<Arc<Self>> {
        let bots = settings.bots.iter().map(|b| {
            let found = Found {
                state: RUNNING.into(),
                url: Some(b.url.clone()),
                image: None,
                local: false,
            };
            (b.name.clone(), Bot::new(found, b.token.clone()))
        });
        let state = State {
            bots: bots.collect(),
            ..State::default()
        };
        let github = settings.github.clone();
        let github = github.enabled.then(|| GitHub::new(github)).transpose()?;
        Ok(Arc::new(Self {
            pulls: Pulls::new(&settings),
            github,
            http: client::http()?,
            state: Mutex::new(state),
            settings,
        }))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // No code panics while it holds the lock halfway through a change.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Read the bots and GitHub again and again, until the task is dropped.
    pub async fn watch(self: Arc<Self>) {
        let bots = async {
            loop {
                self.refresh().await;
                tokio::time::sleep(self.settings.poll_interval()).await;
            }
        };
        let github = async {
            if let Some(github) = &self.github {
                tokio::join!(github.watch(), self.pulls.watch(github));
            }
        };
        tokio::join!(bots, github);
    }

    /// One read of GitHub.
    pub async fn refresh_github(&self) {
        if let Some(github) = &self.github {
            tokio::join!(github.refresh(), Box::pin(self.pulls.refresh(github)));
        }
    }

    /// One round: look for bots when it is time, then read each of them.
    pub async fn refresh(&self) {
        let due = self.lock().looked.is_none_or(|t| t.elapsed() >= DISCOVERY);
        if due {
            self.discover().await;
        }
        let names: Vec<String> = self.lock().bots.keys().cloned().collect();
        futures::future::join_all(names.iter().map(|name| self.read(name))).await;
    }

    async fn discover(&self) {
        let command = &self.settings.amaru_bot;
        let rows = if command.is_empty() {
            Ok(Vec::new())
        } else {
            amaru_bot::list(command).await
        };
        let mut state = self.lock();
        state.looked = Some(Instant::now());
        match rows {
            Ok(rows) => {
                state.discovery_error = None;
                merge(&mut state.bots, rows);
            }
            // The bots known so far stay: they may still answer.
            Err(e) => state.discovery_error = Some(format!("{e:#}")),
        }
    }

    async fn read(&self, name: &str) {
        let Some(bot) = self.lock().bots.get(name).cloned() else {
            return;
        };
        let Some(url) = bot
            .found
            .url
            .as_deref()
            .filter(|_| bot.found.state == RUNNING)
        else {
            return;
        };
        let (token, result) = self.ask(name, &bot, url).await;
        let mut state = self.lock();
        // It may have been stopped or moved to another port meanwhile.
        let Some(now) = state.bots.get_mut(name).filter(|b| b.found == bot.found) else {
            return;
        };
        now.token = token;
        match result {
            Ok(reading) => {
                now.last = Some((Utc::now(), reading));
                now.error = None;
                now.failing_since = None;
            }
            Err(e) => {
                now.error = Some(format!("{e:#}"));
                now.failing_since.get_or_insert_with(Utc::now);
            }
        }
    }

    /// Read a bot, asking `amaru-bot` for its token when the one at hand is
    /// missing or refused. Returns the token to keep.
    async fn ask(&self, name: &str, bot: &Bot, url: &str) -> (Option<String>, Result<Reading>) {
        if bot.token.is_some() || !bot.found.local {
            let result = client::read(&self.http, url, bot.token.as_deref()).await;
            let refused = result.as_ref().is_err_and(anyhow::Error::is::<Refused>);
            if !refused || !bot.found.local {
                return (bot.token.clone(), result);
            }
        }
        match amaru_bot::token(&self.settings.amaru_bot, name).await {
            Ok(token) => {
                let result = client::read(&self.http, url, Some(&token)).await;
                (Some(token), result)
            }
            Err(e) => (None, Err(e)),
        }
    }

    /// The issues and pull requests that the bots have tickets for, and why
    /// some of them could not be asked.
    pub(crate) fn taken(&self) -> (Taken, Vec<String>) {
        let state = self.lock();
        let looking = state.discovery_error.iter().cloned();
        let reading = state.bots.iter().filter_map(|(name, bot)| {
            let error = bot.error.as_ref()?;
            Some(format!("The tickets of {name} are not known: {error}"))
        });
        (taken(&state.bots), looking.chain(reading).collect())
    }

    /// What the bots that answer say about `period`, without those in
    /// `known`, and which of them could not tell.
    pub(crate) async fn insights(
        &self,
        period: Period,
        known: &[(String, Insights)],
    ) -> (Vec<(String, Insights)>, Vec<String>) {
        let bots: Vec<_> = {
            let state = self.lock();
            let bots = state.bots.iter().filter(|(name, bot)| {
                let answers = bot.last.is_some() && bot.error.is_none();
                let runs = bot.found.state == RUNNING;
                answers && runs && known.iter().all(|(k, _)| k != *name)
            });
            bots.filter_map(|(n, b)| Some((n.clone(), b.found.url.clone()?, b.token.clone())))
                .collect()
        };
        let said = bots.into_iter().map(async |(name, url, token)| {
            let said = client::insights(&self.http, &url, token.as_deref(), period).await;
            said.map(|s| (name.clone(), s)).map_err(|_| name)
        });
        let said = futures::future::join_all(said).await;
        let (mut found, mut silent) = (Vec::new(), Vec::new());
        for answer in said {
            match answer {
                Ok(answer) => found.push(answer),
                Err(name) => silent.push(name),
            }
        }
        (found, silent)
    }

    pub fn view(&self) -> FleetView {
        let state = self.lock();
        let now = Utc::now();
        let silent = state
            .bots
            .iter()
            .filter_map(|(name, bot)| silent(name, bot, now));
        let mut attention: Vec<_> = silent.collect();
        attention.extend(attention::list(state.bots.iter().filter_map(
            |(name, bot)| {
                let (_, reading) = bot.last.as_ref()?;
                (bot.found.state == RUNNING).then_some((
                    name.as_str(),
                    bot.found.url.as_deref()?,
                    reading,
                ))
            },
        )));
        let taken = taken(&state.bots);
        FleetView {
            ready: state.looked.is_some(),
            discovery_error: state.discovery_error.clone(),
            attention,
            bots: state.bots.iter().map(|(n, b)| view(n, b)).collect(),
            github: self.github.as_ref().map(|g| g.view(&taken)),
            pulls: self.github.as_ref().map(|_| self.pulls.view(&taken)),
        }
    }
}

/// The issues and pull requests the bots have tickets for, those of a bot
/// that is stopped too.
fn taken(bots: &BTreeMap<String, Bot>) -> Taken {
    let mut taken = Taken::new();
    for (name, bot) in bots {
        let readings = bot.last.iter().map(|(_, reading)| reading);
        let tickets = readings.flat_map(|r| r.tickets.iter().chain(&r.reviews));
        for ticket in tickets {
            let pages = [Some(&ticket.issue_url), ticket.pr_url.as_ref()];
            let keys = pages.into_iter().flatten().filter_map(|u| github::key(u));
            taken.extend(keys.map(|key| (key, name.clone())));
        }
    }
    taken
}

/// Take over what `amaru-bot` lists. A bot of the settings file wins over a
/// container of the same name.
fn merge(bots: &mut BTreeMap<String, Bot>, rows: Vec<amaru_bot::Row>) {
    bots.retain(|name, bot| !bot.found.local || rows.iter().any(|r| &r.name == name));
    for row in rows {
        let found = Found {
            state: row.state,
            url: row.url,
            image: row.image,
            local: true,
        };
        match bots.get_mut(&row.name) {
            Some(bot) if !bot.found.local || bot.found == found => {}
            Some(bot) => {
                // Started, stopped or replaced: an old error says nothing now.
                bot.found = found;
                bot.error = None;
                bot.failing_since = None;
            }
            None => {
                bots.insert(row.name, Bot::new(found, None));
            }
        }
    }
}

fn status(bot: &Bot) -> Status {
    if bot.found.state != RUNNING {
        return Status::Stopped;
    }
    if bot.error.is_some() {
        return Status::Offline;
    }
    let Some((_, reading)) = &bot.last else {
        return Status::Connecting;
    };
    if reading.info.setup_needed {
        Status::NeedsSetup
    } else if !sign_in(reading).is_empty() {
        Status::NeedsSignIn
    } else if reading.tickets.iter().any(|t| reading.works_on(t)) {
        Status::Working
    } else {
        Status::Idle
    }
}

/// What to say about a bot that has not answered for too long.
fn silent(name: &str, bot: &Bot, now: DateTime<Utc>) -> Option<attention::Item> {
    let (since, why) = (bot.failing_since?, bot.error.as_deref()?);
    let long = bot.found.state == RUNNING && now - since >= SILENCE;
    long.then(|| attention::offline(name, bot.found.url.as_deref(), since, why))
}

/// The signed-out agents of all the bot's projects, each once.
pub fn sign_in(reading: &Reading) -> Vec<String> {
    let projects = reading.info.projects.iter();
    let mut agents: Vec<String> = projects
        .flat_map(|p| p.waiting_for_sign_in.iter().cloned())
        .collect();
    agents.sort();
    agents.dedup();
    agents
}

fn working(reading: &Reading) -> Vec<client::Ticket> {
    let tickets = reading.tickets.iter();
    tickets.filter(|t| reading.works_on(t)).cloned().collect()
}

fn count(reading: Option<&Reading>, state: &str) -> usize {
    reading.map_or(0, |r| r.tickets.iter().filter(|t| t.state == state).count())
}

fn view(name: &str, bot: &Bot) -> BotView {
    let reading = bot.last.as_ref().map(|(_, r)| r);
    BotView {
        name: name.to_owned(),
        status: status(bot),
        error: bot.error.clone(),
        url: bot.found.url.clone(),
        image: bot.found.image.clone(),
        seen_at: bot.last.as_ref().map(|(at, _)| *at),
        version: reading.map(|r| r.info.version.clone()),
        revision: reading.and_then(|r| r.info.revision.clone()),
        repos: reading.map_or_else(Vec::new, |r| {
            r.info.projects.iter().map(|p| p.repo.clone()).collect()
        }),
        sign_in: reading.map_or_else(Vec::new, sign_in),
        working: reading.map_or_else(Vec::new, working),
        queued: count(reading, "QUEUED"),
        in_review: count(reading, "AWAITING_REVIEW"),
        blocked: count(reading, "BLOCKED"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_needs_the_person_only_after_a_while() {
        let found = Found {
            state: RUNNING.into(),
            url: Some("http://a".into()),
            image: None,
            local: true,
        };
        let mut bot = Bot::new(found, None);
        let now = Utc::now();
        bot.error = Some("no answer".into());
        bot.failing_since = Some(now - TimeDelta::minutes(9));
        assert_eq!(silent("a", &bot, now), None);
        let item = silent("a", &bot, now + TimeDelta::minutes(1)).unwrap();
        assert_eq!(
            (item.kind, item.detail.as_str()),
            (attention::Kind::Offline, "no answer")
        );
        bot.found.state = "stopped".into();
        assert_eq!(silent("a", &bot, now + TimeDelta::hours(1)), None);
    }
}
