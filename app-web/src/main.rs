#[tokio::main]
async fn main() -> anyhow::Result<()> {
    app_web::run_server().await
}
