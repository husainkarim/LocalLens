use anyhow::Result;

#[tokio::test]
async fn quick_dev() -> Result<()> {
    let hc = httpc_test::new_client("http://localhost:8080")?;
    
    hc.do_get("/images?id=2123121").await?.print().await?;
    hc.do_get("/images").await?.print().await?;
    hc.do_get("/upload").await?.print().await?;
    let content = "";
    hc.do_post("/upload", content).await?.print().await?;
    
    Ok(())
}