//! The open issues and pull requests of a repository, read from GitHub.

use crate::github::GitHub;
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde::de::IgnoredAny;

/// Issues on one page, the most GitHub gives.
const PER_PAGE: usize = 100;
/// Pages read at most.
const PAGES: usize = 20;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct User {
    pub login: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Label {
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct SubIssues {
    pub total: u64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Dependencies {
    /// The open issues that block this one.
    pub blocked_by: u64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Comment {
    pub body: Option<String>,
    pub user: Option<User>,
    pub created_at: Option<DateTime<Utc>>,
}

/// An issue, or a pull request: GitHub lists them together.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Issue {
    pub number: u64,
    pub title: String,
    pub html_url: String,
    pub body: Option<String>,
    pub user: Option<User>,
    pub labels: Vec<Label>,
    pub assignees: Vec<User>,
    #[serde(rename = "comments")]
    pub comment_count: usize,
    #[serde(skip)]
    pub comments: Vec<Comment>,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
    pub pull_request: Option<IgnoredAny>,
    pub sub_issues_summary: Option<SubIssues>,
    pub issue_dependencies_summary: Option<Dependencies>,
}

/// What is open in a repository, the newest first.
#[derive(Debug, Default)]
pub struct Open {
    pub issues: Vec<Issue>,
    pub pulls: Vec<Issue>,
}

pub async fn open(github: &GitHub, token: &str, repo: &str) -> Result<Open> {
    let mut all: Vec<Issue> = Vec::new();
    for page in 1..=PAGES {
        let query = [
            ("state", "open".to_owned()),
            ("per_page", PER_PAGE.to_string()),
            ("page", page.to_string()),
        ];
        let path = format!("/repos/{repo}/issues");
        let (found, _) = github.get::<Vec<Issue>>(token, &path, &query).await?;
        let last = found.len() < PER_PAGE;
        all.extend(found);
        if last {
            break;
        }
    }
    let (pulls, issues) = all.into_iter().partition(|i| i.pull_request.is_some());
    Ok(Open { issues, pulls })
}

impl Issue {
    /// The issue with its newest comments, up to a page of them.
    pub async fn with_comments(mut self, github: &GitHub, token: &str, repo: &str) -> Result<Self> {
        if self.comment_count == 0 {
            return Ok(self);
        }
        let path = format!("/repos/{repo}/issues/{}/comments", self.number);
        let query = [
            ("per_page", PER_PAGE.to_string()),
            ("page", self.comment_count.div_ceil(PER_PAGE).to_string()),
        ];
        (self.comments, _) = github.get(token, &path, &query).await?;
        Ok(self)
    }

    /// What a list shows of it.
    pub fn without_text(&self) -> Self {
        Self {
            number: self.number,
            title: self.title.clone(),
            html_url: self.html_url.clone(),
            ..Self::default()
        }
    }

    pub fn has_label(&self, name: &str) -> bool {
        let mut labels = self.labels.iter();
        labels.any(|l| l.name.eq_ignore_ascii_case(name))
    }

    pub fn text(&self) -> &str {
        self.body.as_deref().unwrap_or_default()
    }
}
