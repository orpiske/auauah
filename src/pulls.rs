//! The pull requests that wait for the person, and those that nobody touches.
//! What waits, and for whom, is read from facts: reviews, checks, conflicts
//! and dates.

pub(crate) mod facts;

use self::facts::{Facts, User, facts};
use crate::{
    github::{GitHub, Taken, Thread, key},
    settings::Settings,
};
use anyhow::Result;
use chrono::{TimeDelta, Utc};
use futures::{StreamExt, stream};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// Between two looks at what waits for the person.
const INTERVAL: Duration = Duration::from_mins(5);
/// Looks for each look at what nobody touches, which changes slowly.
const STALE_EVERY: usize = 12;
/// Pull requests read at the same time.
const AT_ONCE: usize = 4;
/// Pull requests of one kind that are read every few minutes at most.
const IN_FULL: usize = 30;
/// Pull requests that the person reviewed, with no new request.
const REVIEWED: &str = "reviewed-by:@me -author:@me -review-requested:@me draft:false";
/// Accounts that only update dependencies.
const UPDATERS: [&str; 2] = ["dependabot[bot]", "renovate[bot]"];

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The person opened it.
    Own,
    /// The person opened it, and can merge it now.
    Ready,
    /// The person reviews it.
    Review,
    /// Updates of dependencies, all those of a repository together.
    Updates,
    Other,
}

/// A pull request, and what is left to do for it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Pull {
    #[serde(flatten)]
    pub thread: Thread,
    pub kind: Kind,
    pub what: String,
    /// Who has to act, when it is someone else and known.
    pub waits_for: Option<String>,
}

/// A list is `None` until it was read once.
#[derive(Clone, Debug, Default, Serialize)]
pub struct PullsView {
    pub your_move: Option<Vec<Pull>>,
    /// The person's own pull requests that wait for others.
    pub waiting: usize,
    pub stale: Option<Vec<Pull>>,
    pub stale_days: u32,
    pub errors: Vec<String>,
}

#[derive(Debug, Default)]
struct State {
    your_move: Option<Vec<Pull>>,
    waiting: usize,
    stale: Option<Vec<Pull>>,
    move_errors: Vec<String>,
    stale_errors: Vec<String>,
}

#[derive(Debug)]
pub struct Pulls {
    stale_days: u32,
    /// The projects, and after how many days a pull request is stale there.
    projects: Vec<(String, u32)>,
    state: Mutex<State>,
}

/// Read each of `threads` in full. Those that cannot be read are missing,
/// and the first problem is told.
async fn read(
    github: &GitHub,
    token: &str,
    threads: Vec<Thread>,
    own: bool,
) -> (Vec<(Thread, Facts)>, Option<String>) {
    let mut answers = stream::iter(threads)
        .map(async |thread| {
            let facts = facts(github, token, &thread, own).await;
            (thread, facts)
        })
        .buffered(AT_ONCE);
    let (mut found, mut problem) = (Vec::new(), None);
    while let Some((thread, facts)) = answers.next().await {
        match facts {
            Ok(facts) => found.push((thread, facts)),
            Err(e) => {
                problem.get_or_insert(format!("Cannot read {}. {e:#}", thread.reference));
            }
        }
    }
    (found, problem)
}

/// Like `read`, for no more than `IN_FULL` of them.
async fn read_some(
    github: &GitHub,
    token: &str,
    mut threads: Vec<Thread>,
    own: bool,
) -> (Vec<(Thread, Facts)>, Option<String>) {
    let all = threads.len();
    threads.truncate(IN_FULL);
    let (found, problem) = read(github, token, threads, own).await;
    let cut = || format!("Your move looks at the newest {IN_FULL} of {all} pull requests.");
    (found, problem.or_else(|| (all > IN_FULL).then(cut)))
}

impl Pulls {
    pub fn new(settings: &Settings) -> Self {
        let days = settings.github.stale_days;
        let projects = settings.projects.iter();
        let projects = projects.map(|p| (p.repo.clone(), p.stale_days.unwrap_or(days)));
        Self {
            stale_days: days,
            projects: projects.collect(),
            state: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // No code panics while it holds the lock halfway through a change.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Look again and again, until the task is dropped.
    pub async fn watch(&self, github: &GitHub) {
        let mut wait = 0;
        loop {
            self.refresh_your_move(github).await;
            if wait == 0 {
                // One that failed is tried again at the next look.
                let read = self.refresh_stale(github).await;
                wait = if read { STALE_EVERY } else { 1 };
            }
            wait -= 1;
            tokio::time::sleep(INTERVAL).await;
        }
    }

    /// Look at everything once.
    pub async fn refresh(&self, github: &GitHub) {
        self.refresh_your_move(github).await;
        self.refresh_stale(github).await;
    }

    async fn refresh_your_move(&self, github: &GitHub) {
        let read = your_move(github).await;
        let mut state = self.lock();
        match read {
            Ok(found) => {
                state.your_move = Some(found.pulls);
                state.waiting = found.waiting;
                state.move_errors = found.errors;
            }
            // A list keeps what it said last.
            Err(e) => state.move_errors = vec![format!("Cannot tell what is your move. {e:#}")],
        }
    }

    /// Whether the list was read.
    async fn refresh_stale(&self, github: &GitHub) -> bool {
        let read = self.stale(github).await;
        let done = read.is_ok();
        let mut state = self.lock();
        match read {
            Ok((pulls, errors)) => {
                state.stale = Some(pulls);
                state.stale_errors = errors;
            }
            Err(e) => state.stale_errors = vec![format!("Cannot tell what is stale. {e:#}")],
        }
        done
    }

    /// The untouched pull requests of the projects, of the person's own
    /// repositories, and their own anywhere; the oldest first.
    async fn stale(&self, github: &GitHub) -> Result<(Vec<Pull>, Vec<String>)> {
        let token = github.token().await?;
        let (user, _) = github.get::<User>(&token, "/user", &[]).await?;
        let (found, mut errors) = self.untouched(github, &token, &user.login).await;
        let (found, problem) = read(github, &token, found, false).await;
        errors.extend(problem);
        let (updates, others): (Vec<_>, Vec<_>) = found.into_iter().partition(is_update);
        let others = others.into_iter().map(|(thread, facts)| {
            let own = thread.author.as_ref() == Some(&user.login);
            let (waits_for, what) = facts.stuck(&thread);
            let you = waits_for.as_ref() == Some(&user.login);
            Pull {
                kind: if own { Kind::Own } else { Kind::Other },
                waits_for: if you { Some("you".into()) } else { waits_for },
                what,
                thread,
            }
        });
        let mut pulls: Vec<Pull> = others.chain(together(updates)).collect();
        pulls.sort_by_key(|p| p.thread.updated_at);
        Ok((pulls, errors))
    }

    /// Every pull request without activity, each once, and what went wrong.
    async fn untouched(
        &self,
        github: &GitHub,
        token: &str,
        login: &str,
    ) -> (Vec<Thread>, Vec<String>) {
        let own = ["author:@me".to_owned(), format!("user:{login}")];
        let own = own.into_iter().map(|filter| (filter, self.stale_days));
        let projects = self.projects.iter();
        let projects = projects.map(|(repo, days)| (format!("repo:{repo}"), *days));
        let mut found = BTreeMap::new();
        let mut errors = Vec::new();
        for (filter, days) in own.chain(projects) {
            let before = Utc::now() - TimeDelta::days(i64::from(days));
            let query = format!("{filter} updated:<{}", before.format("%Y-%m-%dT%H:%M:%SZ"));
            match github.search(token, &query, "asc").await {
                Ok(threads) => found.extend(threads.into_iter().map(|t| (t.url.clone(), t))),
                Err(e) => errors.push(format!("Cannot look for stale ones with {filter}. {e:#}")),
            }
        }
        (found.into_values().collect(), errors)
    }

    /// What to show, given the bots' tickets.
    pub fn view(&self, taken: &Taken) -> PullsView {
        let state = self.lock();
        let free = |pull: &&Pull| key(&pull.thread.url).is_none_or(|k| !taken.contains_key(&k));
        let your_move = state.your_move.as_ref();
        PullsView {
            your_move: your_move.map(|list| list.iter().filter(free).cloned().collect()),
            waiting: state.waiting,
            stale: state.stale.clone(),
            stale_days: self.stale_days,
            errors: [state.move_errors.clone(), state.stale_errors.clone()].concat(),
        }
    }
}

fn asked_for(before: bool) -> String {
    let again = if before { " again" } else { "" };
    format!("Your review is asked for{again}.")
}

/// What a look at the person's pull requests and reviews found.
#[derive(Debug, Default)]
struct Moves {
    pulls: Vec<Pull>,
    waiting: usize,
    errors: Vec<String>,
}

impl Moves {
    /// Add those of `read` for which `decide` says what is left. How many are
    /// not the person's move?
    fn add(
        &mut self,
        (found, problem): (Vec<(Thread, Facts)>, Option<String>),
        decide: impl Fn(&Facts) -> Option<(Kind, String)>,
    ) -> usize {
        self.errors.extend(problem);
        let mut others = 0;
        for (thread, facts) in found {
            match decide(&facts) {
                Some((kind, what)) => self.pulls.push(Pull {
                    thread,
                    kind,
                    what,
                    waits_for: None,
                }),
                None => others += 1,
            }
        }
        others
    }
}

/// What waits for the person, the longest wait first.
async fn your_move(github: &GitHub) -> Result<Moves> {
    let token = github.token().await?;
    let ((user, _), own, asked, reviewed) = tokio::try_join!(
        github.get::<User>(&token, "/user", &[]),
        github.search(&token, "author:@me draft:false", "desc"),
        github.search(&token, "review-requested:@me", "desc"),
        github.search(&token, REVIEWED, "desc"),
    )?;
    let me = user.login.as_str();
    let (own, asked, reviewed) = tokio::join!(
        read_some(github, &token, own, true),
        read_some(github, &token, asked, false),
        read_some(github, &token, reviewed, false),
    );
    let mut moves = Moves::default();
    moves.waiting = moves.add(own, |facts| facts.own(me));
    moves.add(asked, |facts| {
        Some((Kind::Review, asked_for(facts.reviewed_before(me))))
    });
    moves.add(reviewed, |facts| {
        let what = "The author pushed after you asked for changes.";
        facts.answers(me).then(|| (Kind::Review, what.into()))
    });
    moves.pulls.sort_by_key(|p| p.thread.updated_at);
    Ok(moves)
}

fn is_update((thread, _): &(Thread, Facts)) -> bool {
    let author = thread.author.as_deref();
    author.is_some_and(|a| UPDATERS.contains(&a))
}

/// One entry for the dependency updates of each repository.
fn together(updates: Vec<(Thread, Facts)>) -> Vec<Pull> {
    let mut repos: BTreeMap<String, Vec<(Thread, Facts)>> = BTreeMap::new();
    for (thread, facts) in updates {
        let repo = thread.reference.split('#').next().unwrap_or_default();
        repos
            .entry(repo.to_owned())
            .or_default()
            .push((thread, facts));
    }
    repos
        .into_iter()
        .map(|(repo, t)| updates_of(repo, t))
        .collect()
}

/// The entry for the updates of `repo`.
fn updates_of(repo: String, updates: Vec<(Thread, Facts)>) -> Pull {
    let count = updates.len();
    let updated_at = updates.iter().filter_map(|(t, _)| t.updated_at).min();
    let what = states(updates.iter().map(|(_, facts)| facts));
    let (first, _) = updates.into_iter().next().unwrap_or_default();
    let mut thread = Thread {
        reference: repo,
        updated_at,
        ..first
    };
    if count > 1 {
        thread.title = format!("{count} dependency updates");
        // The list of the repository, in place of one of them.
        if let Some((page, _)) = thread.url.split_once("/pull/") {
            thread.url = format!("{page}/pulls");
        }
    }
    Pull {
        thread,
        kind: Kind::Updates,
        what,
        waits_for: None,
    }
}

/// How ready the updates are.
fn states<'a>(updates: impl Iterator<Item = &'a Facts>) -> String {
    let (mut all, mut ready, mut conflicts) = (0, 0, 0);
    for facts in updates {
        all += 1;
        ready += usize::from(facts.is_ready());
        conflicts += usize::from(facts.has_conflict());
    }
    let parts = [(ready, "ready to merge"), (conflicts, "in conflict")];
    let parts = parts.into_iter().filter(|(count, _)| *count > 0);
    let parts: Vec<String> = parts
        .map(|(count, state)| format!("{count} of {all} {state}"))
        .collect();
    if parts.is_empty() {
        "Nobody merged or closed them.".into()
    } else {
        format!("{}.", parts.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dependency_updates_of_a_repository_go_together() {
        let update = |number: u64, day: &str| {
            let thread = Thread {
                reference: format!("o/a#{number}"),
                title: format!("Bump {number}"),
                url: format!("https://github.com/o/a/pull/{number}"),
                updated_at: format!("2026-11-{day}T00:00:00Z").parse().ok(),
                ..Thread::default()
            };
            (thread, Facts::default())
        };
        let one = together(vec![update(1, "02")]);
        assert_eq!(one[0].thread.title, "Bump 1");
        let two = together(vec![update(1, "02"), update(2, "01")]);
        assert_eq!(two.len(), 1);
        let thread = &two[0].thread;
        assert_eq!(thread.title, "2 dependency updates");
        assert_eq!(thread.url, "https://github.com/o/a/pulls");
        assert_eq!(thread.updated_at, update(2, "01").0.updated_at);
    }
}
