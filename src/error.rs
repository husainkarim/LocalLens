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

    #[error("Storage/I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Requested image was not found")]
    ImageNotFound,
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        error!("->> {:?}", self);

        let (status, client_message) = match self {
            Error::ImageNotFound => (StatusCode::NOT_FOUND, "IMAGE_NOT_FOUND"),
            // Config errors usually mean the server failed to boot or read settings
            Error::Config(_) => (StatusCode::INTERNAL_SERVER_ERROR, "CONFIG_ERROR"),
            Error::Sqlx(_) => (StatusCode::INTERNAL_SERVER_ERROR, "DATABASE_ERROR"),
            Error::Io(_) => (StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR"),
        };

        (status, client_message).into_response()
    }
}
