#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! What waits for the person and what nobody touches, against a fake GitHub.

use auauah::{
    fleet::Fleet,
    settings::{GitHubSettings, ProjectSettings, Settings},
};
use axum::{
    Json, Router,
    extract::{Path, Query},
    routing::get,
};
use serde_json::{Value, json};
use std::collections::HashMap;

/// The pull requests that a search finds.
fn found(query: &str) -> Value {
    let pull = |repo: &str, number: u64, author: &str, day: u64| {
        json!({
            "title": format!("P{number}"), "user": { "login": author },
            "html_url": format!("https://github.com/{repo}/pull/{number}"),
            "updated_at": format!("2026-12-{day:02}T07:00:00Z"),
        })
    };
    let items = if query.contains("updated:<") {
        if query.contains("repo:o/p") {
            vec![
                pull("o/p", 5, "ann", 3),
                pull("o/p", 6, "dependabot[bot]", 2),
                pull("o/p", 7, "dependabot[bot]", 1),
            ]
        } else if query.contains("author:@me") || query.contains("user:me") {
            // The same one from two searches.
            vec![pull("me/a", 4, "me", 4)]
        } else {
            vec![]
        }
    } else if query.contains("reviewed-by:@me") {
        vec![pull("o/a", 3, "ann", 26)]
    } else if query.contains("review-requested:@me") {
        vec![pull("o/a", 2, "ann", 27)]
    } else {
        vec![pull("o/a", 1, "me", 28), pull("o/a", 8, "me", 29)]
    };
    json!({ "items": items })
}

async fn details(Path((_, _, number)): Path<(String, String, u64)>) -> Json<Value> {
    let state = if number == 1 { "dirty" } else { "clean" };
    Json(json!({
        "head": { "sha": "new" }, "mergeable_state": state,
        "requested_reviewers": if number == 5 { json!([{ "login": "bob" }]) } else { json!([]) },
    }))
}

async fn reviews(Path((_, _, number)): Path<(String, String, u64)>) -> Json<Value> {
    Json(if number == 3 {
        json!([{ "user": { "login": "me" }, "state": "CHANGES_REQUESTED", "commit_id": "old" }])
    } else {
        json!([])
    })
}

async fn github() -> GitHubSettings {
    let search = async |Query(query): Query<HashMap<String, String>>| Json(found(&query["q"]));
    let empty = async || Json(json!([]));
    let app = Router::new()
        .route("/user", get(async || Json(json!({ "login": "me" }))))
        .route("/notifications", get(empty))
        .route("/search/issues", get(search))
        .route("/repos/{o}/{r}/pulls/{n}", get(details))
        .route("/repos/{o}/{r}/pulls/{n}/reviews", get(reviews))
        .route("/repos/{o}/{r}/pulls/{n}/comments", get(empty))
        .route(
            "/repos/{o}/{r}/commits/{sha}/check-runs",
            get(async || Json(json!({ "check_runs": [] }))),
        )
        .route(
            "/repos/{o}/{r}/commits/{sha}/status",
            get(async || Json(json!({ "state": "pending", "statuses": [] }))),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    GitHubSettings {
        token: Some("t".into()),
        api,
        ..GitHubSettings::default()
    }
}

/// The reference, the kind and what is left of each.
fn found_in(list: &Value) -> Vec<[&str; 3]> {
    let pulls = list.as_array().unwrap().iter();
    let text = |p, field| Value::as_str(Value::get(p, field).unwrap()).unwrap();
    pulls
        .map(|p| ["reference", "kind", "what"].map(|field| text(p, field)))
        .collect()
}

#[tokio::test]
async fn tells_what_waits_for_the_person_and_what_nobody_touches() {
    let settings = Settings {
        amaru_bot: String::new(),
        github: github().await,
        projects: vec![ProjectSettings::new("o/p")],
        ..Settings::default()
    };
    let fleet = Fleet::new(settings).unwrap();
    fleet.refresh_github().await;
    let view = serde_json::to_value(fleet.view().pulls).unwrap();
    assert_eq!(view["errors"], json!([]));
    let list = |name: &str| found_in(&view[name]);
    let expected = [
        [
            "o/a#3",
            "review",
            "The author pushed after you asked for changes.",
        ],
        ["o/a#2", "review", "Your review is asked for."],
        ["o/a#1", "own", "It has a conflict with the base branch."],
    ];
    assert_eq!(list("your_move"), expected);
    let expected = [
        ["o/p", "updates", "2 of 2 ready to merge."],
        ["o/p#5", "other", "A review of bob is asked for."],
        ["me/a#4", "own", "Nobody has reviewed it."],
    ];
    assert_eq!(list("stale"), expected);
    assert_eq!(view["stale"][1]["waits_for"], json!("bob"));
}
