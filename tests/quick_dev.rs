use anyhow::Result;
use reqwest::multipart;
use tokio::fs;

#[tokio::test]
async fn quick_dev() -> Result<()> {
    let hc = httpc_test::new_client("http://localhost:8080")?;

    // Test image retrieval.
    hc.do_get("/images/2123121")
        .await?
        .print()
        .await?;

    // Read image from filesystem.
    let image = fs::read("/home/halabbood/Pictures/profile.png").await?;

    // Build multipart form.
    let form = multipart::Form::new()
        .text("img_name", "profile.png")
        .part(
            "img_file",
            multipart::Part::bytes(image)
                .file_name("profile.png")
                .mime_str("image/png")?,
        );

    hc.do_post("/upload", "")
        .await?
        .print()
        .await?;

    // Send multipart upload request.
    let client = reqwest::Client::new();

    let response = client
        .post("http://localhost:8080/upload")
        .multipart(form)
        .send()
        .await?;

    println!("Upload status: {}", response.status());
    println!("Upload response: {}", response.text().await?);

    Ok(())
}