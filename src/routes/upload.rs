use axum::response::IntoResponse;

pub async fn upload_handler() -> impl IntoResponse {
    "upload"
}