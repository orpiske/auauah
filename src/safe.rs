//! The pull requests that are safe to merge without a closer look, and what
//! merges them together when the person asks for it.

mod queue;
mod read;
mod rules;
pub(crate) mod store;

use self::{
    queue::{Batch, BatchView},
    read::{Entry, Policy, Read},
    rules::Reason,
    store::Store,
};
use crate::{
    github::{GitHub, Thread},
    pulls::facts::{self, User},
    settings::Settings,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use futures::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::sync::Notify;

/// Between two looks at GitHub.
const INTERVAL: Duration = Duration::from_mins(15);
/// The wait after GitHub could not be read.
const RETRY: Duration = Duration::from_mins(1);
/// Pull requests read at the same time.
const AT_ONCE: usize = 4;

/// How long the merges wait.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    /// Between two looks at a pull request that waits, at first. The wait
    /// grows to five times as long.
    pub recheck: Duration,
    /// After this, a pull request that still waits is left alone.
    pub patience: Duration,
    /// What GitHub needs to find out whether something can be merged.
    pub settle: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            recheck: Duration::from_mins(1),
            patience: Duration::from_hours(3),
            settle: Duration::from_secs(3),
        }
    }
}

/// How a repository merges, for someone who may.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Repository {
    permissions: Permissions,
    allow_squash_merge: bool,
    allow_rebase_merge: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Permissions {
    push: bool,
}

impl Repository {
    const fn method(&self) -> &'static str {
        if self.allow_squash_merge {
            "squash"
        } else if self.allow_rebase_merge {
            "rebase"
        } else {
            "merge"
        }
    }
}

/// Those that one rule leaves out.
#[derive(Clone, Debug, Serialize)]
pub struct LeftOut {
    reason: Reason,
    text: &'static str,
    pulls: Vec<Thread>,
}

/// What a look at GitHub found.
#[derive(Debug, Default)]
struct Found {
    pulls: Vec<Entry>,
    left_out: BTreeMap<Reason, Vec<Thread>>,
    errors: Vec<String>,
}

#[derive(Debug, Default)]
struct State {
    /// `None` until GitHub was read once.
    found: Option<Found>,
    read_at: Option<DateTime<Utc>>,
    looking: bool,
    error: Option<String>,
    batch: Option<Batch>,
    /// What pull requests do, by address: it changes only with a push, and
    /// that changes the date.
    known: HashMap<String, (Option<DateTime<Utc>>, Read)>,
}

#[derive(Debug, Serialize)]
pub struct SafeView {
    pub pulls: Option<Vec<Entry>>,
    pub left_out: Vec<LeftOut>,
    pub read_at: Option<DateTime<Utc>>,
    pub looking: bool,
    pub errors: Vec<String>,
    pub batch: Option<BatchView>,
}

/// A pull request that the person chose, as they saw it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chosen {
    pub reference: String,
    pub sha: String,
}

#[derive(Debug)]
pub struct Safe {
    github: GitHub,
    policy: Policy,
    /// The parts of GitHub to look in, as filters of a search.
    scopes: Vec<String>,
    store: Store,
    pace: Pace,
    state: Mutex<State>,
    /// Someone asked for a look.
    asked: Notify,
    /// The person stops the merges.
    stopped: Notify,
}

impl Safe {
    /// `None` when the settings turn GitHub off.
    pub fn new(settings: &Settings, pace: Pace) -> Result<Option<Arc<Self>>> {
        if !settings.github.enabled {
            return Ok(None);
        }
        let owners = settings.safe.owners.iter().map(|o| format!("user:{o}"));
        let projects = settings.projects.iter().map(|p| format!("repo:{}", p.repo));
        Ok(Some(Arc::new(Self {
            github: GitHub::new(settings.github.clone())?,
            policy: Policy::new(settings),
            scopes: owners.chain(projects).collect(),
            store: Store::open(settings.database.as_deref())?,
            pace,
            state: Mutex::default(),
            asked: Notify::new(),
            stopped: Notify::new(),
        })))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // No code panics while it holds the lock halfway through a change.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Look again and again, until the task is dropped.
    pub async fn watch(self: Arc<Self>) {
        loop {
            self.refresh().await;
            let failed = self.lock().error.is_some();
            let wait = if failed { RETRY } else { INTERVAL };
            let asked = tokio::time::timeout(wait, self.asked.notified());
            // The time is up, or someone asked.
            let _ = asked.await;
        }
    }

    /// Look at GitHub soon.
    pub fn look(&self) {
        self.lock().looking = true;
        self.asked.notify_one();
    }

    /// Look at GitHub once. What was known stays when it fails.
    pub async fn refresh(&self) {
        self.lock().looking = true;
        let found = Box::pin(self.find()).await;
        let mut state = self.lock();
        state.looking = false;
        match found {
            Ok(found) => {
                state.error = None;
                state.found = Some(found);
                state.read_at = Some(Utc::now());
            }
            Err(e) => state.error = Some(format!("Cannot tell what is safe to merge. {e:#}")),
        }
    }

    async fn find(&self) -> Result<Found> {
        let token = self.github.token().await?;
        let (user, _) = self.github.get::<User>(&token, "/user", &[]).await?;
        let mut found = Found::default();
        let threads = self.open(&token, &user.login, &mut found.errors).await;
        self.lock().known.retain(|url, _| threads.contains_key(url));
        let threads = self.writable(&token, threads, &mut found.errors).await;
        let mut read = stream::iter(threads)
            .map(async |thread| {
                let entry = self.entry(&token, thread.clone(), &user.login).await;
                (thread, entry)
            })
            .buffered(AT_ONCE);
        while let Some((thread, entry)) = read.next().await {
            match entry {
                Ok(None) => {}
                Ok(Some(Ok(entry))) => found.pulls.push(entry),
                Ok(Some(Err(why))) => found.left_out.entry(why).or_default().push(thread),
                Err(e) => {
                    let e = format!("Cannot read {}. {e:#}", thread.reference);
                    found.errors.push(e);
                }
            }
        }
        // One line says enough when GitHub refuses many.
        found.errors.truncate(5);
        Ok(found)
    }

    /// The open pull requests in all the scopes, each once, by address.
    async fn open(
        &self,
        token: &str,
        login: &str,
        errors: &mut Vec<String>,
    ) -> BTreeMap<String, Thread> {
        let mut found = BTreeMap::new();
        let own = format!("user:{login}");
        for scope in std::iter::once(&own).chain(&self.scopes) {
            let query = format!("{scope} draft:false");
            match self.github.search_all(token, &query).await {
                Ok(threads) => found.extend(threads.into_iter().map(|t| (t.url.clone(), t))),
                Err(e) => errors.push(format!("Cannot look in {scope}. {e:#}")),
            }
        }
        found
    }

    /// Those in repositories that the person may merge in.
    async fn writable(
        &self,
        token: &str,
        threads: BTreeMap<String, Thread>,
        errors: &mut Vec<String>,
    ) -> Vec<Thread> {
        let mut repos: BTreeMap<String, Vec<Thread>> = BTreeMap::new();
        for thread in threads.into_values() {
            let repo = read::repo(&thread).to_owned();
            repos.entry(repo).or_default().push(thread);
        }
        let mut writable = Vec::new();
        for (repo, threads) in repos {
            match self.repository(token, &repo).await {
                Ok(repo) if repo.permissions.push => writable.extend(threads),
                Ok(_) => {}
                Err(e) => errors.push(format!("Cannot read {repo}. {e:#}")),
            }
        }
        writable
    }

    async fn repository(&self, token: &str, repo: &str) -> Result<Repository> {
        let path = format!("/repos/{repo}");
        Ok(self.github.get(token, &path, &[]).await?.0)
    }

    /// What `thread` does, which is read again only after a change.
    async fn content(&self, token: &str, thread: &Thread, login: &str) -> Result<Read> {
        let known = self.lock().known.get(&thread.url).cloned();
        if let Some((at, read)) = known
            && at.is_some()
            && at == thread.updated_at
        {
            return Ok(read);
        }
        let policy = (&self.policy, login);
        let read = read::read(&self.github, token, thread, policy).await?;
        let known = (thread.updated_at, read.clone());
        self.lock().known.insert(thread.url.clone(), known);
        Ok(read)
    }

    /// `None` for a pull request that needs a real review.
    async fn entry(
        &self,
        token: &str,
        thread: Thread,
        login: &str,
    ) -> Result<Option<Result<Entry, Reason>>> {
        let read = self.content(token, &thread, login).await?;
        let content = match read.content {
            None => return Ok(None),
            Some(Err(why)) => return Ok(Some(Err(why))),
            Some(Ok(content)) => content,
        };
        let mut facts = facts::facts(&self.github, token, &thread, true).await?;
        if facts.mergeable() == "unknown" {
            // The question made GitHub find out.
            tokio::time::sleep(self.pace.settle).await;
            facts = facts::facts(&self.github, token, &thread, true).await?;
        }
        if !facts.is_open() {
            return Ok(None);
        }
        if facts.sha() != read.sha {
            return Ok(Some(Err(Reason::Unknown)));
        }
        Ok(Some(Entry::new(thread, content, &facts, login)))
    }

    pub fn view(&self) -> SafeView {
        let state = self.lock();
        let found = state.found.as_ref();
        let left_out = found.map(|f| {
            let left_out = f.left_out.iter().map(|(reason, pulls)| LeftOut {
                reason: *reason,
                text: reason.text(),
                pulls: pulls.clone(),
            });
            left_out.collect()
        });
        let errors = found.iter().flat_map(|f| f.errors.iter());
        SafeView {
            pulls: found.map(|f| f.pulls.clone()),
            left_out: left_out.unwrap_or_default(),
            read_at: state.read_at,
            looking: state.looking,
            errors: state.error.iter().chain(errors).cloned().collect(),
            batch: state.batch.as_ref().map(Batch::view),
        }
    }
}
