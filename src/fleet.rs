//! The state of all the bots, kept in memory, and the loop that reads it.

use crate::{
    amaru_bot::{Machine, Row},
    attention,
    client::{self, Reading, Refused, Unreachable},
    github::{self, GitHub, GitHubView, Taken},
    metrics::{Insights, Period},
    pulls::{Pulls, PullsView},
    settings::Settings,
};
use anyhow::{Context, Result, anyhow, bail};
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

mod actions;
mod images;
mod open;
use actions::Last;
pub use actions::{Action, Wanted};
use images::Images;

/// Where a bot is, from `amaru-bot` or the settings file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    /// The container's state.
    state: String,
    url: Option<String>,
    image: Option<String>,
    /// The machine whose `amaru-bot` knows the bot, and so its token: its
    /// place in `Fleet::machines`. `None` is a bot of the settings file.
    machine: Option<usize>,
    /// Why the bot cannot be reached, though it may run.
    problem: Option<String>,
}

#[derive(Clone, Debug)]
struct Bot {
    /// Its name on its own machine.
    name: String,
    found: Found,
    token: Option<String>,
    /// The last good read, kept while the bot does not answer.
    last: Option<(DateTime<Utc>, Reading)>,
    /// Why the newest read failed.
    error: Option<String>,
    /// When the first of the failed reads was.
    failing_since: Option<DateTime<Utc>>,
    /// What the page did with it last.
    last_action: Option<Last>,
    /// When the person last started it from an image that they named.
    imaged_at: Option<Instant>,
}

impl Bot {
    const fn new(name: String, found: Found, token: Option<String>) -> Self {
        Self {
            name,
            found,
            token,
            last: None,
            error: None,
            failing_since: None,
            last_action: None,
            imaged_at: None,
        }
    }
}

#[derive(Debug)]
struct State {
    /// By their names over all the machines: see `label`.
    bots: BTreeMap<String, Bot>,
    /// How the last look at each machine went, in their order.
    looks: Vec<Look>,
    images: Images,
}

#[derive(Clone, Debug, Default)]
struct Look {
    /// When it was, successful or not.
    at: Option<Instant>,
    /// When the list was asked for: an older one may come in later.
    asked: Option<Instant>,
    error: Option<String>,
}

/// What a bot is called everywhere but in the list of its machine: two
/// machines may have bots of the same name.
fn label(bot: &str, host: Option<&str>) -> String {
    host.map_or_else(|| bot.to_owned(), |host| format!("{bot}@{host}"))
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Its container does not run.
    Stopped,
    /// The person started it, and it does not answer yet.
    Starting,
    Stopping,
    Restarting,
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
    /// Its name on its own machine.
    pub name: String,
    /// The host it is on; `None` on this machine, and for a listed bot.
    pub host: Option<String>,
    /// The settings file lists it: nobody knows the machine.
    pub listed: bool,
    pub status: Status,
    pub error: Option<String>,
    /// Why what the person asked for with a button did not work.
    pub problem: Option<String>,
    pub url: Option<String>,
    /// The one it runs, or that the person named for its next start.
    pub image: Option<String>,
    /// It was just started from an image that the person named: they likely
    /// have not opened its page yet, which asks for its token.
    pub fresh: bool,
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

/// A machine where Auauah looks for bots.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct MachineView {
    /// `None` is this machine.
    pub host: Option<String>,
    /// Why its bots could not be listed the last time.
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct FleetView {
    /// Whether every machine was looked at once.
    pub ready: bool,
    pub machines: Vec<MachineView>,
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
    machines: Vec<Machine>,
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
                machine: None,
                problem: None,
            };
            let bot = Bot::new(b.name.clone(), found, b.token.clone());
            (b.name.clone(), bot)
        });
        let machines = Machine::all(&settings);
        let state = State {
            bots: bots.collect(),
            looks: vec![Look::default(); machines.len()],
            images: Images::open(settings.database.as_deref())?,
        };
        let github = settings.github.clone();
        let github = github.enabled.then(|| GitHub::new(github)).transpose()?;
        Ok(Arc::new(Self {
            pulls: Pulls::new(&settings),
            machines,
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
        // Each on its own: a machine that hangs does not hold up the others.
        let bots = self.places().map(async |place| {
            loop {
                self.refresh_at(place).await;
                tokio::time::sleep(self.settings.poll_interval()).await;
            }
        });
        let bots = futures::future::join_all(bots);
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
        let all = self.places().map(|place| self.refresh_at(place));
        futures::future::join_all(all).await;
    }

    /// Where bots are: the settings file, and each machine.
    fn places(&self) -> impl Iterator<Item = Option<usize>> {
        std::iter::once(None).chain((0..self.machines.len()).map(Some))
    }

    async fn refresh_at(&self, place: Option<usize>) {
        if let Some(machine) = place {
            self.discover(machine).await;
        }
        let names: Vec<String> = {
            let state = self.lock();
            let bots = state.bots.iter().filter(|(_, b)| b.found.machine == place);
            bots.map(|(name, _)| name.clone()).collect()
        };
        futures::future::join_all(names.iter().map(|name| self.read(name))).await;
    }

    /// Look for the bots of a machine, when it is time.
    async fn discover(&self, index: usize) {
        let last = self.lock().looks.get(index).and_then(|l| l.at);
        if last.is_some_and(|t| t.elapsed() < DISCOVERY) {
            return;
        }
        self.look(index, |_| ()).await;
    }

    /// Ask a machine for its bots. `before` changes the bots known so far
    /// right before the list is taken over, also when there is none.
    async fn look(&self, index: usize, before: impl FnOnce(&mut BTreeMap<String, Bot>)) {
        let Some(machine) = self.machines.get(index) else {
            return;
        };
        let asked = Instant::now();
        let rows = machine.list().await;
        let mut state = self.lock();
        before(&mut state.bots);
        if state.looks.get(index).and_then(|l| l.asked) > Some(asked) {
            return;
        }
        let error = match rows {
            Ok(rows) => {
                merge(&mut state.bots, rows, index, machine.name());
                None
            }
            // The bots known so far stay: they may still answer.
            Err(e) => Some(format!("{e:#}")),
        };
        if let Some(look) = state.looks.get_mut(index) {
            *look = Look {
                at: Some(Instant::now()),
                asked: Some(asked),
                error,
            };
        }
    }

    async fn read(&self, name: &str) {
        let Some(bot) = self.lock().bots.get(name).cloned() else {
            return;
        };
        if !bot.runs() {
            return;
        }
        let (token, result) = match (&bot.found.problem, &bot.found.url) {
            (Some(problem), _) => (None, Err(anyhow!("{problem}"))),
            (None, Some(url)) => self.ask(&bot, url).await,
            (None, None) => return,
        };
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
                now.error = Some(self.why(&bot, &e));
                now.failing_since.get_or_insert_with(Utc::now);
            }
        }
    }

    /// Why a read failed, and for a bot on another host what to look at.
    fn why(&self, bot: &Bot, error: &anyhow::Error) -> String {
        let machine = bot.found.machine.and_then(|m| self.machines.get(m));
        let host = machine.and_then(Machine::name);
        let unreachable = host.and_then(|_| error.downcast_ref::<Unreachable>());
        match unreachable.and_then(Unreachable::hint) {
            Some(hint) => format!("{error:#}. {hint}"),
            None => format!("{error:#}"),
        }
    }

    /// Read a bot, asking `amaru-bot` for its token when the one at hand is
    /// missing or refused. Returns the token to keep.
    async fn ask(&self, bot: &Bot, url: &str) -> (Option<String>, Result<Reading>) {
        let Some(machine) = bot.found.machine.and_then(|m| self.machines.get(m)) else {
            let result = client::read(&self.http, url, bot.token.as_deref()).await;
            return (bot.token.clone(), result);
        };
        if let Some(token) = &bot.token {
            let result = self.reach(machine, url, token).await;
            if !result.as_ref().is_err_and(anyhow::Error::is::<Refused>) {
                return (bot.token.clone(), result);
            }
        }
        match machine.token(&bot.name).await {
            Ok(token) => {
                let result = self.reach(machine, url, &token).await;
                (Some(token), result)
            }
            Err(e) => (None, Err(e)),
        }
    }

    /// Read the bot at `url`, through SSH when nothing answers there: a
    /// browser may reach it while this program may not. macOS, for example,
    /// has programs ask before they use the local network, but not `ssh`.
    async fn reach(&self, machine: &Machine, url: &str, token: &str) -> Result<Reading> {
        let read = async |url: &str| client::read(&self.http, url, Some(token)).await;
        let failed = |r: &Result<Reading>| r.as_ref().is_err_and(anyhow::Error::is::<Unreachable>);
        if let Some(local) = machine.tunnel(url) {
            let through = read(&local).await;
            if !failed(&through) {
                return through;
            }
            machine.close_tunnel(url);
        }
        let direct = read(url).await;
        if !failed(&direct) {
            return direct;
        }
        let Some(local) = machine.open_tunnel(url).await else {
            return direct;
        };
        let through = read(&local).await;
        if failed(&through) {
            machine.close_tunnel(url);
            return direct;
        }
        through
    }

    /// The token that the page of the bot called `label` asks for.
    pub async fn token(&self, label: &str) -> Result<String> {
        let Some(bot) = self.lock().bots.get(label).cloned() else {
            bail!("No bot is called {label}");
        };
        if let Some(token) = bot.token {
            return Ok(token);
        }
        let machine = bot.found.machine.and_then(|m| self.machines.get(m));
        let machine = machine.with_context(|| format!("auauah.yaml has no token for {label}"))?;
        machine.token(&bot.name).await
    }

    /// The issues and pull requests that the bots have tickets for, and why
    /// some of them could not be asked.
    pub(crate) fn taken(&self) -> (Taken, Vec<String>) {
        let state = self.lock();
        let looks = self.machines.iter().zip(&state.looks);
        let looking = looks.filter_map(|(machine, look)| {
            let error = look.error.as_ref()?;
            Some(match machine.name() {
                Some(host) => format!("{host}: {error}"),
                None => error.clone(),
            })
        });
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
                answers && runs && !told(name, bot, &state.bots, known)
            });
            bots.filter_map(|(n, b)| {
                let url = b.found.url.clone()?;
                let machine = b.found.machine.and_then(|m| self.machines.get(m));
                let tunnel = machine.and_then(|m| m.tunnel(&url));
                Some((n.clone(), tunnel.unwrap_or(url), b.token.clone()))
            })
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
            ready: state.looks.iter().all(|look| look.at.is_some()),
            machines: self.machine_views(&state),
            attention,
            bots: state
                .bots
                .iter()
                .map(|(label, b)| self.bot_view(b, state.images.of(label)))
                .collect(),
            github: self.github.as_ref().map(|g| g.view(&taken)),
            pulls: self.github.as_ref().map(|_| self.pulls.view(&taken)),
        }
    }

    fn machine_views(&self, state: &State) -> Vec<MachineView> {
        let looks = self.machines.iter().zip(&state.looks);
        let view = |(machine, look): (&Machine, &Look)| MachineView {
            host: machine.name().map(str::to_owned),
            error: look.error.clone(),
        };
        looks.map(view).collect()
    }

    fn bot_view(&self, bot: &Bot, image: Option<&str>) -> BotView {
        let machine = bot.found.machine.and_then(|m| self.machines.get(m));
        let mut view = view(bot, machine.and_then(Machine::name));
        view.image = view.image.or_else(|| image.map(str::to_owned));
        view
    }
}

/// Whether `known` has the numbers of the bot called `label`. Those of a bot
/// that the settings file listed before its host are there without the host.
fn told(
    label: &str,
    bot: &Bot,
    bots: &BTreeMap<String, Bot>,
    known: &[(String, Insights)],
) -> bool {
    let before = |k: &String| *k == bot.name && !bots.contains_key(k);
    known.iter().any(|(k, _)| k == label || before(k))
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

/// Take over what the `amaru-bot` of a machine lists. A bot of the settings
/// file wins over a container of the same name.
fn merge(bots: &mut BTreeMap<String, Bot>, rows: Vec<Row>, machine: usize, host: Option<&str>) {
    bots.retain(|_, bot| {
        let listed = rows.iter().any(|r| r.name == bot.name);
        bot.found.machine != Some(machine) || listed || bot.is_new()
    });
    for row in rows {
        let found = Found {
            state: row.state,
            url: row.url,
            image: row.image,
            machine: Some(machine),
            problem: row.problem,
        };
        let label = label(&row.name, host);
        match bots.get_mut(&label) {
            Some(bot) if bot.found.machine != Some(machine) || bot.found == found => {}
            Some(bot) => {
                // Started, stopped or replaced: an old error says nothing now.
                bot.found = found;
                bot.error = None;
                bot.failing_since = None;
            }
            None => {
                bots.insert(label, Bot::new(row.name, found, None));
            }
        }
    }
    let own = bots.values_mut();
    for bot in own.filter(|b| b.found.machine == Some(machine)) {
        bot.settle(host);
    }
}

fn status(bot: &Bot) -> Status {
    if let Some(status) = bot.acts() {
        return status;
    }
    // One that no address reaches does not get better with time.
    if bot.error.is_some() && bot.found.problem.is_none() && bot.just_started() {
        return Status::Starting;
    }
    if !bot.runs() {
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

fn view(bot: &Bot, host: Option<&str>) -> BotView {
    let reading = bot.last.as_ref().map(|(_, r)| r);
    BotView {
        name: bot.name.clone(),
        host: host.map(str::to_owned),
        listed: bot.found.machine.is_none(),
        status: status(bot),
        error: bot.error.clone(),
        problem: bot.failure().map(str::to_owned),
        url: bot.found.url.clone(),
        image: bot.found.image.clone(),
        fresh: bot.is_fresh(),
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
            machine: Some(0),
            problem: None,
        };
        let mut bot = Bot::new("a".into(), found, None);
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

    #[test]
    fn a_listed_bot_that_moves_to_its_host_is_not_counted_twice() {
        let row = |name: &str| Row {
            name: name.into(),
            state: RUNNING.into(),
            url: None,
            image: None,
            problem: None,
        };
        let mut bots = BTreeMap::new();
        merge(&mut bots, vec![row("camel")], 1, Some("mini"));
        let label = "camel@mini";
        let known = [("camel".to_owned(), Insights::default())];
        assert!(told(label, &bots[label], &bots, &known));
        // Another machine has a bot of that name: the numbers are its own.
        merge(&mut bots, vec![row("camel")], 0, None);
        assert!(!told(label, &bots[label], &bots, &known));
        // A bot that its host lists no more goes, and no other.
        merge(&mut bots, Vec::new(), 1, Some("mini"));
        assert!(bots.keys().eq(["camel"]));
    }
}
