use std::path::Path as FsPath;

use axum::{
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use sqlx::SqlitePool;
use tokio::fs::File;
use tokio_util::io::ReaderStream;
use tracing::info;

use crate::error::{Error, Result};
use crate::storage::{STORE_DIR, store_path};

/// RFC 5987 `attr-char` set: everything except unreserved and a few symbols.
const DISPOSITION_ATTR_CHAR: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'!')
    .remove(b'#')
    .remove(b'$')
    .remove(b'&')
    .remove(b'+')
    .remove(b'-')
    .remove(b'.')
    .remove(b'^')
    .remove(b'_')
    .remove(b'`')
    .remove(b'|')
    .remove(b'~');

pub async fn fetch_handler(
    State(db): State<SqlitePool>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response> {
    info!("fetch request received for {id}");

    let row = sqlx::query_as::<_, (String, String, String, i64)>(
        "SELECT i.hash, i.original_name, i.mime_type, b.size_bytes
         FROM images i
         JOIN blobs b ON b.hash = i.hash
         WHERE i.id = ?",
    )
    .bind(&id)
    .fetch_optional(&db)
    .await?
    .ok_or(Error::ImageNotFound)?;

    let (hash, original_name, mime_type, size_bytes) = row;
    let etag = format!("\"{hash}\"");

    if etag_matches(&headers, &etag) {
        return Ok((StatusCode::NOT_MODIFIED, [(header::ETAG, etag)]).into_response());
    }

    let blob_path = store_path(FsPath::new(STORE_DIR), &hash);
    let file = match File::open(&blob_path).await {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(Error::ImageNotFound);
        }
        Err(err) => return Err(err.into()),
    };

    let body = Body::from_stream(ReaderStream::new(file));
    let disposition = format!(
        "inline; filename*=UTF-8''{}",
        utf8_percent_encode(&original_name, DISPOSITION_ATTR_CHAR)
    );

    let mut response = Response::new(body);
    let response_headers = response.headers_mut();
    response_headers.insert(header::ETAG, HeaderValue::from_str(&etag)?);
    response_headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=31536000, immutable"),
    );
    response_headers.insert(header::CONTENT_TYPE, HeaderValue::from_str(&mime_type)?);
    response_headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&disposition)?,
    );
    response_headers.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&size_bytes.to_string())?,
    );

    Ok(response)
}

fn etag_matches(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .map(|value| {
            value.split(',').any(|candidate| {
                let candidate = candidate.trim();
                candidate == "*" || candidate == etag || candidate.strip_prefix("W/") == Some(etag)
            })
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_strong_weak_and_wildcard_etags() {
        let etag = "\"abc\"";
        for value in ["\"abc\"", "W/\"abc\"", "\"x\", W/\"abc\"", "*"] {
            let mut headers = HeaderMap::new();
            headers.insert(header::IF_NONE_MATCH, HeaderValue::from_str(value).unwrap());
            assert!(etag_matches(&headers, etag), "{value} should match");
        }

        let mut headers = HeaderMap::new();
        headers.insert(header::IF_NONE_MATCH, HeaderValue::from_static("\"other\""));
        assert!(!etag_matches(&headers, etag));
    }

    #[test]
    fn percent_encodes_disposition_filename() {
        let encoded = utf8_percent_encode("my photo é.jpg", DISPOSITION_ATTR_CHAR).to_string();
        assert_eq!(encoded, "my%20photo%20%C3%A9.jpg");
    }
}
