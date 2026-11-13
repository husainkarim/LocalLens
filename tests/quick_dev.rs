use anyhow::Result;

#[tokio::test]
async fn quick_dev() -> Result<()> {
    let hc = httpc_test::new_client("http://localhost:8080")?;
    
    hc.do_get("/fetch?id=2123121").await?.print().await?;
    hc.do_post("/upload", "content").await?.print().await?;
    
    Ok(())
}