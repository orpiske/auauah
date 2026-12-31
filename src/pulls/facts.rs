//! What GitHub knows about one pull request, and what that means for its
//! author and its reviewers.

use super::Kind;
use crate::github::{GitHub, Thread};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Checks on one page, the most GitHub gives.
const PER_PAGE: usize = 100;
/// Pages of checks read at most, so that a wrong answer ends.
const PAGES: usize = 20;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct User {
    pub login: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Details {
    head: Head,
    /// `dirty` for a conflict, `clean` when nothing keeps it from a merge.
    mergeable_state: String,
    requested_reviewers: Vec<User>,
    /// `open` or `closed`.
    state: String,
    merged: bool,
    additions: u64,
    deletions: u64,
    created_at: Option<DateTime<Utc>>,
}

/// What the checks of the newest commit say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Checks {
    /// None ran, or all of them were skipped.
    None,
    Running,
    Failed,
    /// The names of those that passed.
    Passed(BTreeSet<String>),
}

#[derive(Debug, Default, Deserialize)]
struct Head {
    sha: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Review {
    user: Option<User>,
    state: String,
    /// The commit that was reviewed.
    commit_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Comment {
    id: u64,
    /// The first comment of its thread.
    in_reply_to_id: Option<u64>,
    user: Option<User>,
    original_commit_id: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct CheckRuns {
    check_runs: Vec<CheckRun>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct CheckRun {
    name: String,
    /// `None` while it runs.
    conclusion: Option<String>,
}

/// The older way to report a check.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Statuses {
    statuses: Vec<Status>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Status {
    context: String,
    state: String,
}

/// Everything read about one pull request.
#[derive(Debug, Default)]
pub struct Facts {
    details: Details,
    reviews: Vec<Review>,
    comments: Vec<Comment>,
    runs: Vec<CheckRun>,
    statuses: Vec<Status>,
}

impl Facts {
    /// Read the comments and the checks too.
    async fn add_own(
        &mut self,
        github: &GitHub,
        token: &str,
        repo: &str,
        pull: &str,
    ) -> Result<()> {
        let page = [("per_page", "100".to_owned())];
        let commit = format!("{repo}/commits/{}", self.details.head.sha);
        let comments = format!("{pull}/comments");
        let status = format!("{commit}/status");
        let ((comments, _), runs, (status, _)) = tokio::try_join!(
            github.get(token, &comments, &page),
            check_runs(github, token, &commit),
            github.get::<Statuses>(token, &status, &page),
        )?;
        self.comments = comments;
        self.runs = runs;
        self.statuses = status.statuses;
        Ok(())
    }

    /// What the reviewers say now: the last word of each that counts.
    fn verdicts(&self) -> BTreeMap<&str, &Review> {
        let mut verdicts = BTreeMap::new();
        for review in &self.reviews {
            let Some(user) = &review.user else { continue };
            // A comment does not take back an approval or a rejection.
            if matches!(
                review.state.as_str(),
                "APPROVED" | "CHANGES_REQUESTED" | "DISMISSED"
            ) {
                verdicts.insert(user.login.as_str(), review);
            }
        }
        verdicts
    }

    /// Whether `review` is about the newest commit.
    fn is_current(&self, review: &Review) -> bool {
        review.commit_id.as_ref() == Some(&self.details.head.sha)
    }

    /// Who asks for changes that no push has followed.
    fn asks_for_changes(&self) -> Option<&str> {
        let mut verdicts = self.verdicts().into_iter();
        let (reviewer, _) =
            verdicts.find(|(_, r)| r.state == "CHANGES_REQUESTED" && self.is_current(r))?;
        Some(reviewer)
    }

    fn is_approved(&self) -> bool {
        let verdicts = self.verdicts();
        let states = || verdicts.values().map(|r| r.state.as_str());
        states().any(|s| s == "APPROVED") && !states().any(|s| s == "CHANGES_REQUESTED")
    }

    fn failed(&self) -> Vec<&str> {
        let runs = self.runs.iter().filter(|run| {
            let conclusion = run.conclusion.as_deref();
            matches!(
                conclusion,
                Some("failure" | "timed_out" | "startup_failure" | "action_required")
            )
        });
        let statuses = self.statuses.iter();
        let statuses = statuses.filter(|s| matches!(s.state.as_str(), "failure" | "error"));
        runs.map(|r| r.name.as_str())
            .chain(statuses.map(|s| s.context.as_str()))
            .collect()
    }

    /// What all the checks say together. Only a clear success passes.
    pub fn checks(&self) -> Checks {
        let good = |c: &str| matches!(c, "success" | "neutral" | "skipped");
        let mut runs = self.runs.iter().filter_map(|r| r.conclusion.as_deref());
        let bad = |s: &Status| !matches!(s.state.as_str(), "success" | "pending");
        if !runs.all(good) || self.statuses.iter().any(bad) {
            return Checks::Failed;
        }
        if self.checks_run() {
            return Checks::Running;
        }
        let runs = self.runs.iter();
        let runs = runs.filter(|r| r.conclusion.as_deref() == Some("success"));
        let passed: BTreeSet<String> = runs
            .map(|r| r.name.clone())
            .chain(self.statuses.iter().map(|s| s.context.clone()))
            .collect();
        if passed.is_empty() {
            Checks::None
        } else {
            Checks::Passed(passed)
        }
    }

    pub fn sha(&self) -> &str {
        &self.details.head.sha
    }

    pub const fn is_merged(&self) -> bool {
        self.details.merged
    }

    pub fn is_open(&self) -> bool {
        self.details.state == "open"
    }

    /// What GitHub says about a merge, such as `clean` or `blocked`.
    pub fn mergeable(&self) -> &str {
        &self.details.mergeable_state
    }

    /// Lines added and removed.
    pub const fn lines(&self) -> u64 {
        self.details.additions + self.details.deletions
    }

    pub const fn created_at(&self) -> Option<DateTime<Utc>> {
        self.details.created_at
    }

    /// Whether a reviewer waits for something: changes, or an answer to the
    /// last word in a thread, which is not of `login`.
    pub fn is_discussed(&self, login: &str) -> bool {
        let verdicts = self.verdicts();
        let mut verdicts = verdicts.values();
        verdicts.any(|r| r.state == "CHANGES_REQUESTED") || self.unanswered(login) > 0
    }

    /// Whether `login` approved the newest commit.
    pub fn is_approved_by(&self, login: &str) -> bool {
        let verdicts = self.verdicts();
        let own = verdicts.get(login);
        own.is_some_and(|r| r.state == "APPROVED" && self.is_current(r))
    }

    fn checks_run(&self) -> bool {
        self.runs.iter().any(|run| run.conclusion.is_none())
            || self.statuses.iter().any(|s| s.state == "pending")
    }

    /// Threads on the newest commit in which someone else has the last word.
    fn unanswered(&self, login: &str) -> usize {
        let mut threads: BTreeMap<u64, (&Comment, &Comment)> = BTreeMap::new();
        for comment in &self.comments {
            let first = comment.in_reply_to_id.unwrap_or(comment.id);
            let thread = threads.entry(first).or_insert((comment, comment));
            thread.1 = comment;
        }
        let waits = |(first, last): &&(&Comment, &Comment)| {
            let author = last.user.as_ref().map(|u| u.login.as_str());
            first.original_commit_id == self.details.head.sha && author != Some(login)
        };
        threads.values().filter(waits).count()
    }

    /// What the author can do for their own pull request: fix or merge it.
    pub fn own(&self, login: &str) -> Option<(Kind, String)> {
        let fix = self.to_fix(login).map(|what| (Kind::Own, what));
        fix.or_else(|| self.to_merge().map(|what| (Kind::Ready, what.into())))
    }

    fn to_fix(&self, login: &str) -> Option<String> {
        if self.has_conflict() {
            return Some("It has a conflict with the base branch.".into());
        }
        let failed = self.failed();
        if let Some(first) = failed.first() {
            return Some(match failed.len() {
                1 => format!("A check fails: {first}."),
                n => format!("{n} checks fail: {first} and others."),
            });
        }
        if let Some(reviewer) = self.asks_for_changes() {
            return Some(format!("{reviewer} asks for changes."));
        }
        match self.unanswered(login) {
            0 => None,
            1 => Some("A review comment is unanswered.".into()),
            n => Some(format!("{n} review comments are unanswered.")),
        }
    }

    fn to_merge(&self) -> Option<&'static str> {
        let ready = self.is_approved() && !self.checks_run();
        if !ready || !self.is_ready() {
            return None;
        }
        let verdicts = self.verdicts();
        let mut approvals = verdicts.values().filter(|r| r.state == "APPROVED");
        Some(if approvals.any(|r| self.is_current(r)) {
            "Approved and green: it can be merged."
        } else {
            "Green, and approved before the last push: it can be merged."
        })
    }

    /// Whether the author pushed after the person asked for changes.
    pub fn answers(&self, login: &str) -> bool {
        let verdicts = self.verdicts();
        let own = verdicts.get(login);
        own.is_some_and(|r| r.state == "CHANGES_REQUESTED" && !self.is_current(r))
    }

    /// Whether the person reviewed an earlier commit.
    pub fn reviewed_before(&self, login: &str) -> bool {
        let mut own = self.reviews.iter();
        own.any(|r| r.user.as_ref().is_some_and(|u| u.login == login) && !self.is_current(r))
    }

    pub fn has_conflict(&self) -> bool {
        self.details.mergeable_state == "dirty"
    }

    /// Whether nothing on GitHub keeps it from a merge.
    pub fn is_ready(&self) -> bool {
        self.details.mergeable_state == "clean"
    }

    /// Who has to act, if that is known, and why nothing happens with it.
    pub fn stuck(&self, thread: &Thread) -> (Option<String>, String) {
        let author = || thread.author.clone();
        if thread.draft {
            return (author(), "It is a draft.".into());
        }
        if self.has_conflict() {
            return (author(), "It has a conflict with the base branch.".into());
        }
        if let Some(reviewer) = self.asks_for_changes() {
            let what = format!("The author has not answered the review of {reviewer}.");
            return (author(), what);
        }
        if self.is_approved() {
            return (None, "It is approved, and nobody merged it.".into());
        }
        let asked = self.details.requested_reviewers.iter();
        let asked: Vec<&str> = asked.map(|u| u.login.as_str()).collect();
        if let Some(first) = asked.first() {
            let what = format!("A review of {} is asked for.", asked.join(", "));
            return (Some((*first).to_owned()), what);
        }
        let what = if self.reviews.is_empty() {
            "Nobody has reviewed it."
        } else {
            "It was reviewed, without an approval."
        };
        (None, what.into())
    }
}

/// `repos/owner/name` and the number of a pull request.
fn place(thread: &Thread) -> Option<(String, &str)> {
    let (repo, number) = thread.reference.split_once('#')?;
    Some((format!("/repos/{repo}"), number))
}

/// All the checks of `commit`: one that is not seen may have failed.
async fn check_runs(github: &GitHub, token: &str, commit: &str) -> Result<Vec<CheckRun>> {
    let path = format!("{commit}/check-runs");
    let mut all = Vec::new();
    for page in 1..=PAGES {
        let query = [
            ("per_page", PER_PAGE.to_string()),
            ("page", page.to_string()),
        ];
        let (runs, _) = github.get::<CheckRuns>(token, &path, &query).await?;
        let last = runs.check_runs.len() < PER_PAGE;
        all.extend(runs.check_runs);
        if last {
            break;
        }
    }
    Ok(all)
}

/// Read only the pull request itself, without its reviews and checks.
pub async fn outline(github: &GitHub, token: &str, thread: &Thread) -> Result<Facts> {
    let (repo, number) = place(thread).context("not a pull request")?;
    let pull = format!("{repo}/pulls/{number}");
    let (details, _) = github.get::<Details>(token, &pull, &[]).await?;
    Ok(Facts {
        details,
        ..Facts::default()
    })
}

/// Read what decides whose move it is. The checks and the comments matter
/// only for the person's own pull requests.
pub async fn facts(github: &GitHub, token: &str, thread: &Thread, own: bool) -> Result<Facts> {
    let (repo, number) = place(thread).context("not a pull request")?;
    let pull = format!("{repo}/pulls/{number}");
    let page = [("per_page", "100".to_owned())];
    let reviews = format!("{pull}/reviews");
    let ((details, _), (reviews, _)) = tokio::try_join!(
        github.get::<Details>(token, &pull, &[]),
        github.get::<Vec<Review>>(token, &reviews, &page),
    )?;
    let mut facts = Facts {
        details,
        reviews,
        ..Facts::default()
    };
    if own {
        facts.add_own(github, token, &repo, &pull).await?;
    }
    Ok(facts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by(login: &str) -> Option<User> {
        Some(User {
            login: login.into(),
        })
    }

    fn review(login: &str, state: &str, commit: &str) -> Review {
        Review {
            user: by(login),
            state: state.into(),
            commit_id: Some(commit.into()),
        }
    }

    /// A pull request whose newest commit is `new`.
    fn pull(mergeable_state: &str, reviews: Vec<Review>) -> Facts {
        Facts {
            details: Details {
                head: Head { sha: "new".into() },
                mergeable_state: mergeable_state.into(),
                ..Details::default()
            },
            reviews,
            ..Facts::default()
        }
    }

    fn run(conclusion: Option<&str>) -> CheckRun {
        CheckRun {
            name: "lint".into(),
            conclusion: conclusion.map(Into::into),
        }
    }

    #[test]
    fn an_own_pull_request_waits_for_the_first_thing_to_do() {
        let own = |facts: &Facts| facts.own("me").map_or_else(String::new, |(_, what)| what);
        assert!(own(&pull("dirty", vec![])).contains("conflict"));
        let mut failing = pull("unstable", vec![]);
        failing.runs = vec![run(Some("success")), run(Some("failure"))];
        assert_eq!(own(&failing), "A check fails: lint.");
        let rejected = |commit| pull("blocked", vec![review("ann", "CHANGES_REQUESTED", commit)]);
        assert_eq!(own(&rejected("new")), "ann asks for changes.");
        // The author pushed: it is the reviewer's move.
        assert_eq!(own(&rejected("old")), "");
    }

    #[test]
    fn an_approved_pull_request_can_be_merged_when_its_checks_are_done() {
        let mut approved = pull(
            "clean",
            vec![
                review("ann", "CHANGES_REQUESTED", "old"),
                review("ann", "APPROVED", "new"),
                review("ann", "COMMENTED", "new"),
            ],
        );
        let (kind, what) = approved.own("me").unwrap();
        assert!(kind == Kind::Ready && what.contains("can be merged"));
        approved.runs = vec![run(None)];
        assert_eq!(approved.own("me"), None);
        assert_eq!(pull("clean", vec![]).own("me"), None);
    }

    #[test]
    fn only_a_clear_success_of_every_check_passes() {
        let checks = |conclusions: &[Option<&str>]| {
            let mut facts = pull("clean", vec![]);
            facts.runs = conclusions.iter().map(|c| run(*c)).collect();
            facts.checks()
        };
        assert_eq!(checks(&[]), Checks::None);
        assert_eq!(checks(&[Some("skipped")]), Checks::None);
        assert_eq!(checks(&[Some("success"), None]), Checks::Running);
        assert_eq!(checks(&[None, Some("cancelled")]), Checks::Failed);
        let passed = Checks::Passed(BTreeSet::from(["lint".to_owned()]));
        assert_eq!(checks(&[Some("success"), Some("neutral")]), passed);
        let mut old = pull("clean", vec![]);
        old.statuses = vec![Status {
            context: "ci".into(),
            state: "error".into(),
        }];
        assert_eq!(old.checks(), Checks::Failed);
    }

    #[test]
    fn an_approval_before_the_last_push_says_so() {
        let approved = pull("clean", vec![review("ann", "APPROVED", "old")]);
        let (_, what) = approved.own("me").unwrap();
        assert!(what.contains("approved before the last push"));
    }

    #[test]
    fn a_comment_waits_until_it_is_answered_or_followed_by_a_push() {
        let comment = |id, first, login: &str, commit: &str| Comment {
            id,
            in_reply_to_id: first,
            user: by(login),
            original_commit_id: commit.into(),
        };
        let mut facts = pull("clean", vec![]);
        facts.comments = vec![
            comment(1, None, "ann", "new"),
            comment(2, None, "ann", "new"),
            comment(3, None, "ann", "old"),
            comment(4, Some(1), "me", "new"),
        ];
        let (kind, what) = facts.own("me").unwrap();
        assert_eq!(
            (kind, what.as_str()),
            (Kind::Own, "A review comment is unanswered.")
        );
    }

    #[test]
    fn a_push_after_a_rejection_is_the_reviewers_move() {
        let rejected = |commit| pull("clean", vec![review("me", "CHANGES_REQUESTED", commit)]);
        assert!(rejected("old").answers("me") && !rejected("new").answers("me"));
    }
}
