//! What GitHub lets an account ask. All parts of Auauah share it:
//! an answer that did not change costs nothing, searches wait for their turn,
//! and once the limit is reached nobody asks until it resets.

use chrono::{DateTime, Local, TimeDelta, Utc};
use reqwest::{StatusCode, header::HeaderMap};
use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// Searches a minute that are left to whoever else uses the account.
const SEARCHES_LEFT: u64 = 3;
/// How long an answer is kept without being asked for: what is read once an
/// hour stays.
const KEPT: Duration = Duration::from_hours(2);
/// GitHub asks for this wait when it does not say how long.
const WAIT: TimeDelta = TimeDelta::minutes(1);

/// The limit is reached until `until`.
#[derive(Clone, Copy, Debug)]
pub struct Limited {
    pub until: DateTime<Utc>,
    /// Too many in a short time, which holds for all kinds of requests.
    pub burst: bool,
}

impl std::error::Error for Limited {}

impl fmt::Display for Limited {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let at = self.until.with_timezone(&Local).format("%H:%M");
        write!(
            f,
            "GitHub's limit of requests is used up. Auauah goes on at {at}"
        )
    }
}

fn number(headers: &HeaderMap, name: &str) -> Option<i64> {
    headers.get(name)?.to_str().ok()?.parse().ok()
}

/// Requests left until the next reset, and when that is.
fn left(headers: &HeaderMap) -> Option<(u64, DateTime<Utc>)> {
    let left = number(headers, "x-ratelimit-remaining")?.try_into().ok()?;
    let reset = DateTime::from_timestamp(number(headers, "x-ratelimit-reset")?, 0)?;
    Some((left, reset))
}

impl Limited {
    /// The limit that a refusal is about, if it is about one.
    pub fn from(status: StatusCode, headers: &HeaderMap, message: &str) -> Option<Self> {
        if !matches!(
            status,
            StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS
        ) {
            return None;
        }
        if let Some(seconds) = number(headers, "retry-after") {
            let wait = TimeDelta::try_seconds(seconds).unwrap_or(WAIT);
            return Some(Self {
                until: Utc::now() + wait,
                burst: true,
            });
        }
        match left(headers) {
            Some((0, until)) => Some(Self {
                until,
                burst: false,
            }),
            _ if message.contains("rate limit") => Some(Self {
                until: Utc::now() + WAIT,
                burst: true,
            }),
            _ => None,
        }
    }
}

/// An answer, and the mark that GitHub knows it by.
#[derive(Debug)]
struct Answer {
    mark: String,
    body: Arc<[u8]>,
    used: Instant,
}

#[derive(Debug, Default)]
struct State {
    limited: Option<Limited>,
    /// Searches have a limit of their own, for each minute.
    searches: Option<(u64, DateTime<Utc>)>,
    answers: HashMap<String, Answer>,
}

#[derive(Debug, Default)]
pub struct Budget {
    state: Mutex<State>,
}

/// One for each account that asks: the person, and each place where the app is
/// installed.
static BUDGETS: LazyLock<Mutex<HashMap<String, Arc<Budget>>>> = LazyLock::new(Mutex::default);

pub fn is_search(path: &str) -> bool {
    path.starts_with("/search/")
}

impl Budget {
    /// The budget that everyone who asks as `account` shares.
    pub fn of(account: &str) -> Arc<Self> {
        let mut budgets = BUDGETS.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(budgets.entry(account.to_owned()).or_default())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // No code panics while it holds the lock halfway through a change.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wait for the turn of a request for `path`. A search waits for the next
    /// minute; when the hour is used up, that is an error at once.
    pub async fn turn(&self, path: &str) -> Result<(), Limited> {
        while let Some(wait) = self.wait(path) {
            tokio::time::sleep(wait).await;
        }
        let limited = self.lock().limited.filter(|l| l.until > Utc::now());
        limited.map_or(Ok(()), Err)
    }

    /// Take one search of this minute, or say how long to wait for one.
    fn wait(&self, path: &str) -> Option<Duration> {
        if !is_search(path) {
            return None;
        }
        let mut state = self.lock();
        let (left, reset) = state.searches.as_mut()?;
        let wait = *reset - Utc::now();
        if wait <= TimeDelta::zero() {
            state.searches = None;
            return None;
        }
        if *left > SEARCHES_LEFT {
            *left -= 1;
            return None;
        }
        // The clocks may differ a little.
        (wait + TimeDelta::seconds(1)).to_std().ok()
    }

    /// Note what an answer for `path` says is left.
    pub fn note(&self, path: &str, headers: &HeaderMap) {
        if is_search(path)
            && let Some((left, reset)) = left(headers)
        {
            let mut state = self.lock();
            // Answers can come out of order: the lowest of a minute counts.
            let known = state.searches.filter(|(_, known)| *known == reset);
            let left = known.map_or(left, |(known, _)| known.min(left));
            state.searches = Some((left, reset));
        }
    }

    /// Note that GitHub refused a request for `path`.
    pub fn refused(&self, path: &str, limited: Limited) {
        let mut state = self.lock();
        if is_search(path) && !limited.burst {
            state.searches = Some((0, limited.until));
        } else {
            state.limited = Some(limited);
        }
    }

    /// The mark and the text of the last answer to `asked`.
    pub fn last(&self, asked: &str) -> Option<(String, Arc<[u8]>)> {
        let mut state = self.lock();
        let answer = state.answers.get_mut(asked)?;
        answer.used = Instant::now();
        Some((answer.mark.clone(), Arc::clone(&answer.body)))
    }

    pub fn keep(&self, asked: String, mark: String, body: Arc<[u8]>) {
        let mut state = self.lock();
        state.answers.retain(|_, a| a.used.elapsed() < KEPT);
        let used = Instant::now();
        state.answers.insert(asked, Answer { mark, body, used });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, String)]) -> HeaderMap {
        let pairs = pairs.iter().map(|(k, v)| {
            let name = reqwest::header::HeaderName::from_static(k);
            (name, v.parse().unwrap())
        });
        pairs.collect()
    }

    fn said(left: u64, reset: DateTime<Utc>) -> HeaderMap {
        headers(&[
            ("x-ratelimit-remaining", left.to_string()),
            ("x-ratelimit-reset", reset.timestamp().to_string()),
        ])
    }

    #[test]
    fn tells_a_limit_from_another_refusal() {
        let reset = Utc::now() + TimeDelta::minutes(20);
        let limit = |headers: &HeaderMap, why| Limited::from(StatusCode::FORBIDDEN, headers, why);
        let hour = limit(&said(0, reset), "API rate limit exceeded for user ID 1.");
        assert_eq!(hour.unwrap().until.timestamp(), reset.timestamp());
        assert!(limit(&said(4_000, reset), "Resource not accessible").is_none());
        // The other limit, on requests in a short time.
        let soon = limit(
            &said(4_000, reset),
            "You have exceeded a secondary rate limit",
        );
        assert!(soon.unwrap().until < reset);
        let asked = headers(&[("retry-after", "5".into())]);
        assert!(limit(&asked, "").unwrap().until < Utc::now() + TimeDelta::seconds(6));
        assert!(Limited::from(StatusCode::NOT_FOUND, &said(0, reset), "").is_none());
    }

    #[tokio::test]
    async fn nobody_asks_until_the_limit_resets() {
        let budget = Budget::default();
        let until = Utc::now() + TimeDelta::minutes(20);
        budget.refused(
            "/user",
            Limited {
                until,
                burst: false,
            },
        );
        assert_eq!(budget.turn("/user").await.unwrap_err().until, until);
        let past = Utc::now() - TimeDelta::seconds(1);
        budget.refused(
            "/user",
            Limited {
                until: past,
                burst: false,
            },
        );
        assert!(budget.turn("/user").await.is_ok());
    }

    #[test]
    fn a_search_waits_for_the_next_minute() {
        let budget = Budget::default();
        let search = "/search/issues";
        budget.note(
            search,
            &said(SEARCHES_LEFT + 1, Utc::now() + TimeDelta::seconds(30)),
        );
        assert!(budget.wait(search).is_none(), "one more");
        assert!(budget.wait(search).unwrap() > Duration::from_secs(28));
        assert!(budget.wait("/user").is_none());
        budget.refused(
            search,
            Limited {
                until: Utc::now(),
                burst: false,
            },
        );
        assert!(budget.wait(search).is_none(), "a new minute");
    }
}
