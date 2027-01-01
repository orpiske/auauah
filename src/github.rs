//! What waits for the person on GitHub, read as that person: unread
//! notifications, their open pull requests and the reviews asked of them.

mod app;
#[cfg(test)]
mod asking;
mod budget;

use self::{
    app::{App, Pass},
    budget::{Budget, Limited, is_search},
};
use crate::settings::GitHubSettings;
use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use reqwest::{
    Method, RequestBuilder, Response, StatusCode,
    header::{ETAG, HeaderMap, IF_NONE_MATCH},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeMap,
    hash::{BuildHasher, BuildHasherDefault, DefaultHasher},
    process::Stdio,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

const TIMEOUT: Duration = Duration::from_secs(20);
/// GitHub asks not to read notifications more often, and may ask for longer.
const INTERVAL: Duration = Duration::from_mins(1);
/// Notifications on one page, the most GitHub gives.
const PER_PAGE: usize = 50;
/// Pages of notifications read at most.
const PAGES: usize = 4;
/// Pull requests of one search, the most GitHub gives at once.
const FOUND: usize = 100;
/// Pages of one search, the most GitHub gives.
const FOUND_PAGES: usize = 10;

/// The bot that has a ticket for each issue or pull request, by `key`.
pub type Taken = BTreeMap<String, String>;

/// An issue, a pull request or another page of GitHub.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct Thread {
    /// `owner/name#42`, or the repository alone.
    pub reference: String,
    pub title: String,
    pub url: String,
    pub author: Option<String>,
    pub draft: bool,
    /// Why GitHub sent the notification, such as `mention`.
    pub reason: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
    /// The bot that has a ticket for it.
    pub bot: Option<String>,
}

/// GitHub as the page shows it. A list is `None` until it was read once.
#[derive(Debug, Default, Serialize)]
pub struct GitHubView {
    pub ready: bool,
    /// Whose GitHub this is.
    pub login: Option<String>,
    pub errors: Vec<String>,
    /// Reviews asked of the person that no bot has a ticket for.
    pub reviews: Option<Vec<Thread>>,
    /// Reviews left out because a bot has a ticket for them.
    pub reviews_with_bots: usize,
    /// The person's own open pull requests.
    pub pulls: Option<Vec<Thread>>,
    /// Mentions and replies.
    pub messages: Option<Vec<Thread>>,
    /// The other unread notifications.
    pub notifications: Option<Vec<Thread>>,
    /// There are older unread ones that were not read.
    pub more_notifications: bool,
}

#[derive(Debug, Default)]
struct State {
    ready: bool,
    login: Option<String>,
    errors: Vec<String>,
    reviews: Option<Vec<Thread>>,
    pulls: Option<Vec<Thread>>,
    notifications: Option<Vec<Thread>>,
}

#[derive(Debug)]
pub struct GitHub {
    settings: GitHubSettings,
    http: reqwest::Client,
    budget: Arc<Budget>,
    /// What reads in place of the person, where it can.
    app: Option<App>,
    state: Mutex<State>,
}

#[derive(Deserialize)]
struct User {
    login: String,
}

#[derive(Deserialize)]
struct Search {
    items: Vec<Found>,
}

#[derive(Deserialize)]
struct Found {
    title: String,
    html_url: String,
    user: Option<User>,
    #[serde(default)]
    draft: bool,
    updated_at: Option<DateTime<Utc>>,
}

#[derive(Deserialize)]
struct Notification {
    reason: String,
    updated_at: Option<DateTime<Utc>>,
    subject: Subject,
    repository: Repository,
}

#[derive(Deserialize)]
struct Subject {
    title: String,
    /// Its address in the API; discussions and workflow runs have none.
    url: Option<String>,
    latest_comment_url: Option<String>,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct Repository {
    full_name: String,
    html_url: String,
}

/// GitHub answered, and said no.
#[derive(Debug)]
pub struct Refusal {
    pub status: StatusCode,
    pub message: String,
}

impl std::error::Error for Refusal {}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GitHub answered {}: {}", self.status, self.message)
    }
}

/// What GitHub says went wrong.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Problem {
    message: String,
}

impl GitHub {
    pub fn new(settings: GitHubSettings) -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .user_agent("auauah");
        let http = http.build().context("cannot set up the HTTP client")?;
        let app = settings.app.as_ref();
        let app = app.map(|app| App::new(app, http.clone(), &settings.api));
        Ok(Self {
            app: app.transpose()?,
            budget: Budget::of(&settings.api),
            settings,
            http,
            state: Mutex::default(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // No code panics while it holds the lock halfway through a change.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Read GitHub again and again, until the task is dropped.
    pub async fn watch(&self) {
        loop {
            let wait = self.refresh().await;
            tokio::time::sleep(wait).await;
        }
    }

    /// Read everything once. A part that fails keeps what it said last.
    /// Returns how long to wait before the next time.
    pub async fn refresh(&self) -> Duration {
        let token = match self.token().await {
            Ok(token) => token,
            Err(e) => {
                let mut state = self.lock();
                state.ready = true;
                state.errors = vec![format!("{e:#}")];
                return INTERVAL;
            }
        };
        let (user, reviews, pulls, notifications) = tokio::join!(
            self.get::<User>(&token, "/user", &[]),
            self.search(&token, "review-requested:@me", "desc"),
            self.search(&token, "author:@me", "desc"),
            self.notifications(&token),
        );
        let mut state = self.lock();
        state.ready = true;
        state.errors.clear();
        if let Some((user, _)) = state.keep("your account", user) {
            state.login = Some(user.login);
        }
        state.pulls(reviews, pulls);
        state.notifications(notifications).max(INTERVAL)
    }

    /// The token of the settings, else the one `gh` is signed in with. It is
    /// asked for each time, so a new sign-in counts at once.
    pub(crate) async fn token(&self) -> Result<String> {
        if let Some(token) = &self.settings.token {
            return Ok(token.clone());
        }
        let child = tokio::process::Command::new("gh")
            .args(["auth", "token"])
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output();
        let output = tokio::time::timeout(TIMEOUT, child).await;
        let token = match output {
            Ok(Ok(output)) if output.status.success() => {
                String::from_utf8_lossy(&output.stdout).trim().to_owned()
            }
            _ => String::new(),
        };
        if token.is_empty() {
            bail!(
                "No GitHub token. Sign in with `gh auth login` on Auauah's machine, \
                 or set github.token in auauah.yaml."
            );
        }
        Ok(token)
    }

    /// The open pull requests that `filter` finds, by their last update: `desc`
    /// for the newest first, `asc` for the oldest.
    pub(crate) async fn search(
        &self,
        token: &str,
        filter: &str,
        order: &str,
    ) -> Result<Vec<Thread>> {
        self.search_page(token, filter, order, 1).await
    }

    /// Like `search`, for the page `page` of what it finds.
    async fn search_page(
        &self,
        token: &str,
        filter: &str,
        order: &str,
        page: usize,
    ) -> Result<Vec<Thread>> {
        let query = [
            ("q", format!("is:open is:pr archived:false {filter}")),
            ("sort", "updated".to_owned()),
            ("order", order.to_owned()),
            ("per_page", FOUND.to_string()),
            ("page", page.to_string()),
        ];
        let (search, _) = self.get::<Search>(token, "/search/issues", &query).await?;
        Ok(search.items.into_iter().map(Thread::from).collect())
    }

    /// Like `search`, newest first, for all that GitHub's search gives.
    pub(crate) async fn search_all(&self, token: &str, filter: &str) -> Result<Vec<Thread>> {
        let mut all = Vec::new();
        for page in 1..=FOUND_PAGES {
            let found = self.search_page(token, filter, "desc", page).await?;
            let last = found.len() < FOUND;
            all.extend(found);
            if last {
                break;
            }
        }
        Ok(all)
    }

    /// The unread notifications, the newest first, and how long GitHub asks
    /// to wait before the next read.
    async fn notifications(&self, token: &str) -> Result<(Vec<Thread>, Duration)> {
        let mut all = Vec::new();
        let mut wait = Duration::ZERO;
        for page in 1..=PAGES {
            let query = [
                ("per_page", PER_PAGE.to_string()),
                ("page", page.to_string()),
            ];
            let (found, headers) = self
                .get::<Vec<Notification>>(token, "/notifications", &query)
                .await?;
            wait = wait.max(poll_interval(&headers));
            let last = found.len() < PER_PAGE;
            all.extend(found.into_iter().map(Thread::from));
            if last {
                break;
            }
        }
        Ok((all, wait))
    }

    pub(crate) async fn get<T: DeserializeOwned>(
        &self,
        token: &str,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<(T, HeaderMap)> {
        let (body, headers) = match Box::pin(self.ask(token, path, query)).await {
            // The next minute has searches again: `Budget::turn` waits for it.
            Err(e) if is_search(path) && e.is::<Limited>() => {
                Box::pin(self.ask(token, path, query)).await?
            }
            answer => answer?,
        };
        let answer = serde_json::from_slice(&body);
        Ok((answer.context("cannot read GitHub's answer")?, headers))
    }

    /// Ask for `path` as the app where it can read that, else as the person.
    async fn ask(
        &self,
        token: &str,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<(Arc<[u8]>, HeaderMap)> {
        let person = Pass {
            who: BuildHasherDefault::<DefaultHasher>::default()
                .hash_one(token)
                .to_string(),
            token: token.to_owned(),
            budget: Arc::clone(&self.budget),
        };
        let Some(app) = &self.app else {
            return self.read(&person, path, query).await;
        };
        let Some(pass) = Box::pin(app.pass(path)).await? else {
            return self.read(&person, path, query).await;
        };
        let refused = match self.read(&pass, path, query).await {
            Err(e) if app::is_closed(&e) => e,
            answer => return answer,
        };
        let answer = self.read(&person, path, query).await?;
        let status = refused.downcast_ref::<Refusal>().map(|r| r.status);
        if status == Some(StatusCode::UNAUTHORIZED) {
            app.forget().await;
        } else {
            app.close(path).await;
        }
        Ok(answer)
    }

    /// Read `path` with `pass`. What GitHub answered before comes back when it did not
    /// change, which does not count towards the limit.
    async fn read(
        &self,
        pass: &Pass,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<(Arc<[u8]>, HeaderMap)> {
        // Each account sees something else.
        let asked = format!("{} {path} {query:?}", pass.who);
        let last = pass.budget.last(&asked);
        let api = self.settings.api.trim_end_matches('/');
        let mut request = self.http.get(format!("{api}{path}")).query(query);
        if let Some((mark, _)) = &last {
            request = request.header(IF_NONE_MATCH, mark);
        }
        let response = Box::pin(send_with(request, pass, path)).await?;
        let headers = response.headers().clone();
        if let Some((_, same)) = last.filter(|_| response.status() == StatusCode::NOT_MODIFIED) {
            return Ok((same, headers));
        }
        let body = response.bytes().await.map_err(reqwest::Error::without_url);
        let body: Arc<[u8]> = body.context("cannot read GitHub's answer")?.as_ref().into();
        let mark = headers.get(ETAG).and_then(|mark| mark.to_str().ok());
        // Histories are long, and only read again after a change.
        if let Some(mark) = mark.filter(|_| !path.ends_with("/timeline") && !is_search(path)) {
            pass.budget.keep(asked, mark.to_owned(), Arc::clone(&body));
        }
        Ok((body, headers))
    }

    /// Send `request` for `path` as the person.
    async fn send(&self, request: RequestBuilder, token: &str, path: &str) -> Result<Response> {
        let pass = Pass {
            token: token.to_owned(),
            who: String::new(),
            budget: Arc::clone(&self.budget),
        };
        send_with(request, &pass, path).await
    }

    /// Change something at `path`.
    pub(crate) async fn change(
        &self,
        method: Method,
        token: &str,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<()> {
        let api = self.settings.api.trim_end_matches('/');
        let request = self.http.request(method, format!("{api}{path}")).json(body);
        Box::pin(self.send(request, token, path)).await?;
        Ok(())
    }

    /// Add `label` to an issue. A label that the repository does not have is
    /// an error: GitHub would create it.
    pub(crate) async fn add_label(&self, repo: &str, number: u64, label: &str) -> Result<()> {
        let token = self.token().await?;
        let found = format!("/repos/{repo}/labels/{}", segment(label));
        self.get::<serde_json::Value>(&token, &found, &[])
            .await
            .with_context(|| format!("cannot find the label {label} in {repo}"))?;
        let path = format!("/repos/{repo}/issues/{number}/labels");
        let body = serde_json::json!({ "labels": [label] });
        let sent = self.change(Method::POST, &token, &path, &body).await;
        sent.with_context(|| format!("cannot add the label {label}"))
    }

    /// What to show, given the bots' tickets.
    pub fn view(&self, taken: &Taken) -> GitHubView {
        let state = self.lock();
        let mark = |thread: &Thread| Thread {
            bot: key(&thread.url).and_then(|k| taken.get(&k).cloned()),
            ..thread.clone()
        };
        let marked = |list: &Option<Vec<Thread>>| -> Option<Vec<Thread>> {
            Some(list.as_ref()?.iter().map(mark).collect())
        };
        let (with_bots, reviews) = split(marked(&state.reviews), |t| t.bot.is_some());
        let mut unread = marked(&state.notifications);
        if let Some(unread) = &mut unread {
            unread.retain(|t| !state.lists(t));
        }
        let (messages, notifications) = split(unread, is_message);
        let read = state.notifications.as_ref().map_or(0, Vec::len);
        GitHubView {
            ready: state.ready,
            login: state.login.clone(),
            errors: state.errors.clone(),
            reviews_with_bots: with_bots.map_or(0, |t| t.len()),
            reviews,
            pulls: marked(&state.pulls),
            messages,
            notifications,
            more_notifications: read >= PAGES * PER_PAGE,
        }
    }
}

/// Those that `apart` picks, and the others.
fn split(
    list: Option<Vec<Thread>>,
    apart: impl Fn(&Thread) -> bool,
) -> (Option<Vec<Thread>>, Option<Vec<Thread>>) {
    list.map(|l| l.into_iter().partition(apart)).unzip()
}

impl State {
    /// Whether `notification` asks for a review that has its own list.
    fn lists(&self, notification: &Thread) -> bool {
        let page = key(&notification.url);
        let mut reviews = self.reviews.iter().flatten();
        notification.reason.as_deref() == Some("review_requested")
            && page.is_some()
            && reviews.any(|r| key(&r.url) == page)
    }

    fn pulls(&mut self, reviews: Result<Vec<Thread>>, own: Result<Vec<Thread>>) {
        if let Some(found) = self.keep("the reviews asked of you", reviews) {
            self.reviews = Some(found);
        }
        if let Some(found) = self.keep("your pull requests", own) {
            self.pulls = Some(found);
        }
    }

    /// Returns how long GitHub asks to wait.
    fn notifications(&mut self, read: Result<(Vec<Thread>, Duration)>) -> Duration {
        let Some((found, wait)) = self.keep("your notifications", read) else {
            return Duration::ZERO;
        };
        self.notifications = Some(found);
        wait
    }

    /// The result, or `None` after noting why `what` could not be read.
    fn keep<T>(&mut self, what: &str, result: Result<T>) -> Option<T> {
        result
            .map_err(|e| self.errors.push(format!("Cannot read {what}. {e:#}")))
            .ok()
    }
}

/// GitHub refuses notifications to every token but a classic one.
fn hint(status: StatusCode, path: &str) -> &'static str {
    let refused = matches!(status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND);
    if refused && path == "/notifications" {
        ". Notifications need a classic token with the `notifications` or `repo` scope."
    } else {
        ""
    }
}

fn poll_interval(headers: &HeaderMap) -> Duration {
    let seconds = headers.get("x-poll-interval").and_then(|v| v.to_str().ok());
    Duration::from_secs(seconds.and_then(|s| s.parse().ok()).unwrap_or(0))
}

/// Whether someone wrote to the person or answered them.
fn is_message(thread: &Thread) -> bool {
    let reason = thread.reason.as_deref();
    matches!(reason, Some("mention" | "team_mention" | "comment"))
}

/// `owner/name#42` in lower case for the page of an issue or a pull request.
/// Both kinds share their numbers, so one key does for both.
pub fn key(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    let mut parts = rest.split(['/', '#', '?']).skip(1);
    let (owner, name, kind) = (parts.next()?, parts.next()?, parts.next()?);
    let number: u64 = parts.next()?.parse().ok()?;
    matches!(kind, "pull" | "issues")
        .then(|| format!("{owner}/{name}#{number}").to_ascii_lowercase())
}

/// `owner/name#42` for the page of an issue or a pull request.
pub fn reference(url: &str) -> Option<String> {
    key(url)?;
    let (_, rest) = url.split_once("://")?;
    let parts: Vec<&str> = rest.split('/').collect();
    let [_, owner, name, _, number, ..] = parts.as_slice() else {
        return None;
    };
    Some(format!("{owner}/{name}#{number}"))
}

impl From<Found> for Thread {
    fn from(found: Found) -> Self {
        Self {
            reference: reference(&found.html_url).unwrap_or_default(),
            title: found.title,
            url: found.html_url,
            author: found.user.map(|u| u.login),
            draft: found.draft,
            updated_at: found.updated_at,
            ..Self::default()
        }
    }
}

impl From<Notification> for Thread {
    fn from(n: Notification) -> Self {
        let page = page(&n.subject, &n.repository.html_url);
        let comment = comment(&n.subject);
        Self {
            reference: reference(&page).unwrap_or(n.repository.full_name),
            title: n.subject.title,
            url: page + &comment,
            reason: Some(n.reason),
            updated_at: n.updated_at,
            ..Self::default()
        }
    }
}

/// The page of what a notification is about. The API gives its own address
/// only, and none for some kinds: those open the list they are in.
fn page(subject: &Subject, repository: &str) -> String {
    let id = subject.url.as_deref().and_then(|u| u.rsplit('/').next());
    let path = match (subject.kind.as_str(), id) {
        ("PullRequest", Some(id)) => format!("pull/{id}"),
        ("Issue", Some(id)) => format!("issues/{id}"),
        ("Commit", Some(id)) => format!("commit/{id}"),
        ("Release", _) => "releases".into(),
        ("Discussion", _) => "discussions".into(),
        ("CheckSuite" | "WorkflowRun", _) => "actions".into(),
        _ => return repository.to_owned(),
    };
    format!("{repository}/{path}")
}

/// The place of the newest comment on the page, if there is one.
fn comment(subject: &Subject) -> String {
    let url = subject.latest_comment_url.as_deref().unwrap_or_default();
    url.split_once("/issues/comments/")
        .map_or_else(String::new, |(_, id)| format!("#issuecomment-{id}"))
}

/// Send `request` for `path` when it is its turn. All requests of an account
/// go through here, so that they share one budget.
async fn send_with(request: RequestBuilder, pass: &Pass, path: &str) -> Result<Response> {
    pass.budget.turn(path).await?;
    let sent = Box::pin(send(request, &pass.token, path)).await;
    match &sent {
        Ok(response) => pass.budget.note(path, response.headers()),
        Err(e) => {
            if let Some(limited) = e.downcast_ref::<Limited>() {
                pass.budget.refused(path, *limited);
            }
        }
    }
    sent
}

/// Send `request` for `path`; an answer that is not a success is an error.
async fn send(request: RequestBuilder, token: &str, path: &str) -> Result<Response> {
    let request = request
        .bearer_auth(token)
        .header("accept", "application/vnd.github+json");
    let response = request.send().await.map_err(|e| {
        if e.is_timeout() {
            anyhow!("GitHub did not answer in time")
        } else {
            anyhow!("GitHub cannot be reached")
        }
    })?;
    let status = response.status();
    if status.is_success() || status == StatusCode::NOT_MODIFIED {
        return Ok(response);
    }
    let headers = response.headers().clone();
    let problem: Problem = response.json().await.unwrap_or_default();
    if let Some(limited) = Limited::from(status, &headers, &problem.message) {
        bail!(limited);
    }
    let said = problem.message.trim_end_matches('.');
    bail!(Refusal {
        status,
        message: format!("{said}{}", hint(status, path)),
    });
}

/// `name` as one segment of a path. The client encodes the rest.
fn segment(name: &str) -> String {
    let encoded = name.replace('%', "%25").replace('/', "%2F");
    encoded.replace('?', "%3F").replace('#', "%23")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subject(kind: &str, url: Option<&str>, comment: Option<&str>) -> Subject {
        Subject {
            title: "T".into(),
            url: url.map(Into::into),
            latest_comment_url: comment.map(Into::into),
            kind: kind.into(),
        }
    }

    #[test]
    fn issues_and_pull_requests_have_one_key() {
        let expected = Some("o/a#7".to_owned());
        assert_eq!(key("https://github.com/O/a/pull/7"), expected);
        assert_eq!(
            key("https://github.com/o/a/issues/7#issuecomment-1"),
            expected
        );
        assert_eq!(key("https://jira.example.com/browse/A-7"), None);
        assert_eq!(key("https://github.com/o/a/releases"), None);
    }

    #[test]
    fn a_notification_opens_the_page_it_is_about() {
        let repo = "https://github.com/o/a";
        let pull = subject(
            "PullRequest",
            Some("https://api.github.com/repos/o/a/pulls/7"),
            Some("https://api.github.com/repos/o/a/issues/comments/9"),
        );
        assert_eq!(page(&pull, repo), "https://github.com/o/a/pull/7");
        assert_eq!(comment(&pull), "#issuecomment-9");
        let run = subject("CheckSuite", None, None);
        assert_eq!(page(&run, repo), "https://github.com/o/a/actions");
        assert_eq!(comment(&run), "");
        assert_eq!(page(&subject("New", None, None), repo), repo);
    }
}
