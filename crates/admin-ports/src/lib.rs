//! admin-ports：行政域零 I/O 端口层。
//!
//! DTO / trait / 稳定错误码在此收敛；复用 drafftink-contracts 的 Actor、Scope、
//! EventKind，不自造 wire 结构。所有写操作都带 school_id，由 Repo 强制过滤。

use chrono::{DateTime, Utc};
use thiserror::Error;

pub mod dto;
pub mod traits;

pub use dto::*;
pub use traits::*;

/// 行政域稳定错误码。只增不改，程序按 code 分支。
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum AdminError {
    #[error("E_ADMIN_INVALID_ARGUMENT")]
    InvalidArgument,
    #[error("E_ADMIN_UNAUTHORIZED")]
    Unauthorized,
    #[error("E_ADMIN_FORBIDDEN")]
    Forbidden,
    #[error("E_ADMIN_NOT_FOUND")]
    NotFound,
    #[error("E_ADMIN_CONFLICT")]
    Conflict,
    #[error("E_ADMIN_STORAGE")]
    Storage,
    #[error("E_ADMIN_INTERNAL")]
    Internal,
}

impl AdminError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidArgument => "E_ADMIN_INVALID_ARGUMENT",
            Self::Unauthorized => "E_ADMIN_UNAUTHORIZED",
            Self::Forbidden => "E_ADMIN_FORBIDDEN",
            Self::NotFound => "E_ADMIN_NOT_FOUND",
            Self::Conflict => "E_ADMIN_CONFLICT",
            Self::Storage => "E_ADMIN_STORAGE",
            Self::Internal => "E_ADMIN_INTERNAL",
        }
    }
}

pub type AdminResult<T> = Result<T, AdminError>;

/// 事件发布端口：core 只依赖此 trait，具体总线由组装层注入。
#[async_trait::async_trait]
pub trait EventPublisher: Send + Sync {
    async fn publish(&self, event: drafftink_contracts::EventEnvelope) -> AdminResult<()>;
}

/// 时钟端口：core 不直接取系统时间，便于用假时钟做确定性测试。
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}
