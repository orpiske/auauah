//! The page and the JSON API it reads.

use crate::fleet::{Fleet, FleetView};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use rust_embed::RustEmbed;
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

pub fn router(fleet: Arc<Fleet>) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/api/fleet", get(view))
        .route("/{*path}", get(file))
        .with_state(fleet)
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
