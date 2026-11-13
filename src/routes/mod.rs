use axum::{Router, routing::{get, get_service, post}};

pub mod upload;
pub mod fetch;

use fetch::fetch_handler;
use tower_http::services::ServeDir;
use upload::upload_handler;

pub fn server_routes() -> Router {
    Router::new()
        .route("/fetch", get(fetch_handler))
        .route("/upload", post(upload_handler))
}

pub fn server_static_routes() -> Router {
    Router::new().nest_service("/", get_service(ServeDir::new("./")))
}