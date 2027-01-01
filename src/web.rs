//! The page and the JSON API it reads.

use crate::{
    fleet::{Action, Fleet, FleetView, Wanted},
    metrics::{Asked, Metrics, MetricsView, Period},
    safe::{Chosen, Safe, SafeView},
    triage::{Answer, Board, BoardView, Suggestion},
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{delete, get, post},
};
use rust_embed::RustEmbed;
use serde::Deserialize;
use std::sync::Arc;

/// The files of `web/dist`. Release builds embed them; debug builds read
/// them from disk.
#[derive(RustEmbed)]
#[folder = "web/dist"]
#[allow_missing = true]
struct Page;

const NOT_BUILT: &str = "<!doctype html><title>Auauah</title><h1>Auauah</h1>\
<p>The page was not built into this binary. Run <code>make web</code>, then build \
it again. The API at <code>/api/fleet</code> works.</p>";

/// `board` has the suggestions, when the settings list projects, and
/// `metrics` the person's numbers and `safe` what can be merged at once, unless
/// the settings turn GitHub off.
pub fn router(
    fleet: Arc<Fleet>,
    board: Option<Arc<Board>>,
    metrics: Option<Arc<Metrics>>,
    safe: Option<Arc<Safe>>,
) -> Router {
    let suggestions = Router::new()
        .route("/", get(suggestions))
        .route("/look", post(look))
        .route("/answers", post(answer).delete(undo))
        .route("/labels", post(apply))
        .route("/hidden", delete(show_again))
        .with_state(board);
    let metrics = Router::new()
        .route("/", get(numbers))
        .route("/report.md", get(report))
        .with_state(metrics);
    let safe = Router::new()
        .route("/", get(safe_ones))
        .route("/look", post(look_for_safe))
        .route("/batch", post(merge).delete(end))
        .with_state(safe);
    Router::new()
        .route("/", get(index))
        .route("/api/fleet", get(view))
        .route("/api/fleet/start", post(start))
        .route("/api/fleet/stop", post(stop_bot))
        .route("/api/fleet/restart", post(restart))
        .route("/api/fleet/token", get(token))
        .route("/open", get(open))
        .nest("/api/triage", suggestions)
        .nest("/api/metrics", metrics)
        .nest("/api/safe", safe)
        .route("/{*path}", get(file))
        .with_state(fleet)
}

type BoardState = State<Option<Arc<Board>>>;

/// Changes take JSON or DELETE: a browser sends neither from another site
/// without asking, and Auauah never agrees.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Look {
    again: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Said {
    repo: String,
    number: u64,
    answer: Answer,
}

/// The issue whose last answer the person takes back.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Taken {
    repo: String,
    number: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Agreed {
    repo: String,
    number: u64,
    suggestion: Suggestion,
}

async fn suggestions(State(board): BoardState) -> Result<Json<Option<BoardView>>, Failed> {
    Ok(Json(board.map(|b| b.view()).transpose()?))
}

async fn look(State(board): BoardState, Json(look): Json<Look>) -> StatusCode {
    let Some(board) = board else {
        return StatusCode::NOT_FOUND;
    };
    board.look(look.again);
    StatusCode::ACCEPTED
}

async fn answer(State(board): BoardState, Json(said): Json<Said>) -> Result<StatusCode, Failed> {
    let kept = board.map(|b| b.answer(&said.repo, said.number, said.answer));
    Ok(match kept.transpose()? {
        Some(true) => StatusCode::NO_CONTENT,
        _ => StatusCode::NOT_FOUND,
    })
}

async fn undo(State(board): BoardState, Json(it): Json<Taken>) -> Result<StatusCode, Failed> {
    board.map(|b| b.undo(&it.repo, it.number)).transpose()?;
    Ok(StatusCode::NO_CONTENT)
}

async fn apply(State(board): BoardState, Json(it): Json<Agreed>) -> Result<StatusCode, Failed> {
    let Some(board) = board else {
        return Ok(StatusCode::NOT_FOUND);
    };
    board.apply(&it.repo, it.number, it.suggestion).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn show_again(State(board): BoardState) -> Result<StatusCode, Failed> {
    board.map(|b| b.show_again()).transpose()?;
    Ok(StatusCode::NO_CONTENT)
}

type SafeState = State<Option<Arc<Safe>>>;

/// What the person agreed to merge.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    pulls: Vec<Chosen>,
}

/// Stop the merges that run, or forget those that are over.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct End {
    stop: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

async fn safe_ones(State(safe): SafeState) -> Json<Option<SafeView>> {
    Json(safe.map(|s| s.view()))
}

async fn look_for_safe(State(safe): SafeState, Json(Nothing {}): Json<Nothing>) -> StatusCode {
    let Some(safe) = safe else {
        return StatusCode::NOT_FOUND;
    };
    safe.look();
    StatusCode::ACCEPTED
}

async fn merge(State(safe): SafeState, Json(batch): Json<Batch>) -> Response {
    let Some(safe) = safe else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match safe.merge(&batch.pulls) {
        Ok(()) => StatusCode::ACCEPTED.into_response(),
        Err(e) => (StatusCode::CONFLICT, format!("{e:#}")).into_response(),
    }
}

async fn end(State(safe): SafeState, Json(end): Json<End>) -> StatusCode {
    let Some(safe) = safe else {
        return StatusCode::NOT_FOUND;
    };
    if end.stop {
        safe.stop();
    } else {
        safe.close();
    }
    StatusCode::NO_CONTENT
}

type MetricsState = State<Option<Arc<Metrics>>>;

async fn numbers(
    State(metrics): MetricsState,
    Query(asked): Query<Asked>,
) -> Result<Json<Option<MetricsView>>, Failed> {
    let Some(metrics) = metrics else {
        return Ok(Json(None));
    };
    Ok(Json(Some(metrics.view(&asked).await?)))
}

/// The report as a file.
async fn report(
    State(metrics): MetricsState,
    Query(asked): Query<Asked>,
) -> Result<Response, Failed> {
    let period = Period::asked(&asked)?.unwrap_or_else(Period::last_week);
    let report = match metrics {
        Some(metrics) => metrics.report(period).await?,
        None => None,
    };
    let Some(report) = report else {
        return Ok((StatusCode::NOT_FOUND, "GitHub was not read yet").into_response());
    };
    let name = format!("attachment; filename=\"auauah-{}.md\"", period.first);
    let headers = [
        (
            header::CONTENT_TYPE,
            "text/markdown; charset=utf-8".to_owned(),
        ),
        (header::CONTENT_DISPOSITION, name),
    ];
    Ok((headers, report.markdown()).into_response())
}

/// What went wrong, such as a full disk or a refusal by GitHub.
struct Failed(anyhow::Error);

impl From<anyhow::Error> for Failed {
    fn from(error: anyhow::Error) -> Self {
        Self(error)
    }
}

impl IntoResponse for Failed {
    fn into_response(self) -> Response {
        (StatusCode::INTERNAL_SERVER_ERROR, format!("{:#}", self.0)).into_response()
    }
}

async fn view(State(fleet): State<Arc<Fleet>>) -> Json<FleetView> {
    Json(fleet.view())
}

type FleetState = State<Arc<Fleet>>;

async fn start(State(fleet): FleetState, Json(wanted): Json<Wanted>) -> Response {
    act(&fleet, Action::Start, wanted)
}

async fn stop_bot(State(fleet): FleetState, Json(wanted): Json<Wanted>) -> Response {
    act(&fleet, Action::Stop, wanted)
}

async fn restart(State(fleet): FleetState, Json(wanted): Json<Wanted>) -> Response {
    act(&fleet, Action::Restart, wanted)
}

fn act(fleet: &Arc<Fleet>, action: Action, wanted: Wanted) -> Response {
    match fleet.act(action, wanted) {
        Ok(()) => StatusCode::ACCEPTED.into_response(),
        Err(e) => (StatusCode::CONFLICT, format!("{e:#}")).into_response(),
    }
}

/// A bot by its name over all the machines, such as `camel@macmini`, and a
/// page of it, such as `/tickets/7`.
#[derive(Deserialize)]
struct Named {
    bot: String,
    #[serde(default)]
    page: String,
}

/// The token as plain text. Another site cannot read it: Auauah allows none.
async fn token(State(fleet): FleetState, Query(it): Query<Named>) -> Result<Response, Failed> {
    let token = fleet.token(&it.bot).await?;
    Ok(([(header::CACHE_CONTROL, "no-store")], token).into_response())
}

/// Go to a page of a bot with the bot's token, which signs in there. The
/// token is read only on the click, and no list of the fleet has it.
async fn open(
    State(fleet): FleetState,
    Query(it): Query<Named>,
    headers: HeaderMap,
) -> Result<Response, Failed> {
    let here = headers.get(header::HOST).and_then(|h| h.to_str().ok());
    let url = fleet.open(&it.bot, &it.page, here).await?;
    let headers = [
        (header::LOCATION, url),
        (header::CACHE_CONTROL, "no-store".to_owned()),
    ];
    Ok((StatusCode::SEE_OTHER, headers).into_response())
}

async fn index() -> Response {
    Page::get("index.html").map_or_else(
        || Html(NOT_BUILT).into_response(),
        |f| ([(header::CACHE_CONTROL, "no-cache")], Html(f.data)).into_response(),
    )
}

async fn file(Path(path): Path<String>) -> Response {
    let Some(f) = Page::get(&path) else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    let kind = f.metadata.mimetype().to_owned();
    ([(header::CONTENT_TYPE, kind)], f.data).into_response()
}
