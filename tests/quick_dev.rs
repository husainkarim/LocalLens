use anyhow::Result;
use img_parts::{Bytes, png::PngChunk};
use reqwest::multipart;

/// Smoke test against a running dev server (see `make dev_run`).
#[tokio::test]
async fn quick_dev() -> Result<()> {
    let base = std::env::var("LOCALLENS_URL").unwrap_or_else(|_| "http://localhost:8080".into());
    let client = reqwest::Client::new();

    let health = client.get(format!("{base}/healthz")).send().await?;
    println!("health: {}", health.status());

    let form = multipart::Form::new().text("img_name", "tiny.png").part(
        "img_file",
        multipart::Part::bytes(tiny_png())
            .file_name("tiny.png")
            .mime_str("image/png")?,
    );

    let response = client
        .post(format!("{base}/upload"))
        .multipart(form)
        .send()
        .await?;

    println!("upload: {} {}", response.status(), response.text().await?);

    Ok(())
}

/// Builds a minimal, self-contained 1x1 PNG upload fixture.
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
