#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! `auauah triage` against a small fake GitHub and a fake model.

use auauah::{
    fleet::Fleet,
    settings::{GitHubSettings, ModelSettings, ProjectSettings, Settings},
    triage::{Board, Scope, Triager},
    web,
};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

const ALL: Scope = Scope {
    limit: 40,
    only: Vec::new(),
};

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

fn issue(number: u64, more: &Value) -> Value {
    let mut issue = json!({
        "number": number, "title": format!("T{number}"), "body": null, "labels": [],
        "html_url": format!("https://github.com/o/a/issues/{number}"),
        "user": { "login": "ann" }, "assignees": [], "comments": 0,
        "sub_issues_summary": { "total": 0 },
        "issue_dependencies_summary": { "blocked_by": 0 },
    });
    let fields = issue.as_object_mut().unwrap();
    fields.extend(more.as_object().unwrap().clone());
    issue
}

/// The labels of the repository. Only one issue takes them.
fn labels() -> Router {
    let add = async |Json(body): Json<Value>| {
        assert_eq!(body, json!({ "labels": ["needs-implementation"] }));
        Json(json!([]))
    };
    let label = async || Json(json!({ "name": "needs-implementation" }));
    Router::new()
        .route("/repos/o/a/labels/needs-implementation", get(label))
        .route("/repos/o/a/issues/4/labels", post(add))
}

/// A repository with issues for each case.
async fn github() -> GitHubSettings {
    let open = json!([
        issue(9, &json!({ "body": "Fixes #1", "pull_request": {} })),
        issue(5, &json!({ "body": "unclear", "comments": 1 })),
        issue(4, &json!({ "body": "clear" })),
        issue(3, &json!({ "labels": [{ "name": "needs-analysis" }] })),
        issue(2, &json!({ "assignees": [{ "login": "bob" }] })),
        issue(1, &json!({})),
    ]);
    let comments = json!([{ "body": "A comment", "user": { "login": "bob" } }]);
    let app = Router::new()
        .route("/repos/o/a/issues", get(async || Json(open)))
        .route("/repos/o/a/issues/5/comments", get(async || Json(comments)));
    let app = app.merge(labels());
    GitHubSettings {
        enabled: true,
        token: Some("t".into()),
        api: serve(app).await,
        ..GitHubSettings::default()
    }
}

type Requests = Arc<Mutex<Vec<(HeaderMap, Value)>>>;

/// What the model says to a request.
fn said(body: &Value) -> String {
    let messages = body["messages"].as_array().unwrap();
    if messages.len() == 2 {
        return "I think it is fine".into();
    }
    let ready = messages[1]["content"]
        .as_str()
        .unwrap()
        .ends_with("\nclear");
    let verdict = if ready {
        json!({ "suggestion": "implement", "confidence": "high", "reason": "It is clear.",
                "missing": [] })
    } else {
        json!({ "suggestion": "ask", "confidence": "low", "reason": "No [steps](x).",
                "missing": ["Which version?"] })
    };
    verdict.to_string()
}

/// A model that finds "clear" issues ready. It is busy at first, takes no
/// schema, and forgets the format until it is asked again.
async fn answer(
    State(requests): State<Requests>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> axum::response::Response {
    let count = {
        let mut requests = requests.lock().unwrap();
        requests.push((headers, body.clone()));
        requests.len()
    };
    if count == 1 {
        return (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "0")], "").into_response();
    }
    if body.get("response_format").is_some() {
        return (StatusCode::BAD_REQUEST, "no schema").into_response();
    }
    let content = said(&body);
    let usage = json!({ "prompt_tokens": 10, "completion_tokens": 1 });
    Json(json!({ "choices": [{ "message": { "content": content } }], "usage": usage }))
        .into_response()
}

async fn settings(requests: Option<&Requests>) -> Settings {
    let mut settings = Settings {
        amaru_bot: String::new(),
        github: github().await,
        ..Settings::default()
    };
    if let Some(requests) = requests {
        let app = Router::new().route("/v1/chat/completions", post(answer));
        let url = serve(app.with_state(Arc::clone(requests))).await;
        settings.model = Some(ModelSettings {
            url: format!("{url}/v1/"),
            name: "m".into(),
            // Cargo sets this one for every test.
            key_env: Some("CARGO_PKG_NAME".into()),
            daily_limit: 200,
        });
    }
    settings
}

async fn report(settings: Settings, scope: &Scope) -> String {
    let project = ProjectSettings::new("o/a");
    let triager = Triager::new(settings).await.unwrap();
    triager.report(&project, scope).await.unwrap()
}

#[tokio::test]
async fn suggests_what_to_do_with_the_issues_that_the_rules_leave() {
    let requests = Requests::default();
    let report = report(settings(Some(&requests)).await, &ALL).await;
    let expected = "\
# Suggestions for o/a

5 open issues: 2 judged, 3 set aside by the rules, 0 not judged.
Model: m. Tokens in this run so far: 40 in, 4 out.

Tick the ones that you disagree with, and write what you would have said.

## Ready to implement: add `needs-implementation` (1)

- [ ] [#4](https://github.com/o/a/issues/4) T4 (sure)  
  It is clear.

## Ask the reporter (1)

- [ ] [#5](https://github.com/o/a/issues/5) T5 (not sure)  
  No \\[steps\\](x).
  - Which version?

## Set aside by the rules

- **An open pull request closes it** (1): [#1](https://github.com/o/a/issues/1) (#9)
- **Assigned** (1): [#2](https://github.com/o/a/issues/2) (bob)
- **Waits for its analysis** (1): [#3](https://github.com/o/a/issues/3)
";
    assert_eq!(report, expected);
    let requests = requests.lock().unwrap();
    let (headers, _) = requests.first().unwrap();
    assert_eq!(headers["authorization"], "Bearer auauah");
    let commented = |(_, body): &(HeaderMap, Value)| body.to_string().contains("A comment");
    assert!(requests.iter().any(commented));
}

#[tokio::test]
async fn without_a_model_only_the_rules_run() {
    let report = report(settings(None).await, &ALL).await;
    assert!(report.contains("0 judged, 3 set aside by the rules, 2 not judged"));
    assert!(report.contains("There is no `model` in the settings."));
}

#[tokio::test]
async fn sends_no_more_issues_than_asked_for() {
    let requests = Requests::default();
    let scope = Scope { limit: 1, ..ALL };
    let limited = report(settings(Some(&requests)).await, &scope).await;
    assert!(limited.contains("1 judged, 3 set aside by the rules, 1 not judged"));
    assert!(limited.contains("beyond `--limit`"));
    let scope = Scope {
        only: vec![4],
        ..ALL
    };
    let one = report(settings(Some(&requests)).await, &scope).await;
    assert!(one.contains("1 open issues: 1 judged, 0 set aside"));
}

#[tokio::test]
async fn a_missing_key_stops_before_anything_is_read() {
    let mut settings = settings(Some(&Requests::default())).await;
    settings.model.as_mut().unwrap().key_env = Some("AUAUAH_NO_SUCH_KEY".into());
    let error = Triager::new(settings).await.unwrap_err();
    assert!(error.to_string().contains("AUAUAH_NO_SUCH_KEY"));
}

/// The page of these settings, after a first look at the issues.
async fn page(settings: Settings) -> (Arc<Board>, String) {
    let settings = Settings {
        projects: vec![ProjectSettings::new("o/a")],
        ..settings
    };
    let fleet = Fleet::new(settings.clone()).unwrap();
    let board = Board::new(settings, Arc::clone(&fleet)).unwrap().unwrap();
    board.round().await;
    let url = serve(web::router(fleet, Some(Arc::clone(&board)), None, None)).await;
    (board, format!("{url}/api/triage"))
}

async fn seen(url: &str) -> Value {
    reqwest::get(url).await.unwrap().json().await.unwrap()
}

/// The number, the suggestion and whether it was corrected, of each issue.
fn items(view: &Value) -> Vec<(u64, String, bool)> {
    let items = view["items"].as_array().unwrap().iter();
    let item = |i: &Value| {
        let suggestion = i["suggestion"].as_str().unwrap().to_owned();
        (
            i["number"].as_u64().unwrap(),
            suggestion,
            i["corrected"] == true,
        )
    };
    items.map(item).collect()
}

async fn say(url: &str, number: u64, answer: &str) -> StatusCode {
    let body = json!({ "repo": "o/a", "number": number, "answer": answer });
    let request = reqwest::Client::new()
        .post(format!("{url}/answers"))
        .json(&body);
    request.send().await.unwrap().status()
}

#[tokio::test]
async fn the_page_judges_an_issue_once() {
    let requests = Requests::default();
    let (board, url) = page(settings(Some(&requests)).await).await;
    let view = seen(&url).await;
    let expected = [(4, "implement".into(), false), (5, "ask".into(), false)];
    assert_eq!(items(&view), expected);
    assert_eq!(
        (&view["unjudged"], &view["errors"]),
        (&json!(0), &json!([]))
    );
    assert_eq!(view["set_aside"]["Assigned"], 1);
    assert!(view["running"].is_null() && view["read_at"].is_string());
    let sent = requests.lock().unwrap().len();
    board.round().await;
    assert_eq!(requests.lock().unwrap().len(), sent);
}

#[tokio::test]
async fn the_page_keeps_what_the_person_says() {
    let (_board, url) = page(settings(Some(&Requests::default())).await).await;
    assert_eq!(say(&url, 4, "analyze").await, StatusCode::NO_CONTENT);
    assert_eq!(say(&url, 5, "later").await, StatusCode::NO_CONTENT);
    assert_eq!(say(&url, 99, "later").await, StatusCode::NOT_FOUND);
    let view = seen(&url).await;
    assert_eq!(items(&view), [(4, "analyze".into(), true)]);
    assert_eq!(view["hidden"], 1);
    let client = reqwest::Client::new();
    let undo = client.delete(format!("{url}/answers"));
    let undo = undo.json(&json!({ "repo": "o/a", "number": 4 }));
    assert_eq!(undo.send().await.unwrap().status(), StatusCode::NO_CONTENT);
    assert_eq!(items(&seen(&url).await), [(4, "implement".into(), false)]);
    let again = client.delete(format!("{url}/hidden")).send().await.unwrap();
    assert_eq!(again.status(), StatusCode::NO_CONTENT);
    assert_eq!(items(&seen(&url).await).len(), 2);
    // What a form of another site could send.
    let form = client.post(format!("{url}/look")).body("{\"again\":true}");
    let status = form.send().await.unwrap().status();
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

async fn apply(url: &str, number: u64, suggestion: &str) -> (StatusCode, String) {
    let body = json!({ "repo": "o/a", "number": number, "suggestion": suggestion });
    let request = reqwest::Client::new().post(format!("{url}/labels"));
    let response = request.json(&body).send().await.unwrap();
    (response.status(), response.text().await.unwrap())
}

#[tokio::test]
async fn the_page_adds_the_label_of_a_suggestion() {
    let (_board, url) = page(settings(Some(&Requests::default())).await).await;
    // Not what the page shows, and a suggestion that has no label.
    let (_, stale) = apply(&url, 4, "analyze").await;
    assert!(stale.contains("not the same any more"), "{stale}");
    let (_, none) = apply(&url, 5, "ask").await;
    assert!(none.contains("has no label"), "{none}");
    assert_eq!(apply(&url, 4, "implement").await.0, StatusCode::NO_CONTENT);
    let view = seen(&url).await;
    assert_eq!(items(&view), [(5, "ask".into(), false)]);
    assert_eq!(view["set_aside"]["Has the label `needs-implementation`"], 1);
}

#[tokio::test]
async fn the_page_does_not_create_a_label() {
    let (_board, url) = page(settings(Some(&Requests::default())).await).await;
    say(&url, 4, "analyze").await;
    let (status, problem) = apply(&url, 4, "analyze").await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    let expected = "cannot find the label needs-analysis in o/a: GitHub answered 404";
    assert!(problem.starts_with(expected), "{problem}");
    assert_eq!(items(&seen(&url).await).len(), 2);
}

#[tokio::test]
async fn the_page_works_without_the_model() {
    let mut settings = settings(Some(&Requests::default())).await;
    settings.model.as_mut().unwrap().key_env = Some("AUAUAH_NO_SUCH_KEY".into());
    let (_board, url) = page(settings).await;
    let view = seen(&url).await;
    assert_eq!(
        (&view["unjudged"], &view["model"]),
        (&json!(2), &Value::Null)
    );
    let error = view["errors"][0].as_str().unwrap();
    assert!(error.contains("AUAUAH_NO_SUCH_KEY"));
}

#[tokio::test]
async fn the_page_stops_at_the_limit_of_the_day() {
    let requests = Requests::default();
    let mut settings = settings(Some(&requests)).await;
    settings.model.as_mut().unwrap().daily_limit = 1;
    let (_board, url) = page(settings).await;
    let view = seen(&url).await;
    assert_eq!((items(&view).len(), &view["unjudged"]), (1, &json!(1)));
    assert!(view["errors"][0].as_str().unwrap().contains("daily_limit"));
}

#[tokio::test]
async fn the_page_says_when_a_project_could_not_be_read() {
    let mut settings = settings(None).await;
    settings.github.api = "http://127.0.0.1:1".into();
    let (_board, url) = page(settings).await;
    let view = seen(&url).await;
    assert!(view["read_at"].is_null());
    let error = view["errors"][0].as_str().unwrap();
    assert!(error.starts_with("o/a: GitHub cannot be reached"));
}

#[tokio::test]
async fn another_model_judges_again_only_when_asked() {
    let requests = Requests::default();
    let dir = tempfile::tempdir().unwrap();
    let mut settings = settings(Some(&requests)).await;
    settings.database = Some(dir.path().join("a.db"));
    page(settings.clone()).await;
    settings.model.as_mut().unwrap().name = "other".into();
    let sent = requests.lock().unwrap().len();
    let (board, url) = page(settings).await;
    assert_eq!(seen(&url).await["outdated"], 2);
    assert_eq!(requests.lock().unwrap().len(), sent);
    board.look(true);
    board.round().await;
    assert_eq!(seen(&url).await["outdated"], 0);
}
