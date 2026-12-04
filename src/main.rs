use axum::Router;

use tracing::{info, warn};
use tracing_subscriber::fmt;

use crate::config::loader::load_config;
use crate::db::{DB_PATH, init_db};
use crate::error::Result;
use crate::routes::server_routes;
use crate::storage::prepare_storage;

mod auth;
mod config;
mod db;
mod error;
mod ingest;
mod routes;
mod storage;

#[tokio::main]
async fn main() -> Result<()> {
    // Initialize tracing subscriber with environment filter support.
    fmt()
        .with_target(false)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    // Load application configuration from the TOML file.
    let config = load_config()?;

    // BIND_ADDR overrides the TOML host/port; default to the configured value.
    let addr = std::env::var("BIND_ADDR")
        .unwrap_or_else(|_| format!("{}:{}", config.server.host, config.server.port));

    // Optional bearer-token auth. Unset means the API is open (warn loudly).
    let api_key = std::env::var("API_KEY").ok().filter(|key| !key.is_empty());

    if api_key.is_none() {
        warn!("API_KEY is not set; authentication is disabled");
    }

    // Build the pool, apply PRAGMAs, and run migrations before serving.
    let db = init_db(DB_PATH).await?;

    // Create storage dirs and verify the filesystem supports the write path.
    prepare_storage()?;

    info!("Starting LocalLens server on http://{addr}");

    let app = Router::new().merge(server_routes(db, api_key));

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}
