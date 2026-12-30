#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! `auauah triage` against a small fake GitHub and a fake model.

use auauah::{
    settings::{GitHubSettings, ModelSettings, ProjectSettings, Settings},
    triage::{Scope, Triager},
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

/// A repository with issues for each case. It only answers reads.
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
    GitHubSettings {
        enabled: true,
        token: Some("t".into()),
        api: serve(app).await,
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
