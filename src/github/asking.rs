//! How often Auauah asks GitHub, against a fake one.

use super::GitHub;
use crate::{
    fleet::Fleet,
    metrics::Metrics,
    settings::{GitHubSettings, Settings},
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
