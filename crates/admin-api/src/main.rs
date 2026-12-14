//! 行政域服务独立部署入口：组装已抽到 `admin_api::build_router`，网关复用同一函数。

use admin_api::{build_router, Config};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let config = Config::from_env()?;
    let app = build_router(&config)?;
    let listener = tokio::net::TcpListener::bind(&config.bind).await?;
    tracing::info!(bind = %config.bind, audience = %config.audience, "drafftink-admin ready");
    axum::serve(listener, app).await?;
    Ok(())
}
