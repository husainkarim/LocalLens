use std::path::Path;
use std::time::Duration;

use sqlx::sqlite::{
    SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous,
};
use sqlx::SqlitePool;
use tracing::info;

use crate::error::Result;

/// Path to the SQLite database file, relative to the working directory.
pub const DB_PATH: &str = "data/db/local.db";

/// Builds the connection pool and applies the schema migrations.
///
/// PRAGMAs are set on [`SqliteConnectOptions`] so every pooled connection
/// inherits them; a migration only runs once and would not configure new
/// connections.
pub async fn init_db(path: &str) -> Result<SqlitePool> {
    if let Some(parent) = Path::new(path).parent() {
        std::fs::create_dir_all(parent)?;
    }

    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(Duration::from_secs(5))
        .foreign_keys(true);

    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await?;

    sqlx::migrate!("./migrations").run(&pool).await?;

    info!("Database ready at {path}");

    Ok(pool)
}
