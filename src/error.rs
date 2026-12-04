use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use tracing::error;

use super::config::error::ConfigError;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Config(#[from] ConfigError),

    #[error("Database error: {0}")]
    Sqlx(#[from] sqlx::Error),

    #[error("Database migration error: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),

    #[error("Storage/I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Invalid response header: {0}")]
    InvalidHeader(#[from] axum::http::header::InvalidHeaderValue),

    #[error("Requested image was not found")]
    ImageNotFound,

    #[error("Missing multipart field: {0}")]
    MissingField(&'static str),

    #[error("Unsupported media type")]
    UnsupportedMedia,

    #[error("Invalid image")]
    InvalidImage,

    #[error("Image parse error: {0}")]
    ImageParse(#[from] img_parts::Error),

    #[error("Image exceeds the maximum dimensions")]
    ImageTooLarge,

    #[error("EXIF error: {0}")]
    Exif(#[from] exif::Error),

    #[error("Background task failed: {0}")]
    Task(String),

    #[error("Startup check failed: {0}")]
    Boot(String),

    #[error("Invalid multipart request: {0}")]
    Multipart(#[from] axum::extract::multipart::MultipartError),
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        error!("->> {:?}", self);

        let (status, client_message) = match self {
            Error::ImageNotFound => (StatusCode::NOT_FOUND, "IMAGE_NOT_FOUND"),
            Error::MissingField(_) => (StatusCode::BAD_REQUEST, "MISSING_FIELD"),
            Error::UnsupportedMedia => {
                (StatusCode::UNSUPPORTED_MEDIA_TYPE, "UNSUPPORTED_MEDIA_TYPE")
            }
            Error::InvalidImage => (StatusCode::BAD_REQUEST, "INVALID_IMAGE"),
            Error::ImageParse(_) => (StatusCode::BAD_REQUEST, "INVALID_IMAGE"),
            Error::ImageTooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "IMAGE_TOO_LARGE"),
            Error::Exif(_) => (StatusCode::BAD_REQUEST, "INVALID_IMAGE"),
            Error::Task(_) => (StatusCode::INTERNAL_SERVER_ERROR, "TASK_ERROR"),
            Error::Boot(_) => (StatusCode::INTERNAL_SERVER_ERROR, "BOOT_ERROR"),
            Error::Multipart(_) => (StatusCode::BAD_REQUEST, "UPLOAD_FILE_ERROR"),
            // Config errors usually mean the server failed to boot or read settings
            Error::Config(_) => (StatusCode::INTERNAL_SERVER_ERROR, "CONFIG_ERROR"),
            Error::Sqlx(_) => (StatusCode::INTERNAL_SERVER_ERROR, "DATABASE_ERROR"),
            Error::Migrate(_) => (StatusCode::INTERNAL_SERVER_ERROR, "DATABASE_ERROR"),
            Error::Io(_) => (StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR"),
            Error::InvalidHeader(_) => (StatusCode::INTERNAL_SERVER_ERROR, "INVALID_HEADER"),
        };

        (status, client_message).into_response()
    }
}
