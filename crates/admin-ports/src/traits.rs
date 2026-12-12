//! 行政域存储端口。所有方法强制 school_id，未匹配一律返回 NotFound / Forbidden。
//! core 只依赖这些 trait，不认识 SQLite。

use async_trait::async_trait;

use crate::{
    AdminResult, AssetRecord, AttendanceQuery, AttendanceRecord, AuditEntry, GradeQuery,
    GradeRecord, ReviewApproval, TimetableEntry, TimetableQuery,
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
}

#[async_trait]
pub trait GradeRepo: Send + Sync {
    async fn put(&self, record: &GradeRecord) -> AdminResult<()>;
    async fn list(&self, query: &GradeQuery) -> AdminResult<Vec<GradeRecord>>;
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
    async fn get(&self, school_id: &str, operation_id: &str)
        -> AdminResult<Option<ReviewApproval>>;
}

/// 行政域存储聚合。组装层提供唯一实现，core 通过它访问全部仓储。
pub trait AdminStore: Send + Sync {
    fn timetables(&self) -> &dyn TimetableRepo;
    fn attendance(&self) -> &dyn AttendanceRepo;
    fn grades(&self) -> &dyn GradeRepo;
    fn assets(&self) -> &dyn AssetRepo;
    fn audit(&self) -> &dyn AuditRepo;
    fn reviews(&self) -> &dyn ReviewRepo;
}
