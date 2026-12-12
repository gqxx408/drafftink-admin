//! 行政域服务入口：Rust + axum + Tokio + 静态网页控制面板。
//! 环境变量：ADMIN_BIND / ADMIN_DB_PATH / ID_KEY_DIR / ID_ISSUER。
//! 注意：drafftink-id 的 ID_ALLOWED_AUDIENCES 必须包含 admin。

use std::sync::Arc;

use admin_api::{router, AppState, Config};
use admin_core::AdminService;
use admin_ports::{AdminError, EventPublisher, SystemClock};
use admin_storage::SqliteStore;
use drafftink_contracts::EventEnvelope;
use drafftink_id::{KeyRing, TokenService};
use tracing_subscriber::EnvFilter;

/// 简单事件转发器：MVP 只记录 topic，不接外部总线。
struct LoggingEvents;

#[async_trait::async_trait]
impl EventPublisher for LoggingEvents {
    async fn publish(&self, event: EventEnvelope) -> Result<(), AdminError> {
        tracing::info!(topic = event.topic(), event_id = %event.event_id, "admin event");
        Ok(())
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let config = Config::from_env()?;
    let store = Arc::new(SqliteStore::open(&config.db_path).map_err(|e| e.to_string())?);
    let keys = Arc::new(KeyRing::open(&config.key_dir).map_err(|e| e.to_string())?);
    let tokens = Arc::new(TokenService::new(
        keys,
        config.issuer.clone(),
        900,
        3600,
        vec![config.audience.clone()],
    ));
    let service = Arc::new(AdminService::new(
        store,
        Arc::new(LoggingEvents),
        Arc::new(SystemClock),
    ));
    let state = AppState::new(service, tokens, config.audience.clone());

    let listener = tokio::net::TcpListener::bind(&config.bind).await?;
    tracing::info!(bind = %config.bind, audience = %config.audience, "drafftink-admin ready");
    axum::serve(listener, router(state)).await?;
    Ok(())
}
