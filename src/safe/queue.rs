//! Merging what the person chose, one after another. Each pull request is
//! read again right before its merge, and GitHub merges only the commit that
//! was read.

use super::{
    Chosen, Safe,
    read::{self, Content, Entry},
    rules::{self, Reason},
    store::Action,
};
use crate::{
    github::Refusal,
    pulls::facts::{self, Facts, User},
};
use anyhow::{Context, Result, bail};
use chrono::{TimeDelta, Utc};
use reqwest::{Method, StatusCode};
use serde::Serialize;
use serde_json::json;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// Dependabot stops to rebase a pull request that is this old by itself.
const FORGOTTEN: TimeDelta = TimeDelta::days(30);

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Next,
    Merging,
    /// It is tried again.
    Waits,
    Merged,
    /// It changed, or something keeps it from the merge.
    Skipped,
    /// The person stopped before its turn.
    Stopped,
}

impl Stage {
    const fn is_open(self) -> bool {
        matches!(self, Self::Next | Self::Waits)
    }
}

/// How an attempt ended.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Merged(&'static str),
    Waits(String),
    Skipped(String),
}

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    #[serde(flatten)]
    entry: Entry,
    stage: Stage,
    note: String,
    /// When it was first tried, and when to try it again.
    #[serde(skip)]
    since: Option<Instant>,
    #[serde(skip)]
    due: Option<Instant>,
    /// Dependabot was asked for a rebase.
    #[serde(skip)]
    asked: bool,
}

#[derive(Debug)]
pub struct Batch {
    id: i64,
    items: Vec<Item>,
    running: bool,
    stopping: bool,
}

#[derive(Debug, Serialize)]
pub struct BatchView {
    pub items: Vec<Item>,
    pub running: bool,
    /// It ends after the current one.
    pub stopping: bool,
}

impl Batch {
    pub fn view(&self) -> BatchView {
        BatchView {
            items: self.items.clone(),
            running: self.running,
            stopping: self.stopping,
        }
    }
}

/// What to say in place of an attempt.
fn next_note(entry: &Entry) -> String {
    let repo = read::repo(&entry.thread);
    let name = repo.rsplit('/').next().unwrap_or(repo);
    format!("Waits for its turn in {name}.")
}

impl Item {
    fn new(entry: Entry) -> Self {
        Self {
            note: next_note(&entry),
            entry,
            stage: Stage::Next,
            since: None,
            due: None,
            asked: false,
        }
    }

    fn is_due(&self) -> bool {
        self.stage.is_open() && self.due.is_none_or(|due| due <= Instant::now())
    }

    fn set(&mut self, stage: Stage, note: impl Into<String>) {
        self.stage = stage;
        self.note = note.into();
    }
}

/// Whether trying again may help.
fn is_temporary(error: &anyhow::Error) -> bool {
    let Some(refusal) = error.downcast_ref::<Refusal>() else {
        // There was no answer. If it did merge, the next look tells.
        return true;
    };
    let said = refusal.message.to_lowercase();
    refusal.status.is_server_error()
        || matches!(
            refusal.status,
            StatusCode::CONFLICT | StatusCode::TOO_MANY_REQUESTS
        )
        || said.contains("rate limit")
        || said.contains("base branch was modified")
}

fn failed(what: &str, error: &anyhow::Error) -> Outcome {
    if is_temporary(error) {
        Outcome::Waits(format!("Tried again soon: {what}: {error:#}."))
    } else {
        Outcome::Skipped(format!("{what}: {error:#}."))
    }
}

impl Safe {
    /// Merge `chosen`, in this order. An error when others are being merged,
    /// or when one of them is not on the list any more as the person saw it.
    pub fn merge(self: &Arc<Self>, chosen: &[Chosen]) -> Result<()> {
        let mut state = self.lock();
        if state.batch.as_ref().is_some_and(|b| b.running) {
            bail!("others are being merged");
        }
        let listed = state.found.as_ref().map_or(&[][..], |f| &f.pulls);
        let mut items: Vec<Item> = Vec::new();
        for Chosen { reference, sha } in chosen {
            let same = |e: &&Entry| &e.thread.reference == reference && &e.sha == sha;
            let Some(entry) = listed.iter().find(same) else {
                bail!("{reference} changed since you looked: look at the list again");
            };
            if items.iter().all(|i| &i.entry.thread.reference != reference) {
                items.push(Item::new(entry.clone()));
            }
        }
        if items.is_empty() {
            bail!("nothing was chosen");
        }
        state.batch = Some(Batch {
            id: self.store.start()?,
            items,
            running: true,
            stopping: false,
        });
        drop(state);
        tokio::spawn(Arc::clone(self).work());
        Ok(())
    }

    /// Finish the merge that runs, and start no other.
    pub fn stop(&self) {
        if let Some(batch) = &mut self.lock().batch {
            batch.stopping = batch.running;
        }
        self.stopped.notify_one();
    }

    /// Forget a batch that is over.
    pub fn close(&self) {
        let mut state = self.lock();
        if state.batch.as_ref().is_some_and(|b| !b.running) {
            state.batch = None;
        }
    }

    async fn work(self: Arc<Self>) {
        while let Some(wait) = self.next() {
            match wait {
                Ok(index) => self.turn(index).await,
                Err(wait) => {
                    // The time is up, or the person stopped it.
                    let _ = tokio::time::timeout(wait, self.stopped.notified()).await;
                }
            }
        }
        // The list still has what was merged.
        self.look();
    }

    /// The next one to try, or how long nothing is to do. `None` at the end.
    fn next(&self) -> Option<Result<usize, Duration>> {
        let mut state = self.lock();
        let batch = state.batch.as_mut()?;
        if batch.stopping {
            let open = batch.items.iter_mut().filter(|i| i.stage.is_open());
            open.for_each(|i| i.set(Stage::Stopped, "You stopped before it was merged."));
        }
        if let Some(index) = batch.items.iter().position(Item::is_due) {
            if let Some(item) = batch.items.get_mut(index) {
                item.since.get_or_insert_with(Instant::now);
                item.set(Stage::Merging, "Checking it once more, then merging.");
            }
            return Some(Ok(index));
        }
        let open = batch.items.iter().filter(|i| i.stage.is_open());
        let Some(due) = open.filter_map(|i| i.due).min() else {
            batch.running = false;
            batch.stopping = false;
            return None;
        };
        drop(state);
        Some(Err(due.saturating_duration_since(Instant::now())))
    }

    async fn turn(&self, index: usize) {
        let batch = self.lock().batch.as_ref().and_then(|b| {
            let item = b.items.get(index)?;
            Some((b.id, item.clone()))
        });
        let Some((id, mut item)) = batch else { return };
        let outcome = Box::pin(self.attempt(id, &mut item)).await;
        let outcome = outcome.unwrap_or_else(|e| failed("it could not be checked", &e));
        let waited = item.since.map_or(Duration::ZERO, |since| since.elapsed());
        match outcome {
            Outcome::Merged(note) => item.set(Stage::Merged, note),
            Outcome::Skipped(why) => item.set(Stage::Skipped, format!("Skipped: {why}")),
            Outcome::Waits(why) if waited >= self.pace.patience => {
                item.set(Stage::Skipped, format!("Skipped after a long wait: {why}"));
            }
            Outcome::Waits(why) => {
                let recheck = self.pace.recheck;
                let wait = (waited / 4).clamp(recheck, recheck * 5);
                item.due = Some(Instant::now() + wait);
                item.set(Stage::Waits, why);
            }
        }
        self.keep(index, item);
    }

    fn keep(&self, index: usize, item: Item) {
        let mut state = self.lock();
        if item.stage == Stage::Merged
            && let Some(found) = &mut state.found
        {
            let url = &item.entry.thread.url;
            found.pulls.retain(|e| &e.thread.url != url);
        }
        let items = state.batch.as_mut().map(|b| &mut b.items);
        if let Some(place) = items.and_then(|i| i.get_mut(index)) {
            *place = item;
        }
    }

    async fn attempt(&self, batch: i64, item: &mut Item) -> Result<Outcome> {
        let token = self.github.token().await?;
        let (user, _) = self.github.get::<User>(&token, "/user", &[]).await?;
        let thread = &item.entry.thread;
        // The rest is not worth reading while it has a conflict.
        let outline = facts::outline(&self.github, &token, thread).await?;
        if outline.is_merged() {
            return Ok(Outcome::Merged("Merged."));
        }
        if !outline.is_open() {
            return Ok(Outcome::Skipped("it was closed.".into()));
        }
        let changed = outline.sha() != item.entry.sha;
        let sha = outline.sha().to_owned();
        if changed && let Some(why) = self.differs(&token, item, &outline, &user.login).await? {
            return Ok(Outcome::Skipped(why));
        }
        let facts = match outline.mergeable() {
            "dirty" | "behind" | "unknown" => outline,
            _ => facts::facts(&self.github, &token, thread, true).await?,
        };
        if facts.sha() != sha {
            return Ok(Outcome::Waits("It got a new commit just now.".into()));
        }
        self.decide(&token, batch, item, (&facts, &user.login))
            .await
    }

    async fn decide(
        &self,
        token: &str,
        batch: i64,
        item: &mut Item,
        (facts, login): (&Facts, &str),
    ) -> Result<Outcome> {
        match rules::judge(facts, login, item.entry.own) {
            Ok(checks) if checks.is_superset(&item.entry.checks) => {
                self.approve_and_merge(token, batch, item, (facts, login))
                    .await
            }
            Ok(_) => Ok(Outcome::Waits("Waits for all of its checks.".into())),
            Err(why) => self.kept(token, batch, item, (facts, why)).await,
        }
    }

    /// Why the commit that `facts` are about is not what the person agreed
    /// to. A rebase by Dependabot is: it has the same updates.
    async fn differs(
        &self,
        token: &str,
        item: &Item,
        facts: &Facts,
        login: &str,
    ) -> Result<Option<String>> {
        if matches!(item.entry.content, Content::Docs { .. }) {
            return Ok(Some("it got a new commit after you looked.".into()));
        }
        let policy = (&self.policy, login);
        let read = read::read(&self.github, token, &item.entry.thread, policy).await?;
        if read.sha != facts.sha() {
            // It changes right now: the next attempt sees what comes out.
            bail!("it got a new commit just now");
        }
        Ok(match read.content {
            Some(Ok(content)) if content == item.entry.content => None,
            _ => Some("it is another update than the one you saw.".into()),
        })
    }

    /// What to do about `why`, which keeps `item` from its merge.
    async fn kept(
        &self,
        token: &str,
        batch: i64,
        item: &mut Item,
        (facts, why): (&Facts, Reason),
    ) -> Result<Outcome> {
        let update = matches!(item.entry.content, Content::Update(_));
        let rebased = facts.sha() != item.entry.sha;
        Ok(match why {
            Reason::Conflict if update => {
                self.ask_for_rebase(token, batch, item, facts).await?;
                let note = "Waits for Dependabot to rebase it, then for its checks.";
                Outcome::Waits(note.into())
            }
            Reason::Running => Outcome::Waits("Waits for its checks.".into()),
            // They did not start yet.
            Reason::NoChecks if rebased => Outcome::Waits("Waits for its checks.".into()),
            Reason::Unknown => {
                Outcome::Waits("Waits for GitHub to tell if it can be merged.".into())
            }
            Reason::Conflict => Outcome::Skipped("it has a conflict with its base branch.".into()),
            Reason::Failed => Outcome::Skipped("a check failed.".into()),
            Reason::Discussed => Outcome::Skipped("a review waits for an answer.".into()),
            _ => Outcome::Skipped(format!("{}.", why.text())),
        })
    }

    /// Dependabot rebases by itself, but not what is a month old.
    async fn ask_for_rebase(
        &self,
        token: &str,
        batch: i64,
        item: &mut Item,
        facts: &Facts,
    ) -> Result<()> {
        let old = |at| Utc::now() - at > FORGOTTEN;
        if item.asked || !facts.created_at().is_some_and(old) {
            return Ok(());
        }
        let pull = read::path(&item.entry.thread)?;
        let path = format!("{}/comments", pull.replace("/pulls/", "/issues/"));
        let body = json!({ "body": "@dependabot rebase" });
        let sent = self.github.change(Method::POST, token, &path, &body).await;
        sent.context("Dependabot could not be asked for a rebase")?;
        item.asked = true;
        self.note(batch, item, facts, Action::AskedForRebase);
        Ok(())
    }

    async fn approve_and_merge(
        &self,
        token: &str,
        batch: i64,
        item: &Item,
        (facts, login): (&Facts, &str),
    ) -> Result<Outcome> {
        let pull = read::path(&item.entry.thread)?;
        let repo = read::repo(&item.entry.thread);
        let method = self.repository(token, repo).await?.method();
        let approve = !item.entry.own && !facts.is_approved_by(login);
        if approve {
            let path = format!("{pull}/reviews");
            let body = json!({ "commit_id": facts.sha(), "event": "APPROVE" });
            if let Err(e) = self.github.change(Method::POST, token, &path, &body).await {
                return Ok(failed("it could not be approved", &e));
            }
            self.note(batch, item, facts, Action::Approved);
        }
        let path = format!("{pull}/merge");
        let body = json!({ "sha": facts.sha(), "merge_method": method });
        if let Err(e) = self.github.change(Method::PUT, token, &path, &body).await {
            return Ok(failed("GitHub did not merge it", &e));
        }
        self.note(batch, item, facts, Action::Merged);
        Ok(Outcome::Merged(if item.entry.own {
            "Merged."
        } else {
            "Approved and merged."
        }))
    }

    /// Keep a record. What was done stays done when that fails.
    fn note(&self, batch: i64, item: &Item, facts: &Facts, action: Action) {
        let reference = &item.entry.thread.reference;
        if let Err(e) = self.store.note(batch, reference, facts.sha(), action) {
            self.lock().error = Some(format!("The merges cannot be recorded. {e:#}"));
        }
    }
}
