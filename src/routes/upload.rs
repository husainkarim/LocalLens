use axum::extract::Multipart;
use axum::response::IntoResponse;
use tracing::info;

struct UploadPayload {
    img_name: String,
    img_file: Multipart,
}

pub async fn upload_handler() -> impl IntoResponse {
    info!("upload request recived");
    "upload"
}
