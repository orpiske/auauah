//! How often Auauah asks GitHub, against a fake one.

use super::GitHub;
use crate::{
    fleet::Fleet,
    metrics::Metrics,
    settings::{AppSettings, GitHubSettings, Settings},
};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header::IF_NONE_MATCH},
    response::{IntoResponse, Response},
};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering::Relaxed},
};

#[derive(Default)]
struct Asked {
    full: AtomicUsize,
    unchanged: AtomicUsize,
    /// Refuse all but this many requests.
    limit: Option<usize>,
}

async fn answer(State(asked): State<Arc<Asked>>, headers: HeaderMap, request: Request) -> Response {
    if headers.contains_key(IF_NONE_MATCH) {
        asked.unchanged.fetch_add(1, Relaxed);
        return StatusCode::NOT_MODIFIED.into_response();
    }
    let count = asked.full.fetch_add(1, Relaxed);
    if asked.limit.is_some_and(|limit| count >= limit) {
        let reset = (chrono::Utc::now() + chrono::TimeDelta::minutes(30)).timestamp();
        let left = [
            ("x-ratelimit-remaining", "0".to_owned()),
            ("x-ratelimit-reset", reset.to_string()),
        ];
        let why = json!({ "message": "API rate limit exceeded for user ID 1." });
        return (StatusCode::FORBIDDEN, left, Json(why)).into_response();
    }
    let body = match request.uri().path() {
        "/user" => json!({ "login": "me" }),
        "/notifications" => json!([]),
        _ => json!({ "items": [] }),
    };
    ([("etag", "\"a\"")], Json(body)).into_response()
}

async fn github(asked: &Arc<Asked>) -> GitHubSettings {
    let app = Router::new().fallback(answer).with_state(Arc::clone(asked));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    GitHubSettings {
        token: Some("t".into()),
        api,
        ..GitHubSettings::default()
    }
}

#[tokio::test]
async fn what_did_not_change_costs_nothing() {
    let asked = Arc::default();
    let settings = github(&asked).await;
    let first = GitHub::new(settings.clone()).unwrap();
    first.refresh().await;
    assert_eq!(asked.full.load(Relaxed), 4);
    // Another part of Auauah knows the answers too.
    let other = GitHub::new(settings).unwrap();
    other.refresh().await;
    let view = other.view(&Default::default());
    assert_eq!(view.login.as_deref(), Some("me"));
    assert!(view.errors.is_empty(), "{:?}", view.errors);
    // Searches always count.
    assert_eq!(asked.full.load(Relaxed), 6);
    assert_eq!(asked.unchanged.load(Relaxed), 2);
}

#[tokio::test]
async fn stops_asking_once_the_limit_is_reached() {
    let asked = Arc::new(Asked {
        limit: Some(0),
        ..Asked::default()
    });
    let mut settings = github(&asked).await;
    settings.enabled = true;
    let metrics = Settings {
        amaru_bot: String::new(),
        github: settings,
        ..Settings::default()
    };
    let fleet = Fleet::new(metrics.clone()).unwrap();
    let metrics = Metrics::new(metrics, fleet).unwrap().unwrap();
    let day = "2026-12-07".parse().unwrap();
    for _ in 0..3 {
        let problem = metrics.read(day).await.unwrap_err();
        assert!(
            format!("{problem:#}").contains("Auauah goes on at"),
            "{problem:#}"
        );
    }
    assert_eq!(asked.full.load(Relaxed), 1);
}

/// Who asked for what, in order.
type Log = Arc<std::sync::Mutex<Vec<String>>>;

/// The app is installed at `o`, and may not read the checks.
async fn answer_app(State(log): State<Log>, request: Request) -> Response {
    let who = request.headers()["authorization"].to_str().unwrap();
    let who = match who {
        "Bearer t" => "person",
        "Bearer app" => "app",
        _ => "sign-in",
    };
    let path = request.uri().path().to_owned();
    log.lock().unwrap().push(format!("{who} {path}"));
    let body = match path.as_str() {
        "/app/installations" => json!([
            { "id": 1, "account": { "login": "old" }, "suspended_at": "2026-01-01T00:00:00Z" },
            { "id": 2, "account": { "login": "O" }, "suspended_at": null },
        ]),
        "/app/installations/2/access_tokens" => json!({ "token": "app" }),
        path if who == "app" && path.ends_with("/check-runs") => {
            return (StatusCode::FORBIDDEN, Json(json!({ "message": "no" }))).into_response();
        }
        path if path.ends_with("/labels/gone") => return StatusCode::NOT_FOUND.into_response(),
        _ => json!({}),
    };
    Json(body).into_response()
}

async fn with_app() -> (GitHub, Log) {
    let log = Log::default();
    let app = Router::new()
        .fallback(answer_app)
        .with_state(Arc::clone(&log));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let key = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/github/testdata/not-a-secret.pem"
    );
    let settings = GitHubSettings {
        token: Some("t".into()),
        app: Some(AppSettings {
            client_id: "Iv1".into(),
            key: key.into(),
        }),
        api,
        ..GitHubSettings::default()
    };
    (GitHub::new(settings).unwrap(), log)
}

async fn read(github: &GitHub, path: &str) -> anyhow::Result<()> {
    github.get::<serde_json::Value>("t", path, &[]).await?;
    Ok(())
}

fn drain(log: &Log) -> Vec<String> {
    std::mem::take(&mut *log.lock().unwrap())
}

#[tokio::test]
async fn the_app_reads_and_the_person_acts() {
    let (github, log) = with_app().await;
    for path in [
        "/repos/o/a/pulls/7",
        "/repos/other/b/pulls/8",
        "/user",
        "/repos/o/a",
    ] {
        read(&github, path).await.unwrap();
    }
    let expected = [
        "sign-in /app/installations",
        "sign-in /app/installations/2/access_tokens",
        "app /repos/o/a/pulls/7",
        // Someone else's repository, where the app cannot be installed.
        "app /repos/other/b/pulls/8",
        "person /user",
        "person /repos/o/a",
    ];
    assert_eq!(drain(&log), expected);
    github.add_label("o/a", 7, "bug").await.unwrap();
    let expected = [
        "app /repos/o/a/labels/bug",
        "person /repos/o/a/issues/7/labels",
    ];
    assert_eq!(drain(&log), expected);
}

#[tokio::test]
async fn the_person_reads_what_the_app_may_not() {
    let (github, log) = with_app().await;
    read(&github, "/repos/o/a/pulls/7").await.unwrap();
    drain(&log);
    for commit in [1, 2] {
        let path = format!("/repos/o/a/commits/{commit}/check-runs");
        read(&github, &path).await.unwrap();
    }
    // The app is not asked again.
    let expected = [
        "app /repos/o/a/commits/1/check-runs",
        "person /repos/o/a/commits/1/check-runs",
        "person /repos/o/a/commits/2/check-runs",
    ];
    assert_eq!(drain(&log), expected);
    // What nobody finds is an error, and says nothing about the app.
    for _ in 0..2 {
        assert!(read(&github, "/repos/o/a/labels/gone").await.is_err());
    }
    assert_eq!(drain(&log).len(), 4);
}
