use axum::routing::post;
use axum::{
    routing::get,
    Router,
};

use crate::config::loader::load_config;
use crate::routes::{fetch::fetch, upload::upload};

mod config;
mod routes;

#[tokio::main]
async fn main() {
    // Load application configuration from the TOML file.
    let config = load_config().expect("Error in reading the cofig.toml!");

    let addr = format!("{}:{}", config.server.host, config.server.port);
    println!("{}", addr);

    // Build the application router with a single route.
    let app = Router::new()
        .route("/fetch", get(fetch))
        .route("/upload", post(upload));

    // Bind the TCP listener to the configured address and start the server.
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();

    // Start the Axum HTTP server.
    axum::serve(listener, app).await.unwrap();
}