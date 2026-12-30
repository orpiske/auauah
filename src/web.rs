//! The page and the JSON API it reads.

use crate::{
    fleet::{Fleet, FleetView},
    triage::{Answer, Board, BoardView, Suggestion},
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{StatusCode, header},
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

/// `board` has the suggestions, when the settings list projects.
pub fn router(fleet: Arc<Fleet>, board: Option<Arc<Board>>) -> Router {
    let suggestions = Router::new()
        .route("/", get(suggestions))
        .route("/look", post(look))
        .route("/answers", post(answer).delete(undo))
        .route("/labels", post(apply))
        .route("/hidden", delete(show_again))
        .with_state(board);
    Router::new()
        .route("/", get(index))
        .route("/api/fleet", get(view))
        .nest("/api/triage", suggestions)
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
