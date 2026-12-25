#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Auauah against small fake bots and a fake `amaru-bot`.

use auauah::{
    fleet::{Fleet, Status},
    settings::{ListedBot, Settings},
};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::get,
};
use serde_json::{Value, json};
use std::{os::unix::fs::PermissionsExt, path::Path, sync::Arc};

/// What the bot says of itself, and its one ticket.
fn answers(state: &str) -> (Value, Value) {
    let info = json!({
        "version": "0.2.0", "revision": null, "a_new_field": 1,
        "projects": [{ "repo": "o/a", "waiting_for_sign_in": [] }],
        "states": [
            { "name": "IMPLEMENTING", "active": true, "terminal": false },
            { "name": "BLOCKED", "active": false, "terminal": false },
            { "name": "DONE", "active": false, "terminal": true },
        ],
    });
    let tickets = json!({
        "total": 1,
        "tickets": [{ "id": 7, "reference": "o/a#7", "title": "T", "state": state }],
    });
    (info, tickets)
}

/// A bot that asks for `token` and has one ticket in `state`.
async fn bot(token: &'static str, state: &'static str) -> (String, tokio::task::JoinHandle<()>) {
    let (info, tickets) = answers(state);
    let answer = move |body: Value| {
        get(
            move |State(token): State<&'static str>, headers: HeaderMap| async move {
                let given = headers.get("authorization").and_then(|v| v.to_str().ok());
                if given == Some(&format!("Bearer {token}")) {
                    (StatusCode::OK, Json(body))
                } else {
                    (StatusCode::UNAUTHORIZED, Json(Value::Null))
                }
            },
        )
    };
    let app = Router::new()
        .route("/api/info", answer(info))
        .route("/api/tickets", answer(tickets))
        .route("/api/interventions", answer(json!([])))
        .with_state(token);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, server)
}

fn listed(name: &str, url: &str, token: &str) -> ListedBot {
    ListedBot {
        name: name.into(),
        url: url.into(),
        token: Some(token.into()),
    }
}

/// An `amaru-bot` that lists `rows` and knows every bot's token as `made`.
fn amaru_bot(dir: &Path, rows: &Value) -> Settings {
    let path = dir.join("amaru-bot");
    let script =
        format!("#!/bin/sh\ncase \"$1\" in\nlist) echo '{rows}' ;;\ntoken) echo made ;;\nesac\n");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    Settings {
        amaru_bot: path.to_str().unwrap().into(),
        ..Settings::default()
    }
}

fn statuses(fleet: &Arc<Fleet>) -> Vec<(String, Status)> {
    let bots = fleet.view().bots;
    bots.into_iter().map(|b| (b.name, b.status)).collect()
}

#[tokio::test]
async fn finds_the_bots_of_amaru_bot_and_their_tokens() {
    let (url, _server) = bot("made", "IMPLEMENTING").await;
    let dir = tempfile::tempdir().unwrap();
    let rows = json!([
        { "name": "off", "state": "stopped", "port": 1, "url": null, "image": null },
        // Bound to every address, as `bind = 0.0.0.0` gives.
        { "name": "on", "state": "running", "url": url.replace("127.0.0.1", "0.0.0.0"), "image": "i" },
    ]);
    let fleet = Fleet::new(amaru_bot(dir.path(), &rows)).unwrap();
    fleet.refresh().await;
    let expected = [
        ("off".to_owned(), Status::Stopped),
        ("on".to_owned(), Status::Working),
    ];
    assert_eq!(statuses(&fleet), expected);
    let on = fleet.view().bots.pop().unwrap();
    assert_eq!((on.url, on.working.len()), (Some(url), 1));
    assert_eq!(on.repos, ["o/a"]);
}

#[tokio::test]
async fn a_bot_that_goes_away_keeps_what_it_said_last() {
    let (url, server) = bot("t", "BLOCKED").await;
    let settings = Settings {
        amaru_bot: String::new(),
        bots: vec![listed("a", &url, "t")],
        ..Settings::default()
    };
    let fleet = Fleet::new(settings).unwrap();
    assert_eq!(statuses(&fleet), [("a".to_owned(), Status::Connecting)]);
    fleet.refresh().await;
    assert_eq!(statuses(&fleet), [("a".to_owned(), Status::Idle)]);
    server.abort();
    let _ = server.await;
    fleet.refresh().await;
    let view = fleet.view();
    let a = view.bots.first().unwrap();
    assert_eq!((a.status, a.blocked), (Status::Offline, 1));
    assert!(a.error.is_some() && a.seen_at.is_some());
    assert_eq!(view.attention.len(), 1);
}

#[tokio::test]
async fn one_wrong_token_does_not_hide_the_other_bots() {
    let (good, _a) = bot("t", "IMPLEMENTING").await;
    let (bad, _b) = bot("other", "IMPLEMENTING").await;
    let settings = Settings {
        amaru_bot: "/nonexistent/amaru-bot".into(),
        bots: vec![listed("bad", &bad, "t"), listed("good", &good, "t")],
        ..Settings::default()
    };
    let fleet = Fleet::new(settings).unwrap();
    fleet.refresh().await;
    let expected = [
        ("bad".to_owned(), Status::Offline),
        ("good".to_owned(), Status::Working),
    ];
    assert_eq!(statuses(&fleet), expected);
    let view = fleet.view();
    assert!(
        view.bots
            .first()
            .unwrap()
            .error
            .as_deref()
            .unwrap()
            .contains("refused the token")
    );
    assert!(view.discovery_error.unwrap().contains("cannot run"));
}
