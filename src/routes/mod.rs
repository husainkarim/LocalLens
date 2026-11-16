use axum::{Router, routing::{get, post}};

pub mod upload;
pub mod fetch;

use fetch::fetch_handler;
use upload::upload_handler;

pub fn server_routes() -> Router {
    Router::new()
        .route("/images", get(fetch_handler))
        .route("/upload", post(upload_handler))
}
