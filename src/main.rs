use axum::Router;

use tracing::info;
use tracing_subscriber::fmt;

use crate::config::loader::load_config;
use crate::db::{init_db, DB_PATH};
use crate::error::Result;
use crate::routes::server_routes;
use crate::storage::prepare_storage;

mod config;
mod db;
mod routes;
mod error;
mod ingest;
mod storage;

#[tokio::main]
async fn main() -> Result<()> {
    // Initialize tracing subscriber with environment filter support
    fmt()
        .with_target(false) // Hides module path clutter
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()), // Defaults to 'info' level logs
        )
        .init();
    
    // Load application configuration from the TOML file.
    let config = load_config().expect("Error in reading the cofig.toml!");

    let addr = format!("{}:{}", config.server.host, config.server.port);

    // Build the pool, apply PRAGMAs, and run migrations before serving.
    let db = init_db(DB_PATH).await?;

    // Create storage dirs and verify the filesystem supports the write path.
    prepare_storage()?;

    info!("Starting LocalLens server on http://{addr}");
    
    // Build the application router with a single route.
    let app = Router::new().merge(server_routes(db));

    // Bind the TCP listener to the configured address and start the server.
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();

    // Start the Axum HTTP server.
    axum::serve(listener, app).await.unwrap();

    Ok(())
}