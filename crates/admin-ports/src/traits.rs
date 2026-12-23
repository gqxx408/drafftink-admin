//! 行政域存储端口。所有方法强制 school_id，未匹配一律返回 NotFound / Forbidden。
//! core 只依赖这些 trait，不认识 SQLite。

use async_trait::async_trait;

use drafftink_contracts::EventEnvelope;

use crate::{
    AdminResult, AssetRecord, AttendanceQuery, AttendanceRecord, AuditEntry, GradeQuery,
    GradeRecord, OutboxEntry, ReviewApproval, TimetableEntry, TimetableQuery,
};

#[async_trait]
pub trait TimetableRepo: Send + Sync {
    async fn put(&self, entry: &TimetableEntry) -> AdminResult<()>;
    async fn list(&self, query: &TimetableQuery) -> AdminResult<Vec<TimetableEntry>>;
    async fn get(&self, school_id: &str, entry_id: &str) -> AdminResult<Option<TimetableEntry>>;
    async fn class_version(&self, school_id: &str, class_id: &str) -> AdminResult<u64>;
}

#[async_trait]
pub trait AttendanceRepo: Send + Sync {
    async fn put(&self, record: &AttendanceRecord) -> AdminResult<()>;
    async fn list(&self, query: &AttendanceQuery) -> AdminResult<Vec<AttendanceRecord>>;
    async fn get(&self, school_id: &str, record_id: &str) -> AdminResult<Option<AttendanceRecord>>;
}

#[async_trait]
pub trait GradeRepo: Send + Sync {
    async fn put(&self, record: &GradeRecord) -> AdminResult<()>;
    async fn list(&self, query: &GradeQuery) -> AdminResult<Vec<GradeRecord>>;
    async fn get(&self, school_id: &str, record_id: &str) -> AdminResult<Option<GradeRecord>>;
}

#[async_trait]
pub trait AssetRepo: Send + Sync {
    async fn put(&self, record: &AssetRecord) -> AdminResult<()>;
    async fn list(&self, school_id: &str) -> AdminResult<Vec<AssetRecord>>;
    async fn get(&self, school_id: &str, asset_id: &str) -> AdminResult<Option<AssetRecord>>;
}

#[async_trait]
pub trait AuditRepo: Send + Sync {
    async fn append(&self, entry: &AuditEntry) -> AdminResult<()>;
    async fn list(&self, school_id: &str, after: Option<&str>) -> AdminResult<Vec<AuditEntry>>;
}

#[async_trait]
pub trait ReviewRepo: Send + Sync {
    async fn propose(&self, review: &ReviewApproval) -> AdminResult<()>;
    async fn approve(
        &self,
        school_id: &str,
        operation_id: &str,
        approver_id: &str,
    ) -> AdminResult<ReviewApproval>;
    /// 驳回复核：只有 proposed 可驳回；驳回人由审计日志记录，不占 approver_id。
    async fn reject(
        &self,
        school_id: &str,
        operation_id: &str,
        rejecter_id: &str,
    ) -> AdminResult<ReviewApproval>;
    async fn get(&self, school_id: &str, operation_id: &str)
        -> AdminResult<Option<ReviewApproval>>;
}

/// 事件 outbox 仓储。append 幂等（按 event_id 去重），投递只更新 delivered_at。
#[async_trait]
pub trait OutboxRepo: Send + Sync {
    /// 追加事件；同 event_id 已存在时不覆盖、返回 false（幂等）。
    async fn append(&self, entry: &OutboxEntry) -> AdminResult<bool>;
    /// 列出待投递事件（按 occurred_at 升序）；school_id 强制过滤。
    async fn list_pending(&self, school_id: &str, limit: usize) -> AdminResult<Vec<OutboxEntry>>;
    /// 按 event_id 取单条；school_id 强制过滤。
    async fn get(&self, school_id: &str, event_id: &str) -> AdminResult<Option<OutboxEntry>>;
    /// 标记已投递；school_id 不匹配返回 NotFound。
    async fn mark_delivered(
        &self,
        school_id: &str,
        event_id: &str,
        delivered_at: chrono::DateTime<chrono::Utc>,
    ) -> AdminResult<()>;
}

/// 一次原子提交的业务动作。core 只描述意图，SQL 由存储层在单事务内执行。
#[derive(Clone, Debug)]
pub enum AtomicWrite {
    TimetablePut(TimetableEntry),
    AttendancePut(AttendanceRecord),
    GradePut(GradeRecord),
    AssetPut(AssetRecord),
    ReviewPropose(ReviewApproval),
    /// 携带预期的新状态，存储层用 WHERE state='proposed' 做乐观并发校验。
    ReviewApprove {
        school_id: String,
        operation_id: String,
        approver_id: String,
        expected_after: ReviewApproval,
    },
    ReviewReject {
        school_id: String,
        operation_id: String,
        rejecter_id: String,
        expected_after: ReviewApproval,
    },
}

/// 原子提交端口：业务写 + 审计追加 + outbox 事件在同一 SQLite 事务内完成。
/// 任一步失败全部回滚，杜绝「业务已改但无审计 / 无事件」的中间态。
#[async_trait]
pub trait AtomicCommit: Send + Sync {
    async fn commit(
        &self,
        write: AtomicWrite,
        audit: &AuditEntry,
        event: Option<&EventEnvelope>,
    ) -> AdminResult<()>;
}

/// 行政域存储聚合。组装层提供唯一实现，core 通过它访问全部仓储。
pub trait AdminStore: Send + Sync {
    fn atomic(&self) -> &dyn AtomicCommit;
    fn timetables(&self) -> &dyn TimetableRepo;
    fn attendance(&self) -> &dyn AttendanceRepo;
    fn grades(&self) -> &dyn GradeRepo;
    fn assets(&self) -> &dyn AssetRepo;
    fn audit(&self) -> &dyn AuditRepo;
    fn reviews(&self) -> &dyn ReviewRepo;
    fn outbox(&self) -> &dyn OutboxRepo;
}
