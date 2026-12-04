use axum::extract::DefaultBodyLimit;
use axum::{
    Router, middleware,
    routing::{get, post},
};
use sqlx::SqlitePool;

pub mod fetch;
pub mod health;
pub mod upload;

use crate::auth::{ApiKey, require_api_key};
use fetch::fetch_handler;
use health::{healthz, readyz};
use upload::upload_handler;

/// Maximum accepted upload body size (25 MiB).
const MAX_UPLOAD_BYTES: usize = 25 * 1024 * 1024;

pub fn server_routes(db: SqlitePool, api_key: ApiKey) -> Router {
    let protected = Router::<SqlitePool>::new()
        .route(
            "/upload",
            post(upload_handler).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
        )
        .route("/images/{id}", get(fetch_handler))
        .route_layer(middleware::from_fn_with_state(api_key, require_api_key));

    Router::<SqlitePool>::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .merge(protected)
        .with_state(db)
}
