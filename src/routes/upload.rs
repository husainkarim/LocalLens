use axum::response::IntoResponse;
use  tracing::info;

pub async fn upload_handler() -> impl IntoResponse {
    info!("upload request recived");
    "upload"
}