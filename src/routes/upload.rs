use axum::{
    Json,
    extract::{Multipart, State},
    http::{StatusCode, header},
    response::IntoResponse,
};
use chrono::Utc;
use serde::Serialize;
use sqlx::SqlitePool;
use tracing::info;
use uuid::Uuid;

use crate::error::{Error, Result};
use crate::ingest;
use crate::storage;

#[derive(Debug, Serialize)]
struct UploadResponse {
    id: String,
    hash: String,
    deduplicated: bool,
}

pub async fn upload_handler(
    State(db): State<SqlitePool>,
    mut multipart: Multipart,
) -> Result<impl IntoResponse> {
    info!("upload request received");

    let mut img_name: Option<String> = None;
    let mut img_file: Option<Vec<u8>> = None;

    while let Some(field) = multipart.next_field().await? {
        match field.name() {
            Some("img_name") => {
                img_name = Some(field.text().await?);
            }
            Some("img_file") => {
                img_file = Some(field.bytes().await?.to_vec());
            }
            _ => {}
        }
    }

    let img_name = sanitize_filename(&img_name.ok_or(Error::MissingField("img_name"))?);
    let raw = img_file.ok_or(Error::MissingField("img_file"))?;

    // All parsing, stripping, hashing, and disk I/O run off the async runtime.
    let prepared = tokio::task::spawn_blocking(move || {
        let prepared = ingest::process(raw)?;
        storage::write_and_claim(&prepared.hash, &prepared.canonical)?;
        Ok::<_, Error>(prepared)
    })
    .await
    .map_err(|err| Error::Task(err.to_string()))??;

    let id = Uuid::new_v4().to_string();
    let now = Utc::now().timestamp_millis();

    let mut tx = db.begin().await?;

    let blob_insert =
        sqlx::query("INSERT OR IGNORE INTO blobs (hash, size_bytes, created_at) VALUES (?, ?, ?)")
            .bind(&prepared.hash)
            .bind(prepared.size_bytes as i64)
            .bind(now)
            .execute(&mut *tx)
            .await?;

    sqlx::query(
        "INSERT INTO images (id, hash, original_name, mime_type, width, height, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&prepared.hash)
    .bind(&img_name)
    .bind(prepared.mime_type)
    .bind(prepared.width as i64)
    .bind(prepared.height as i64)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    let deduplicated = blob_insert.rows_affected() == 0;
    let status = if deduplicated {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };

    info!(
        "stored image {id} hash={} deduplicated={deduplicated}",
        prepared.hash
    );

    let etag = format!("\"{}\"", prepared.hash);
    let body = UploadResponse {
        id,
        hash: prepared.hash,
        deduplicated,
    };

    Ok((status, [(header::ETAG, etag)], Json(body)))
}

/// Removes characters that could break headers or escape the storage root,
/// then bounds the length to 255 characters.
fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !matches!(c, '"' | '\r' | '\n' | '/' | '\\') && !c.is_control())
        .collect();

    let truncated: String = cleaned.trim().chars().take(255).collect();

    if truncated.is_empty() {
        "image".to_string()
    } else {
        truncated
    }
}

#[cfg(test)]
mod tests {
    use super::sanitize_filename;

    #[test]
    fn strips_header_and_path_injection() {
        assert_eq!(
            sanitize_filename("foo\"\r\nSet-Cookie: x=y.jpg"),
            "fooSet-Cookie: x=y.jpg"
        );
        assert_eq!(sanitize_filename("../../etc/passwd"), "....etcpasswd");
        assert_eq!(sanitize_filename("   "), "image");
    }

    #[test]
    fn truncates_to_255_chars() {
        assert_eq!(sanitize_filename(&"a".repeat(300)).chars().count(), 255);
    }
}
