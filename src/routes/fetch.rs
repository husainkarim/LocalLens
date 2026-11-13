use axum::{extract::Query, response::IntoResponse};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct FetchParams {
    id: u32
}

pub async fn fetch(Query(params): Query<FetchParams>) -> impl IntoResponse {
    format!("fetch id={}", params.id)
}