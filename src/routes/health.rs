use axum::{extract::State, http::StatusCode, response::IntoResponse};
use sqlx::SqlitePool;

use crate::error::Result;
use crate::storage;

/// Liveness probe: the process is up and serving requests.
pub async fn healthz() -> &'static str {
    "ok"
}

/// Readiness probe: the database is reachable and storage is writable.
pub async fn readyz(State(db): State<SqlitePool>) -> Result<impl IntoResponse> {
    let db_ready = sqlx::query("SELECT 1").execute(&db).await.is_ok();

    let store_ready = tokio::task::spawn_blocking(storage::probe_writable)
        .await
        .map(|result| result.is_ok())
        .unwrap_or(false);

    if db_ready && store_ready {
        Ok(StatusCode::OK)
    } else {
        Ok(StatusCode::SERVICE_UNAVAILABLE)
    }
}
