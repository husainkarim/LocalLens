use axum::{extract::Query, response::IntoResponse};
use serde::Deserialize;
use tracing::info;

#[derive(Debug, Deserialize)]
pub struct FetchParams {
    id: u32
}

pub async fn fetch_handler(Query(params): Query<FetchParams>) -> impl IntoResponse {
    info!("fetch request recived");
    format!("fetch id={}", params.id)
}