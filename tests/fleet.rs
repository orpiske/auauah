#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Auauah against small fake bots and a fake `amaru-bot`.

use auauah::{
    fleet::{Action, BotView, Fleet, MachineView, Status, Wanted},
    settings::{GitHubSettings, HostSettings, ListedBot, Settings},
};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    routing::get,
};
use serde_json::{Value, json};
use std::{collections::HashMap, os::unix::fs::PermissionsExt, path::Path, sync::Arc};

/// The default settings, without the GitHub of whoever runs the tests.
fn offline() -> Settings {
    Settings {
        github: GitHubSettings {
            enabled: false,
            ..GitHubSettings::default()
        },
        ..Settings::default()
    }
}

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
        "tickets": [{
            "id": 7, "reference": "o/a#7", "title": "T", "state": state,
            "issue_url": "https://github.com/o/a/issues/7",
            "pr_url": "https://github.com/o/a/pull/8",
        }],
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
    Settings {
        amaru_bot: executable(&path, &script),
        ..offline()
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
    assert_eq!(fleet.token("on").await.unwrap(), "made");
    assert!(fleet.token("on@mini").await.is_err());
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
        ..offline()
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
        ..offline()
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
    let here = view.machines.first().unwrap();
    assert!(here.error.as_ref().unwrap().contains("cannot run"));
}

fn executable(path: &Path, script: &str) -> String {
    std::fs::write(path, script).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_str().unwrap().into()
}

/// An `ssh` that runs the command on this machine. Nothing answers at `gone`.
fn ssh(dir: &Path) -> String {
    let script = "#!/bin/sh
[ \"$1\" = -G ] && { echo 'user me'; echo 'hostname 127.0.0.1'; exit; }
while [ \"$1\" != -- ]; do [ \"$1\" = -L ] && way=$2; shift; done
[ \"$2\" = gone ] && { echo 'connect to host gone: timed out' >&2; exit 255; }
[ -n \"$way\" ] && exec python3 \"${0%/*}/forward.py\" \"$way\"
exec sh -c \"$3\"
";
    executable(&dir.join("ssh"), script)
}

fn host(name: &str, amaru_bot: &str) -> HostSettings {
    HostSettings {
        name: name.into(),
        ssh: None,
        address: None,
        amaru_bot: amaru_bot.into(),
    }
}

fn everywhere(name: &str, url: &str) -> Value {
    row(name, &url.replace("127.0.0.1", "0.0.0.0"))
}

fn row(name: &str, url: &str) -> Value {
    json!({ "name": name, "state": "running", "url": url, "image": null })
}

#[tokio::test]
async fn finds_the_bots_of_other_hosts_over_ssh() {
    let (here, _a) = bot("made", "BLOCKED").await;
    let (there, _b) = bot("made", "IMPLEMENTING").await;
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    // Both machines have a bot `camel`; `shy` is bound to its own machine.
    let rows = json!([everywhere("camel", &there), row("shy", &there)]);
    let settings = Settings {
        hosts: vec![host("mini", &amaru_bot(two.path(), &rows).amaru_bot)],
        ssh_command: ssh(one.path()),
        ..amaru_bot(one.path(), &json!([everywhere("camel", &here)]))
    };
    let fleet = Fleet::new(settings).unwrap();
    fleet.refresh().await;
    let view = fleet.view();
    let bots = view.bots.iter();
    let short: Vec<_> = bots
        .map(|b| (b.name.as_str(), b.host.as_deref(), b.status))
        .collect();
    let expected = [
        ("camel", None, Status::Idle),
        ("camel", Some("mini"), Status::Working),
        ("shy", Some("mini"), Status::Offline),
    ];
    assert_eq!(short, expected);
    let shy = view.bots.last().unwrap();
    assert!(shy.url.is_none() && shy.error.as_ref().unwrap().contains("bind = 0.0.0.0"));
}

#[tokio::test]
async fn a_bot_that_refuses_connections_gets_advice_on_another_host_only() {
    let (url, server) = bot("made", "IMPLEMENTING").await;
    server.abort();
    let _ = server.await;
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let rows = json!([everywhere("camel", &url)]);
    let settings = Settings {
        hosts: vec![host("mini", &amaru_bot(two.path(), &rows).amaru_bot)],
        ssh_command: ssh(one.path()),
        ..amaru_bot(one.path(), &rows)
    };
    let fleet = Fleet::new(settings).unwrap();
    fleet.refresh().await;
    let errors: Vec<_> = fleet.view().bots.into_iter().map(|b| b.error).collect();
    let refuses = format!("{} refuses connections", url.replace("http://", ""));
    let advice = "If bind was changed after the bot started, restart the bot";
    let expected = [refuses.clone(), format!("{refuses}. {advice}")];
    assert_eq!(errors, expected.map(Some));
}

/// What `ssh -L` does, for the `local:port:remote:port` in its argument.
const FORWARD: &str = "
import socket, sys, threading
at, port, to, there = sys.argv[1].split(':')
def copy(a, b):
    while data := a.recv(65536): b.sendall(data)
    b.shutdown(socket.SHUT_WR)
server = socket.create_server((at, int(port)))
while True:
    a = server.accept()[0]
    b = socket.create_connection((to, int(there)))
    for pair in (a, b), (b, a): threading.Thread(target=copy, args=pair, daemon=True).start()
";

#[tokio::test]
async fn reads_a_bot_through_ssh_when_the_network_does_not_lead_there() {
    let (url, _server) = bot("made", "IMPLEMENTING").await;
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(one.path().join("forward.py"), FORWARD).unwrap();
    let rows = json!([everywhere("camel", &url)]);
    let mut mini = host("mini", &amaru_bot(two.path(), &rows).amaru_bot);
    mini.address = Some("mini.invalid".into());
    let settings = Settings {
        amaru_bot: String::new(),
        hosts: vec![mini],
        ssh_command: ssh(one.path()),
        ..offline()
    };
    let fleet = Fleet::new(settings).unwrap();
    for _ in 0..2 {
        fleet.refresh().await;
        assert_eq!(statuses(&fleet), [("camel".to_owned(), Status::Working)]);
    }
    // The browser may know the way: its link stays.
    let link = fleet.view().bots.pop().unwrap().url;
    assert_eq!(link, Some(url.replace("127.0.0.1", "mini.invalid")));
}

#[tokio::test]
async fn a_host_that_is_gone_says_why_and_hides_no_other() {
    let (url, _server) = bot("made", "IMPLEMENTING").await;
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings {
        hosts: vec![host("gone", "amaru-bot")],
        ssh_command: ssh(dir.path()),
        ..amaru_bot(dir.path(), &json!([everywhere("camel", &url)]))
    };
    let fleet = Fleet::new(settings).unwrap();
    fleet.refresh().await;
    assert_eq!(statuses(&fleet), [("camel".to_owned(), Status::Working)]);
    let view = fleet.view();
    let gone = MachineView {
        host: Some("gone".into()),
        error: Some(
            "cannot list the bots (amaru-bot must know `list --json`): \
             ssh gone: connect to host gone: timed out"
                .into(),
        ),
    };
    assert!(view.ready);
    assert_eq!(view.machines.last(), Some(&gone));
}

/// An `amaru-bot` with the bot `camel`, which `run` starts at `url` by way of
/// the shell command `how`.
fn startable(dir: &Path, url: &str, how: &str) -> String {
    let here = dir.display();
    let off = json!([{ "name": "camel", "state": "stopped", "url": null, "image": null }]);
    let on = json!([everywhere("camel", url)]);
    let script = format!(
        "#!/bin/sh\ncase \"$1 $2\" in\n'list --json') \
         [ -f {here}/on ] && echo '{on}' || echo '{off}' ;;\n\
         'token camel') echo made ;;\n'run camel'|'restart camel') {how} ;;\n\
         'stop camel') [ -f {here}/stuck ] && {{ echo stuck >&2; exit 1; }}; rm {here}/on ;;\nesac\n"
    );
    executable(
        &dir.join("amaru-bot"),
        &script.replace("DIR", &here.to_string()),
    )
}

/// The bot once nothing is done with it any more.
async fn started(fleet: &Arc<Fleet>) -> BotView {
    for _ in 0..100 {
        let bot = fleet.view().bots.pop().unwrap();
        let busy = [Status::Starting, Status::Stopping, Status::Restarting];
        if !busy.contains(&bot.status) {
            return bot;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("it still starts");
}

/// A start of the bot `camel`.
fn start_of_camel(host: Option<&str>) -> Wanted {
    Wanted {
        name: "camel".into(),
        host: host.map(str::to_owned),
        ..Wanted::default()
    }
}

/// The settings with `command` as the `amaru-bot` of `name`, a host or this
/// machine.
fn on_machine(dir: &Path, name: Option<&str>, command: String) -> Settings {
    match name {
        None => Settings {
            amaru_bot: command,
            ..offline()
        },
        Some(name) => Settings {
            amaru_bot: String::new(),
            hosts: vec![host(name, &command)],
            ssh_command: ssh(dir),
            ..offline()
        },
    }
}

#[tokio::test]
async fn starts_a_stopped_bot_here_and_on_a_host() {
    let (url, _server) = bot("made", "IMPLEMENTING").await;
    for name in [None, Some("mini")] {
        let dir = tempfile::tempdir().unwrap();
        // It fails when it is run twice.
        let command = startable(
            dir.path(),
            &url,
            "sleep 0.2; mkdir DIR/once && touch DIR/on",
        );
        let settings = on_machine(dir.path(), name, command);
        let fleet = Fleet::new(settings).unwrap();
        fleet.refresh().await;
        assert_eq!(statuses(&fleet), [("camel".to_owned(), Status::Stopped)]);
        assert!(
            fleet
                .act(Action::Start, start_of_camel(Some("other")))
                .is_err()
        );
        fleet.act(Action::Start, start_of_camel(name)).unwrap();
        assert!(fleet.act(Action::Start, start_of_camel(name)).is_err());
        assert_eq!(statuses(&fleet), [("camel".to_owned(), Status::Starting)]);
        let camel = started(&fleet).await;
        assert_eq!((camel.status, camel.problem), (Status::Working, None));
        assert!(!camel.fresh);
        let again = fleet.act(Action::Start, start_of_camel(name)).unwrap_err();
        assert!(again.to_string().contains("runs already"));
    }
}

#[tokio::test]
async fn a_bot_that_does_not_start_says_why_and_can_be_started_again() {
    let (url, _server) = bot("made", "IMPLEMENTING").await;
    let dir = tempfile::tempdir().unwrap();
    let how = "[ -f DIR/ready ] && touch DIR/on || { echo 'no image for camel' >&2; exit 1; }";
    let settings = Settings {
        amaru_bot: startable(dir.path(), &url, how),
        ..offline()
    };
    let fleet = Fleet::new(settings).unwrap();
    fleet.refresh().await;
    fleet.act(Action::Start, start_of_camel(None)).unwrap();
    let camel = started(&fleet).await;
    assert_eq!(camel.status, Status::Stopped);
    assert!(camel.problem.unwrap().contains("no image for camel"));
    std::fs::write(dir.path().join("ready"), "").unwrap();
    fleet.act(Action::Start, start_of_camel(None)).unwrap();
    let camel = started(&fleet).await;
    assert_eq!((camel.status, camel.problem), (Status::Working, None));
}

#[tokio::test]
async fn pulls_the_image_only_when_asked_to() {
    let (url, _server) = bot("made", "IMPLEMENTING").await;
    for (pull, said) in [(false, "run camel\n"), (true, "run camel --pull\n")] {
        let dir = tempfile::tempdir().unwrap();
        let how = "echo \"$*\" > DIR/said; touch DIR/on";
        let command = startable(dir.path(), &url, how);
        let fleet = Fleet::new(on_machine(dir.path(), Some("mini"), command)).unwrap();
        fleet.refresh().await;
        fleet
            .act(
                Action::Start,
                Wanted {
                    pull,
                    ..start_of_camel(Some("mini"))
                },
            )
            .unwrap();
        assert_eq!(started(&fleet).await.status, Status::Working);
        let asked = std::fs::read_to_string(dir.path().join("said")).unwrap();
        assert_eq!(asked, said);
    }
}

/// Make a `startable` list its bot only while it runs.
fn unlisted_while_off(command: &str) {
    let text = std::fs::read_to_string(command).unwrap();
    let off = json!([{ "name": "camel", "state": "stopped", "url": null, "image": null }]);
    std::fs::write(command, text.replace(&off.to_string(), "[]")).unwrap();
}

#[tokio::test]
async fn a_new_bot_keeps_the_image_it_was_given() {
    let (url, _server) = bot("made", "IMPLEMENTING").await;
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str| dir.path().join(name);
    // It is listed only once it runs, and runs only when `ready` is there.
    let how = "echo \"$*\" > DIR/said; sleep 0.2; [ -f DIR/ready ] && touch DIR/on";
    let command = startable(dir.path(), &url, how);
    unlisted_while_off(&command);
    let settings = Settings {
        database: Some(file("auauah.db")),
        ..on_machine(dir.path(), Some("mini"), command)
    };
    let fleet = Fleet::new(settings.clone()).unwrap();
    fleet.refresh().await;
    let start = |wanted| fleet.act(Action::Start, wanted);
    assert!(start(start_of_camel(Some("mini"))).is_err());
    let new = |host| Wanted {
        image: Some("quay.io/me/camel:1".to_owned()),
        ..start_of_camel(host)
    };
    let image = new(None).image;
    assert!(start(new(None)).is_err());
    start(new(Some("mini"))).unwrap();
    // It failed, and is still there to try again.
    assert_eq!(started(&fleet).await.status, Status::Stopped);
    std::fs::write(file("ready"), "").unwrap();
    start(start_of_camel(Some("mini"))).unwrap();
    assert!(started(&fleet).await.fresh);
    let said = std::fs::read_to_string(file("said")).unwrap();
    assert!(said.contains("--image quay.io/me/camel:1"));
    // The image outlives Auauah.
    let fleet = Fleet::new(settings).unwrap();
    fleet.refresh().await;
    assert_eq!(fleet.view().bots.pop().unwrap().image, image);
}

#[tokio::test]
async fn stops_and_restarts_a_bot() {
    let (url, _server) = bot("made", "IMPLEMENTING").await;
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str| dir.path().join(name);
    std::fs::write(file("on"), "").unwrap();
    let how = "echo \"$*\" > DIR/said; sleep 0.2; touch DIR/on";
    let command = startable(dir.path(), &url, how);
    let fleet = Fleet::new(on_machine(dir.path(), Some("mini"), command)).unwrap();
    fleet.refresh().await;
    let act = |action| fleet.act(action, start_of_camel(Some("mini")));
    act(Action::Restart).unwrap();
    assert_eq!(fleet.view().bots[0].status, Status::Restarting);
    assert!(act(Action::Stop).is_err());
    assert_eq!(started(&fleet).await.status, Status::Working);
    let said = std::fs::read_to_string(file("said"));
    assert_eq!(said.unwrap(), "restart camel\n");
}

#[tokio::test]
async fn a_stop_that_fails_says_so_next_to_the_bot_that_still_runs() {
    let (url, _server) = bot("made", "IMPLEMENTING").await;
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str| dir.path().join(name);
    std::fs::write(file("on"), "").unwrap();
    let command = startable(dir.path(), &url, "touch DIR/on");
    let fleet = Fleet::new(on_machine(dir.path(), None, command)).unwrap();
    fleet.refresh().await;
    let act = |action| fleet.act(action, start_of_camel(None));
    act(Action::Restart).unwrap();
    assert_eq!(started(&fleet).await.status, Status::Working);
    std::fs::write(file("stuck"), "").unwrap();
    act(Action::Stop).unwrap();
    let camel = started(&fleet).await;
    assert_eq!(camel.status, Status::Working);
    assert!(camel.problem.unwrap().contains("stuck"));
    std::fs::remove_file(file("stuck")).unwrap();
    act(Action::Stop).unwrap();
    let camel = started(&fleet).await;
    // The person stopped it: that is no failure of the start before.
    assert_eq!((camel.status, camel.problem), (Status::Stopped, None));
    assert!(act(Action::Restart).is_err());
}

#[tokio::test]
async fn a_bot_that_stops_right_after_its_start_is_not_just_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings {
        amaru_bot: startable(dir.path(), "http://127.0.0.1:1", "true"),
        ..offline()
    };
    let fleet = Fleet::new(settings).unwrap();
    fleet.refresh().await;
    fleet.act(Action::Start, start_of_camel(None)).unwrap();
    let camel = started(&fleet).await;
    assert_eq!(camel.status, Status::Stopped);
    assert!(camel.problem.unwrap().contains("stopped again"));
}

/// The pull requests that a search of GitHub finds.
fn found(query: &str) -> Value {
    let pull = |number: u64, author: &str| {
        json!({
            "title": format!("P{number}"), "user": { "login": author },
            "html_url": format!("https://github.com/O/a/pull/{number}"),
            "updated_at": "2026-12-27T07:00:00Z",
        })
    };
    if query.contains("review-requested:@me") {
        json!({ "items": [pull(8, "bot"), pull(9, "ann")] })
    } else {
        json!({ "items": [pull(8, "me")] })
    }
}

fn unread() -> Value {
    let note = |reason: &str, kind: &str, number: u64| {
        json!({
            "reason": reason, "updated_at": "2026-12-27T07:00:00Z",
            "subject": {
                "title": "N", "type": kind, "latest_comment_url": null,
                "url": format!("https://api.github.com/repos/O/a/x/{number}"),
            },
            "repository": { "full_name": "O/a", "html_url": "https://github.com/O/a" },
        })
    };
    json!([
        note("mention", "Issue", 1),
        note("review_requested", "PullRequest", 9),
        note("subscribed", "Issue", 2),
    ])
}

/// A GitHub that knows one person; it refuses notifications when `refuse`.
async fn github(refuse: bool) -> GitHubSettings {
    let search = async |Query(query): Query<HashMap<String, String>>| Json(found(&query["q"]));
    let answer = if refuse {
        (StatusCode::FORBIDDEN, Json(json!({ "message": "no" })))
    } else {
        (StatusCode::OK, Json(unread()))
    };
    let app = Router::new()
        .route("/user", get(async || Json(json!({ "login": "me" }))))
        .route("/search/issues", get(search))
        .route("/notifications", get(async move || answer));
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
async fn github_leaves_out_the_reviews_a_bot_has() {
    let (url, _server) = bot("t", "BLOCKED").await;
    let settings = Settings {
        amaru_bot: String::new(),
        bots: vec![listed("a", &url, "t")],
        github: github(false).await,
        ..Settings::default()
    };
    let fleet = Fleet::new(settings).unwrap();
    fleet.refresh().await;
    fleet.refresh_github().await;
    let view = serde_json::to_value(fleet.view().github).unwrap();
    let urls = |list: &str| -> Vec<String> {
        let threads = view[list].as_array().unwrap().iter();
        threads.map(|t| t["url"].as_str().unwrap().into()).collect()
    };
    assert_eq!(
        (&view["login"], &view["errors"]),
        (&json!("me"), &json!([]))
    );
    assert_eq!(urls("reviews"), ["https://github.com/O/a/pull/9"]);
    assert_eq!(view["reviews_with_bots"], 1);
    assert_eq!(view["pulls"][0]["bot"], "a");
    assert_eq!(urls("messages"), ["https://github.com/O/a/issues/1"]);
    // The request to review 9 is in the reviews already.
    assert_eq!(urls("notifications"), ["https://github.com/O/a/issues/2"]);
}

#[tokio::test]
async fn a_token_without_notifications_still_shows_the_pull_requests() {
    let settings = Settings {
        amaru_bot: String::new(),
        github: github(true).await,
        ..Settings::default()
    };
    let fleet = Fleet::new(settings).unwrap();
    fleet.refresh_github().await;
    let view = serde_json::to_value(fleet.view().github).unwrap();
    assert_eq!(view["reviews"].as_array().unwrap().len(), 2);
    // Unknown, not none.
    assert_eq!(view["notifications"], Value::Null);
    let error = view["errors"][0].as_str().unwrap();
    assert!(error.contains("classic token"), "{error}");
}
