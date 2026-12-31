//! Reading a pull request as far as the rules need it.

use super::rules::{self, Bump, Reason, Size};
use crate::{
    github::{GitHub, Thread},
    pulls::facts::{self, Facts, User},
    settings::Settings,
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const DEPENDABOT: &str = "dependabot[bot]";
/// Commits or files of one page, the most GitHub gives.
const PER_PAGE: usize = 100;

/// Who counts as known, and what as small.
#[derive(Clone, Debug)]
pub struct Policy {
    /// In lower case.
    people: BTreeSet<String>,
    /// A repository and a person known only there, both in lower case.
    local: BTreeSet<(String, String)>,
    doc_lines: u64,
}

impl Policy {
    pub fn new(settings: &Settings) -> Self {
        let lower = |name: &String| name.to_ascii_lowercase();
        let local = settings.projects.iter().flat_map(|p| {
            let repo = lower(&p.repo);
            p.people.iter().map(move |who| (repo.clone(), lower(who)))
        });
        Self {
            people: settings.safe.people.iter().map(lower).collect(),
            local: local.collect(),
            doc_lines: settings.safe.doc_lines,
        }
    }

    fn knows(&self, who: &str, repo: &str) -> bool {
        let (who, repo) = (who.to_ascii_lowercase(), repo.to_ascii_lowercase());
        self.people.contains(&who) || self.local.contains(&(repo, who))
    }
}

/// A file of a documentation change.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Change {
    #[serde(rename(deserialize = "filename"))]
    pub path: String,
    /// Its changed lines, as `git diff` shows them.
    pub patch: Option<String>,
    #[serde(skip_serializing)]
    previous_filename: Option<String>,
    #[serde(default, skip_serializing)]
    changes: u64,
}

impl Change {
    /// Whether it is a text for people, and was one before, and all of its
    /// change can be shown.
    fn is_doc(&self) -> bool {
        let before = self.previous_filename.as_deref();
        let shown = self.patch.is_some() || (self.changes == 0 && before.is_some());
        rules::is_doc(&self.path) && before.is_none_or(rules::is_doc) && shown
    }
}

/// What a pull request does, when it is of a kind that can be safe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Update(BTreeSet<Bump>),
    Docs { files: Vec<Change>, lines: u64 },
}

/// What was read of the commit `sha`.
#[derive(Clone, Debug)]
pub struct Read {
    pub sha: String,
    /// `None` for a pull request of another kind, which needs a real review.
    pub content: Option<Result<Content, Reason>>,
}

#[derive(Deserialize)]
struct Commit {
    sha: String,
    author: Option<User>,
    commit: Details,
}

#[derive(Deserialize)]
struct Details {
    message: String,
    verification: Option<Verification>,
}

#[derive(Deserialize)]
struct Verification {
    verified: bool,
}

impl Commit {
    /// Anyone can write Dependabot's name into a commit, but not sign for it.
    fn is_dependabots(&self) -> bool {
        let signed = self.commit.verification.as_ref();
        self.author.as_ref().is_some_and(|a| a.login == DEPENDABOT)
            && signed.is_some_and(|v| v.verified)
    }
}

pub fn is_dependabots(thread: &Thread) -> bool {
    thread.author.as_deref() == Some(DEPENDABOT)
}

/// `owner/name` of the repository of `thread`.
pub fn repo(thread: &Thread) -> &str {
    thread.reference.split('#').next().unwrap_or_default()
}

/// Where the API has `thread`.
pub fn path(thread: &Thread) -> Result<String> {
    let parts = thread.reference.split_once('#');
    let (repo, number) = parts.context("not a pull request")?;
    Ok(format!("/repos/{repo}/pulls/{number}"))
}

fn page() -> [(&'static str, String); 1] {
    [("per_page", PER_PAGE.to_string())]
}

/// Read what `thread` does. `login` is the person.
pub async fn read(
    github: &GitHub,
    token: &str,
    thread: &Thread,
    (policy, login): (&Policy, &str),
) -> Result<Read> {
    if is_dependabots(thread) {
        return update(github, token, thread).await;
    }
    let facts = facts::outline(github, token, thread).await?;
    let sha = facts.sha().to_owned();
    let lines = facts.lines();
    let other = Read { sha, content: None };
    if lines > policy.doc_lines {
        return Ok(other);
    }
    let path = format!("{}/files", path(thread)?);
    let (files, _) = github.get::<Vec<Change>>(token, &path, &page()).await?;
    if files.is_empty() || files.len() >= PER_PAGE || !files.iter().all(Change::is_doc) {
        return Ok(other);
    }
    let author = thread.author.as_deref().unwrap_or_default();
    let known = author == login || policy.knows(author, repo(thread));
    let docs = known.then_some(Content::Docs { files, lines });
    Ok(Read {
        content: Some(docs.ok_or(Reason::Stranger)),
        ..other
    })
}

async fn update(github: &GitHub, token: &str, thread: &Thread) -> Result<Read> {
    let path = format!("{}/commits", path(thread)?);
    let (commits, _) = github.get::<Vec<Commit>>(token, &path, &page()).await?;
    let last = commits.last().context("it has no commits")?;
    let content = if commits.iter().all(Commit::is_dependabots) {
        let read = commits.iter().map(|c| rules::updates(&c.commit.message));
        let read: Result<Vec<_>, Reason> = read.collect();
        read.map(|sets| Content::Update(sets.into_iter().flatten().collect()))
    } else {
        Err(Reason::Touched)
    };
    Ok(Read {
        sha: last.sha.clone(),
        content: Some(content),
    })
}

/// A pull request that is safe to merge, as the page shows it.
#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    #[serde(flatten)]
    pub thread: Thread,
    /// The commit that was read: no other one is merged in its place.
    pub sha: String,
    pub kind: Kind,
    pub what: String,
    /// The person's own, which GitHub does not let them approve.
    pub own: bool,
    /// The files of a documentation change.
    pub files: Vec<Change>,
    #[serde(skip)]
    pub content: Content,
    /// The names of the checks that passed.
    #[serde(skip)]
    pub checks: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Patch,
    Minor,
    Docs,
}

fn plural(count: usize, one: &str) -> String {
    let s = if count == 1 { "" } else { "s" };
    format!("{count} {one}{s}")
}

fn described(content: &Content, own: bool) -> (Kind, String) {
    match content {
        Content::Docs { files, lines } => {
            let lines = usize::try_from(*lines).unwrap_or(usize::MAX);
            let by = if own { "" } else { ", by someone you know" };
            let files = plural(files.len(), "documentation file");
            let what = format!("{} in {files}{by}.", plural(lines, "line"));
            (Kind::Docs, what)
        }
        Content::Update(bumps) => {
            let minor = bumps.iter().filter(|b| b.size == Size::Minor).count();
            let patch = bumps.len() - minor;
            match (minor, patch) {
                (1, 0) => (Kind::Minor, "Minor update.".into()),
                (0, 1) => (Kind::Patch, "Patch update.".into()),
                (0, _) => (Kind::Patch, format!("{patch} patch updates.")),
                (_, 0) => (Kind::Minor, format!("{minor} minor updates.")),
                _ => {
                    let patch = plural(patch, "patch update");
                    (Kind::Minor, format!("{minor} minor and {patch}."))
                }
            }
        }
    }
}

impl Entry {
    /// The entry for `content` of the commit `facts` are about, if nothing
    /// keeps the person from merging it.
    pub fn new(
        thread: Thread,
        content: Content,
        facts: &Facts,
        login: &str,
    ) -> Result<Self, Reason> {
        let own = thread.author.as_deref() == Some(login);
        let checks = rules::judge(facts, login, own)?;
        let (kind, mut what) = described(&content, own);
        what += &match checks.len() {
            1 => " Its check passed.".to_owned(),
            n => format!(" All {n} checks passed."),
        };
        if own {
            what += " Yours, so it is merged without an approval.";
        }
        let files = match &content {
            Content::Docs { files, .. } => files.clone(),
            Content::Update(_) => Vec::new(),
        };
        Ok(Self {
            thread,
            sha: facts.sha().to_owned(),
            kind,
            what,
            own,
            files,
            content,
            checks,
        })
    }
}
