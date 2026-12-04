use anyhow::{Result, bail};
use img_parts::{Bytes, png::PngChunk};
use reqwest::{
    Client, RequestBuilder, StatusCode,
    header::{
        CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE, ETAG, IF_NONE_MATCH,
    },
    multipart,
};

/// End-to-end tester against a running dev server (see `make dev_run`).
///
/// Exercises health, upload, fetch, conditional fetch, and not-found in a
/// single run, printing the status/headers/body of every request.
///
/// Set `LOCALLENS_URL` to target a non-default instance and `API_KEY` when
/// auth is enabled.
#[tokio::test]
async fn quick_dev() -> Result<()> {
    let base = std::env::var("LOCALLENS_URL").unwrap_or_else(|_| "http://localhost:8080".into());
    let api_key = std::env::var("API_KEY").ok().filter(|key| !key.is_empty());
    let client = Client::new();
    let png = tiny_png();

    // Liveness.
    let health = exec("GET /healthz", client.get(format!("{base}/healthz"))).await?;
    assert_eq!(health.status, StatusCode::OK);

    // Upload.
    let form = multipart::Form::new()
        .text("img_name", "quick-test.png")
        .part(
            "img_file",
            multipart::Part::bytes(png.clone())
                .file_name("quick-test.png")
                .mime_str("image/png")?,
        );

    let upload = exec(
        "POST /upload",
        with_auth(
            client.post(format!("{base}/upload")).multipart(form),
            &api_key,
        ),
    )
    .await?;

    if !matches!(upload.status, StatusCode::CREATED | StatusCode::OK) {
        bail!("upload failed: {}", upload.status);
    }

    let payload: serde_json::Value = serde_json::from_slice(&upload.body)?;
    let id = payload["id"]
        .as_str()
        .expect("upload response is missing id");
    let hash = payload["hash"]
        .as_str()
        .expect("upload response is missing hash");

    // Fetch.
    let fetched = exec(
        "GET /images/{id}",
        with_auth(client.get(format!("{base}/images/{id}")), &api_key),
    )
    .await?;

    assert_eq!(fetched.status, StatusCode::OK);
    let etag = format!("\"{hash}\"");
    assert_eq!(header(&fetched, ETAG), etag);
    assert_eq!(
        header(&fetched, CACHE_CONTROL),
        "public, max-age=31536000, immutable"
    );
    assert_eq!(header(&fetched, CONTENT_TYPE), "image/png");
    assert_eq!(
        fetched.body.as_ref(),
        png.as_slice(),
        "body must match canonical bytes"
    );

    // Conditional fetch.
    let not_modified = exec(
        "GET /images/{id} (If-None-Match)",
        with_auth(
            client
                .get(format!("{base}/images/{id}"))
                .header(IF_NONE_MATCH, &etag),
            &api_key,
        ),
    )
    .await?;

    assert_eq!(not_modified.status, StatusCode::NOT_MODIFIED);
    assert!(not_modified.body.is_empty(), "304 must have no body");

    // Unknown id.
    let missing = exec(
        "GET /images/{unknown}",
        with_auth(
            client.get(format!(
                "{base}/images/00000000-0000-0000-0000-000000000000"
            )),
            &api_key,
        ),
    )
    .await?;

    assert_eq!(missing.status, StatusCode::NOT_FOUND);

    Ok(())
}

struct Reported {
    status: StatusCode,
    headers: reqwest::header::HeaderMap,
    body: Bytes,
}

impl Reported {
    fn print(&self, label: &str) {
        println!("=== {label} ===");
        println!("status: {}", self.status);

        for name in [
            ETAG,
            CACHE_CONTROL,
            CONTENT_TYPE,
            CONTENT_DISPOSITION,
            CONTENT_LENGTH,
        ] {
            if let Some(value) = self.headers.get(&name) {
                println!(
                    "{}: {}",
                    name.as_str(),
                    value.to_str().unwrap_or("<binary>")
                );
            }
        }

        match std::str::from_utf8(&self.body) {
            Ok(text) => println!("body: {text}"),
            Err(_) => println!("body: {} bytes (binary)", self.body.len()),
        }
        println!();
    }
}

async fn exec(label: &str, request: RequestBuilder) -> Result<Reported> {
    let response = request.send().await?;
    let reported = Reported {
        status: response.status(),
        headers: response.headers().clone(),
        body: response.bytes().await?,
    };
    reported.print(label);
    Ok(reported)
}

fn header(response: &Reported, name: reqwest::header::HeaderName) -> &str {
    response
        .headers
        .get(&name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

fn with_auth(request: RequestBuilder, api_key: &Option<String>) -> RequestBuilder {
    match api_key {
        Some(key) => request.bearer_auth(key),
        None => request,
    }
}

/// Minimal, self-contained 1x1 PNG fixture.
fn tiny_png() -> Vec<u8> {
    let mut png = vec![0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
    png.extend(chunk(
        *b"IHDR",
        b"\x00\x00\x00\x01\x00\x00\x00\x01\x08\x06\x00\x00\x00",
    ));
    png.extend(chunk(*b"IDAT", b"pixeldata"));
    png.extend(chunk(*b"IEND", b""));
    png
}

fn chunk(kind: [u8; 4], contents: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    PngChunk::new(kind, Bytes::copy_from_slice(contents))
        .encoder()
        .write_to(&mut out)
        .unwrap();
    out
}
