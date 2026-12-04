use axum::extract::DefaultBodyLimit;
use axum::{
    routing::{get, post},
    Router,
};
use sqlx::SqlitePool;

pub mod fetch;
pub mod upload;

use fetch::fetch_handler;
use upload::upload_handler;

/// Maximum accepted upload body size (25 MiB).
const MAX_UPLOAD_BYTES: usize = 25 * 1024 * 1024;

pub fn server_routes(db: SqlitePool) -> Router {
    Router::new()
        .route("/images/{id}", get(fetch_handler))
        .route(
            "/upload",
            post(upload_handler).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
        )
        .with_state(db)
}
