//! What Auauah reads from one bot's API. Bots run different versions, so
//! unknown fields are ignored and missing ones get a default.

use crate::metrics::{Insights, Period};
use anyhow::{Context, Result, bail};
use chrono::{DateTime, SecondsFormat, Utc};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    io::{self, ErrorKind},
    time::Duration,
};

const TIMEOUT: Duration = Duration::from_secs(5);
/// Tickets on one page at most, as the bots allow.
const PER_PAGE: usize = 100;
/// Pages read at most; no person looks at more unfinished tickets.
const PAGES: usize = 10;

/// The bot refused the token.
#[derive(Debug)]
pub struct Refused;

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The bot refused the token")
    }
}

impl std::error::Error for Refused {}

/// Nothing answered at the bot's address.
#[derive(Debug)]
pub struct Unreachable {
    /// Host and port.
    at: String,
    why: Why,
}

#[derive(Debug, PartialEq, Eq)]
enum Why {
    Timeout,
    UnknownName,
    NothingListens,
    NoRoute,
    /// The system's own words.
    Other(String),
}

impl std::fmt::Display for Unreachable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let at = &self.at;
        match &self.why {
            Why::Timeout => write!(f, "No answer in time from {at}"),
            Why::UnknownName => write!(f, "Cannot find {at}: the name is not known"),
            Why::NothingListens => write!(f, "{at} refuses connections"),
            Why::NoRoute => write!(f, "No way to {at}"),
            Why::Other(why) => write!(f, "Cannot reach {at}: {why}"),
        }
    }
}

impl std::error::Error for Unreachable {}

impl Unreachable {
    fn new(url: &str, error: &reqwest::Error) -> Self {
        let at = url.split_once("://").map_or(url, |(_, rest)| rest);
        Self {
            at: at.trim_end_matches('/').to_owned(),
            why: Why::of(error),
        }
    }

    /// What to look at when the bot is on another host and runs.
    pub const fn hint(&self) -> Option<&'static str> {
        match self.why {
            Why::UnknownName => Some("Set the address of the host in auauah.yaml"),
            // `amaru-bot` lists the bind of its config, not the container's.
            Why::NothingListens => {
                Some("If bind was changed after the bot started, restart the bot")
            }
            Why::NoRoute if cfg!(target_os = "macos") => Some(
                "macOS may keep Auauah from the local network: allow it in System Settings, \
                 Privacy & Security, Local Network. Or a firewall on the host blocks the port",
            ),
            Why::Timeout | Why::NoRoute => Some("A firewall on the host may block the port"),
            Why::Other(_) => None,
        }
    }
}

impl Why {
    fn of(error: &reqwest::Error) -> Self {
        if error.is_timeout() {
            return Self::Timeout;
        }
        let first: &dyn std::error::Error = error;
        let causes = std::iter::successors(first.source(), |e| e.source());
        let mut last = String::from("the connection broke");
        for cause in causes {
            last = cause.to_string();
            // The HTTP client has no type for it.
            if last.starts_with("dns error") {
                return Self::UnknownName;
            }
            match cause.downcast_ref::<io::Error>().map(io::Error::kind) {
                Some(ErrorKind::ConnectionRefused) => return Self::NothingListens,
                Some(ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable) => {
                    return Self::NoRoute;
                }
                _ => {}
            }
        }
        Self::Other(last)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Info {
    pub version: String,
    pub revision: Option<String>,
    pub projects: Vec<Project>,
    pub states: Vec<TicketState>,
    pub setup_needed: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Project {
    pub repo: String,
    /// The agents the project cannot work without that are signed out.
    pub waiting_for_sign_in: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct TicketState {
    pub name: String,
    pub active: bool,
    pub terminal: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Ticket {
    pub id: i64,
    pub reference: String,
    pub title: String,
    pub state: String,
    /// Why it is blocked.
    pub reason: Option<String>,
    pub agent: Option<String>,
    pub issue_url: String,
    pub pr_url: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Page {
    tickets: Vec<Ticket>,
    total: usize,
}

/// A question, an approval or another request that waits for a person.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Request {
    pub ticket_id: i64,
    pub repo: String,
    pub number: u64,
    pub kind: String,
    pub request: Value,
    pub created_at: Option<DateTime<Utc>>,
}

/// One read of a bot.
#[derive(Clone, Debug, Default)]
pub struct Reading {
    pub info: Info,
    /// The unfinished tickets, the newest first.
    pub tickets: Vec<Ticket>,
    pub requests: Vec<Request>,
    /// The pull requests of other people that it reviews or has reviewed.
    pub reviews: Vec<Ticket>,
}

pub fn http() -> Result<reqwest::Client> {
    // The bots are on this machine or the local network: never use a proxy.
    let client = reqwest::Client::builder().timeout(TIMEOUT).no_proxy();
    client.build().context("cannot set up the HTTP client")
}

pub async fn read(http: &reqwest::Client, url: &str, token: Option<&str>) -> Result<Reading> {
    let info: Info = get(http, url, "/api/info", token).await?;
    let states: Vec<&str> = info
        .states
        .iter()
        .filter(|s| !s.terminal)
        .map(|s| s.name.as_str())
        .collect();
    let unfinished = format!("state={}", states.join(","));
    let (tickets, reviews, requests) = tokio::try_join!(
        tickets(http, url, &unfinished, token),
        async { Ok(reviews(http, url, token).await) },
        get::<Vec<Request>>(http, url, "/api/interventions?open=true", token),
    )?;
    Ok(Reading {
        info,
        tickets,
        requests,
        reviews,
    })
}

/// What a bot says about a period.
pub async fn insights(
    http: &reqwest::Client,
    url: &str,
    token: Option<&str>,
    period: Period,
) -> Result<Insights> {
    let time = |t: DateTime<Utc>| t.to_rfc3339_opts(SecondsFormat::Secs, true);
    let (from, to) = (time(period.start()), time(period.end()));
    get(
        http,
        url,
        &format!("/api/insights?from={from}&to={to}"),
        token,
    )
    .await
}

/// Every review, finished ones too. A bot from before reviews refuses the
/// question, and has none.
async fn reviews(http: &reqwest::Client, url: &str, token: Option<&str>) -> Vec<Ticket> {
    let found = tickets(http, url, "goal=review", token).await;
    found.unwrap_or_default()
}

/// Every ticket that `filter` finds, page by page.
async fn tickets(
    http: &reqwest::Client,
    url: &str,
    filter: &str,
    token: Option<&str>,
) -> Result<Vec<Ticket>> {
    let mut all = Vec::new();
    for page in 1..=PAGES {
        let path = format!("/api/tickets?page={page}&per_page={PER_PAGE}&{filter}");
        let found: Page = get(http, url, &path, token).await?;
        let last = found.tickets.len() < PER_PAGE;
        all.extend(found.tickets);
        if last || all.len() >= found.total {
            break;
        }
    }
    Ok(all)
}

async fn get<T: DeserializeOwned>(
    http: &reqwest::Client,
    url: &str,
    path: &str,
    token: Option<&str>,
) -> Result<T> {
    let mut request = http.get(format!("{}{path}", url.trim_end_matches('/')));
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    let sent = request.send().await;
    let response = sent.map_err(|e| Unreachable::new(url, &e))?;
    match response.status() {
        StatusCode::UNAUTHORIZED => Err(Refused.into()),
        status if !status.is_success() => bail!("The bot answered {status}"),
        _ => {
            let answer = response.json().await.map_err(reqwest::Error::without_url);
            answer.context("Cannot read the answer")
        }
    }
}

impl Reading {
    /// Whether the bot works on `ticket` now, rather than keeping it queued
    /// or waiting for a review or a person.
    pub fn works_on(&self, ticket: &Ticket) -> bool {
        let mut states = self.info.states.iter();
        ticket.state != "QUEUED" && states.any(|s| s.active && s.name == ticket.state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn says_why_nothing_answers() {
        let http = http().unwrap();
        let why = async |url: &str| {
            let error = read(&http, url, None).await.unwrap_err();
            error.downcast::<Unreachable>().unwrap()
        };
        // A port that was free a moment ago.
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = free.local_addr().unwrap().to_string();
        drop(free);
        let refused = why(&format!("http://{at}/")).await;
        assert_eq!(refused.why, Why::NothingListens);
        assert_eq!(refused.to_string(), format!("{at} refuses connections"));
        let unknown = why("http://mercury.invalid:8766").await;
        assert_eq!(unknown.why, Why::UnknownName);
        assert!(unknown.to_string().contains("mercury.invalid:8766"));
    }
}
