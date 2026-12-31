#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! What is safe to merge, and merging it, against a fake GitHub that changes.

use auauah::{
    fleet::Fleet,
    safe::{Chosen, Pace, Safe},
    settings::{GitHubSettings, ProjectSettings, SafeSettings, Settings},
    web,
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone)]
struct Pull {
    author: &'static str,
    /// The last commit; its number is also the number of pushes.
    sha: String,
    state: &'static str,
    /// The version and the size of an update.
    update: (&'static str, &'static str),
    signed: bool,
    file: &'static str,
    lines: u64,
    checks: Vec<Option<&'static str>>,
    merged: bool,
}

/// What GitHub was told to do.
type Log = Vec<String>;

#[derive(Default)]
struct Hub {
    pulls: BTreeMap<u64, Pull>,
    log: Log,
    /// Whether a merge takes until the test says so.
    slow: bool,
}

type Shared = Arc<Mutex<Hub>>;
type Place = Path<(String, String, u64)>;

fn update(version: &'static str, size: &'static str) -> Pull {
    Pull {
        author: "dependabot[bot]",
        sha: "a".into(),
        state: "clean",
        update: (version, size),
        signed: true,
        file: "Cargo.lock",
        lines: 4,
        checks: vec![Some("success"), Some("success")],
        merged: false,
    }
}

fn docs(author: &'static str) -> Pull {
    Pull {
        author,
        file: "docs/start.md",
        ..update("", "")
    }
}

fn with(pull: Pull, change: impl FnOnce(&mut Pull)) -> Pull {
    let mut pull = pull;
    change(&mut pull);
    pull
}

fn hub() -> Shared {
    let pulls = [
        (1, update("1.2.3", "patch")),
        (2, update("1.3.0", "minor")),
        (3, docs("Ann")),
        (4, docs("me")),
        (5, update("2.0.0", "major")),
        (6, docs("stranger")),
        (7, with(docs("Ann"), |p| p.file = "src/main.rs")),
        (8, with(update("1.0.1", "patch"), |p| p.checks.clear())),
        (9, with(update("1.0.1", "patch"), |p| p.signed = false)),
        (10, with(docs("Ann"), |p| p.lines = 11)),
    ];
    Arc::new(Mutex::new(Hub {
        pulls: pulls.into(),
        ..Hub::default()
    }))
}

async fn search(
    State(hub): State<Shared>,
    Query(query): Query<HashMap<String, String>>,
) -> Json<Value> {
    let item = |repo: &str, number: &u64, author: &str| {
        json!({
            "title": format!("P{number}"), "user": { "login": author },
            "html_url": format!("https://github.com/{repo}/pull/{number}"),
            "updated_at": "2026-12-30T07:00:00Z",
        })
    };
    let hub = hub.lock().unwrap();
    let open = hub.pulls.iter().filter(|(_, p)| !p.merged);
    let mut items: Vec<Value> = open.map(|(n, p)| item("o/a", n, p.author)).collect();
    if query["q"].contains("user:me") {
        // In a repository that the person cannot merge in.
        items = vec![item("o/read-only", &1, "dependabot[bot]")];
    }
    Json(json!({ "items": items }))
}

async fn details(State(hub): State<Shared>, Path((_, _, n)): Place) -> Json<Value> {
    let hub = hub.lock().unwrap();
    let pull = &hub.pulls[&n];
    Json(json!({
        "head": { "sha": pull.sha }, "mergeable_state": pull.state, "merged": pull.merged,
        "state": if pull.merged { "closed" } else { "open" }, "requested_reviewers": [],
        "additions": pull.lines, "deletions": 0, "created_at": "2026-01-01T00:00:00Z",
    }))
}

async fn commits(State(hub): State<Shared>, Path((_, _, n)): Place) -> Json<Value> {
    let hub = hub.lock().unwrap();
    let pull = &hub.pulls[&n];
    let (version, size) = pull.update;
    let message = format!(
        "Bump x\n\n---\nupdated-dependencies:\n- dependency-name: x\n  \
         dependency-version: {version}\n  update-type: version-update:semver-{size}\n..."
    );
    Json(json!([{
        "sha": pull.sha, "author": { "login": pull.author },
        "commit": { "message": message, "verification": { "verified": pull.signed } },
    }]))
}

async fn files(State(hub): State<Shared>, Path((_, _, n)): Place) -> Json<Value> {
    let file = hub.lock().unwrap().pulls[&n].file;
    Json(json!([{ "filename": file, "patch": "+a", "changes": 1 }]))
}

async fn checks(
    State(hub): State<Shared>,
    Path((_, _, sha)): Path<(String, String, String)>,
) -> Json<Value> {
    let hub = hub.lock().unwrap();
    // The number of the pull request is in the address of its commit.
    let number = sha.split('-').next_back().and_then(|n| n.parse().ok());
    let pull = &hub.pulls[&number.unwrap()];
    let runs = pull.checks.iter().enumerate();
    let runs = runs.map(|(i, c)| json!({ "name": format!("c{i}"), "conclusion": c }));
    Json(json!({ "check_runs": runs.collect::<Vec<_>>() }))
}

async fn approve(
    State(hub): State<Shared>,
    Path((_, _, n)): Place,
    Json(body): Json<Value>,
) -> Json<Value> {
    let said = format!("{} {n} {}", body["event"], body["commit_id"]);
    hub.lock().unwrap().log.push(said.replace('"', ""));
    Json(json!({}))
}

async fn comment(
    State(hub): State<Shared>,
    Path((_, _, n)): Place,
    Json(body): Json<Value>,
) -> Json<Value> {
    let mut hub = hub.lock().unwrap();
    hub.log
        .push(format!("{} {n}", body["body"].as_str().unwrap()));
    // Dependabot answers with a new commit, which has no checks at first.
    let pull = hub.pulls.get_mut(&n).unwrap();
    pull.sha = format!("b-{n}");
    pull.state = "blocked";
    pull.checks = vec![Some("success")];
    Json(json!({}))
}

async fn merge(
    State(hub): State<Shared>,
    Path((_, _, n)): Place,
    Json(body): Json<Value>,
) -> Response {
    while hub.lock().unwrap().slow {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let mut hub = hub.lock().unwrap();
    if body["sha"] != json!(hub.pulls[&n].sha) {
        return (
            StatusCode::CONFLICT,
            Json(json!({ "message": "Head changed" })),
        )
            .into_response();
    }
    let said = format!("{} {n} {}", body["merge_method"], body["sha"]);
    hub.log.push(said.replace('"', ""));
    hub.pulls.get_mut(&n).unwrap().merged = true;
    if n == 1 {
        // Both change the same file.
        hub.pulls.get_mut(&2).unwrap().state = "dirty";
    }
    Json(json!({ "merged": true })).into_response()
}

async fn repository(Path((_, name)): Path<(String, String)>) -> Json<Value> {
    Json(json!({
        "permissions": { "push": name == "a" },
        "allow_squash_merge": false, "allow_rebase_merge": true,
    }))
}

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

fn github(hub: &Shared) -> Router {
    let empty = async || Json(json!([]));
    let statuses = async || Json(json!({ "statuses": [] }));
    let repo = Router::new()
        .route("/", get(repository))
        .route("/pulls/{n}", get(details))
        .route("/pulls/{n}/commits", get(commits))
        .route("/pulls/{n}/files", get(files))
        .route("/pulls/{n}/comments", get(empty))
        .route("/pulls/{n}/reviews", get(empty).post(approve))
        .route("/pulls/{n}/merge", put(merge))
        .route("/issues/{n}/comments", post(comment))
        .route("/commits/{sha}/check-runs", get(checks))
        .route("/commits/{sha}/status", get(statuses));
    Router::new()
        .route("/user", get(async || Json(json!({ "login": "me" }))))
        .route("/search/issues", get(search))
        .nest("/repos/{o}/{r}", repo)
        .with_state(Arc::clone(hub))
}

/// Auauah's settings for the fake GitHub.
async fn settings(hub: &Shared) -> Settings {
    for (number, pull) in &mut hub.lock().unwrap().pulls {
        pull.sha = format!("a-{number}");
    }
    Settings {
        amaru_bot: String::new(),
        github: GitHubSettings {
            token: Some("t".into()),
            api: serve(github(hub)).await,
            ..GitHubSettings::default()
        },
        projects: vec![ProjectSettings::new("o/a")],
        safe: SafeSettings {
            people: vec!["ann".into()],
            ..SafeSettings::default()
        },
        ..Settings::default()
    }
}

const PACE: Pace = Pace {
    recheck: Duration::from_millis(20),
    patience: Duration::from_secs(5),
    settle: Duration::ZERO,
};

async fn looked(hub: &Shared) -> Arc<Safe> {
    let safe = Safe::new(&settings(hub).await, PACE).unwrap().unwrap();
    safe.refresh().await;
    safe
}

fn view(safe: &Safe) -> Value {
    serde_json::to_value(safe.view()).unwrap()
}

fn chosen(numbers: &[u64]) -> Vec<Chosen> {
    let one = |n: &u64| Chosen {
        reference: format!("o/a#{n}"),
        sha: format!("a-{n}"),
    };
    numbers.iter().map(one).collect()
}

/// The reference and the note of each, once all is over.
async fn done(safe: &Safe) -> Vec<(String, String)> {
    for _ in 0..1_000 {
        let batch = &view(safe)["batch"];
        if batch["running"] == json!(false) {
            let text = |item: &Value, field: &str| item[field].as_str().unwrap().to_owned();
            let items = batch["items"].as_array().unwrap().iter();
            return items
                .map(|i| (text(i, "reference"), text(i, "note")))
                .collect();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the merges do not end: {}", view(safe)["batch"]);
}

#[tokio::test]
async fn lists_what_is_safe() {
    let safe = looked(&hub()).await;
    let view = view(&safe);
    assert_eq!(view["errors"], json!([]));
    let pulls = view["pulls"].as_array().unwrap().iter();
    let pulls: Vec<_> = pulls.map(|p| [&p["reference"], &p["what"]]).collect();
    let docs = "4 lines in 1 documentation file";
    let passed = "All 2 checks passed.";
    let own = "Yours, so it is merged without an approval.";
    let expected = [
        ["o/a#1", &format!("Patch update. {passed}")],
        ["o/a#2", &format!("Minor update. {passed}")],
        ["o/a#3", &format!("{docs}, by someone you know. {passed}")],
        ["o/a#4", &format!("{docs}. {passed} {own}")],
    ];
    assert_eq!(json!(pulls), json!(expected));
}

#[tokio::test]
async fn says_why_the_rest_is_not_safe() {
    let safe = looked(&hub()).await;
    let view = view(&safe);
    let left = view["left_out"].as_array().unwrap().iter();
    let left: Vec<_> = left
        .map(|l| [&l["reason"], &l["pulls"][0]["reference"]])
        .collect();
    let expected = [
        ["major", "o/a#5"],
        ["touched", "o/a#9"],
        ["stranger", "o/a#6"],
        ["no_checks", "o/a#8"],
    ];
    assert_eq!(json!(left), json!(expected));
}

/// Wait until `item` of the batch has this in `field`.
async fn until(safe: &Safe, item: usize, field: &str, expected: &str) {
    for _ in 0..1_000 {
        if view(safe)["batch"]["items"][item][field] == expected {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("no {expected}: {}", view(safe)["batch"]);
}

#[tokio::test]
async fn an_update_is_merged_after_its_rebase() {
    let hub = hub();
    let safe = looked(&hub).await;
    safe.merge(&chosen(&[1, 2])).unwrap();
    // The rebased one waits for the check that the person saw pass before.
    until(&safe, 1, "note", "Waits for all of its checks.").await;
    hub.lock().unwrap().pulls.get_mut(&2).unwrap().checks = vec![Some("success"); 2];
    let notes = done(&safe).await;
    assert!(notes.iter().all(|(_, note)| note == "Approved and merged."));
    let expected = [
        "APPROVE 1 a-1",
        "rebase 1 a-1",
        "@dependabot rebase 2",
        "APPROVE 2 b-2",
        "rebase 2 b-2",
    ];
    assert_eq!(hub.lock().unwrap().log, expected);
    assert_eq!(view(&safe)["pulls"].as_array().unwrap().len(), 2);
    safe.close();
    assert_eq!(view(&safe)["batch"], json!(null));
}

#[tokio::test]
async fn a_documentation_change_with_a_new_commit_is_skipped() {
    let hub = hub();
    let safe = looked(&hub).await;
    hub.lock().unwrap().pulls.get_mut(&3).unwrap().sha = "b-3".into();
    safe.merge(&chosen(&[3, 4])).unwrap();
    let notes = done(&safe).await.into_iter().map(|(_, note)| note);
    let expected = ["Skipped: it got a new commit after you looked.", "Merged."];
    assert_eq!(notes.collect::<Vec<_>>(), expected);
    // GitHub refuses an approval of one's own.
    assert_eq!(hub.lock().unwrap().log, ["rebase 4 a-4"]);
}

#[tokio::test]
async fn a_rebase_to_another_version_is_not_what_the_person_saw() {
    let hub = hub();
    let safe = looked(&hub).await;
    {
        let mut hub = hub.lock().unwrap();
        let pull = hub.pulls.get_mut(&2).unwrap();
        pull.sha = "b-2".into();
        pull.update = ("1.4.0", "minor");
    }
    safe.merge(&chosen(&[2])).unwrap();
    let (_, note) = &done(&safe).await[0];
    assert_eq!(note, "Skipped: it is another update than the one you saw.");
    assert!(hub.lock().unwrap().log.is_empty());
}

#[tokio::test]
async fn the_api_refuses_what_is_not_on_the_list_and_a_second_batch() {
    let hub = hub();
    let settings = settings(&hub).await;
    let safe = Safe::new(&settings, PACE).unwrap().unwrap();
    safe.refresh().await;
    let fleet = Fleet::new(settings).unwrap();
    let app = web::router(fleet, None, None, Some(Arc::clone(&safe)));
    let url = format!("{}/api/safe/batch", serve(app).await);
    let http = reqwest::Client::new();
    let merge = async |number: u64, sha: &str| {
        let pull = json!({ "reference": format!("o/a#{number}"), "sha": sha });
        let request = http.post(&url).json(&json!({ "pulls": [pull] }));
        request.send().await.unwrap().status()
    };
    assert_eq!(merge(1, "old").await, StatusCode::CONFLICT);
    assert_eq!(merge(5, "a-5").await, StatusCode::CONFLICT);
    hub.lock().unwrap().slow = true;
    assert_eq!(merge(1, "a-1").await, StatusCode::ACCEPTED);
    assert_eq!(merge(4, "a-4").await, StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_stop_finishes_the_merge_that_runs() {
    let hub = hub();
    let safe = looked(&hub).await;
    hub.lock().unwrap().slow = true;
    safe.merge(&chosen(&[1, 4])).unwrap();
    until(&safe, 0, "stage", "merging").await;
    safe.stop();
    hub.lock().unwrap().slow = false;
    let notes = done(&safe).await.into_iter().map(|(_, note)| note);
    let expected = ["Approved and merged.", "You stopped before it was merged."];
    assert_eq!(notes.collect::<Vec<_>>(), expected);
}
