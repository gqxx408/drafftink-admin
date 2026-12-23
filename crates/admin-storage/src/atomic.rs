//! 原子提交：业务写 + 审计追加 + outbox 事件在同一 SQLite IMMEDIATE 事务内完成。
//! 任一步失败自动回滚，杜绝「业务已改但无审计 / 无事件」的中间态。

use admin_ports::{AdminError, AdminResult, AtomicCommit, AtomicWrite, AuditEntry, OutboxEntry};
use async_trait::async_trait;
use drafftink_contracts::EventEnvelope;
use rusqlite::{params, TransactionBehavior};

use crate::{
    repos::{
        write_asset, write_attendance, write_audit, write_grade, write_outbox,
        write_review_propose, write_timetable,
    },
    SharedConn,
};

pub(crate) struct AtomicSqlite {
    pub(crate) conn: SharedConn,
}

fn outbox_from_event(event: &EventEnvelope) -> AdminResult<OutboxEntry> {
    let payload_json = serde_json::to_string(event).map_err(|_| AdminError::Internal)?;
    Ok(OutboxEntry {
        event_id: event.event_id.clone(),
        school_id: event.payload.school_id().to_owned(),
        topic: event.topic().to_owned(),
        schema_version: event.schema_version,
        occurred_at: event.occurred_at,
        actor_id: event.actor.id.clone(),
        payload_json,
        delivered_at: None,
    })
}

#[async_trait]
impl AtomicCommit for AtomicSqlite {
    async fn commit(
        &self,
        write: AtomicWrite,
        audit: &AuditEntry,
        event: Option<&EventEnvelope>,
    ) -> AdminResult<()> {
        let outbox = event.map(outbox_from_event).transpose()?;
        let mut conn = self.conn.lock().map_err(|_| AdminError::Storage)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| AdminError::Storage)?;

        match write {
            AtomicWrite::TimetablePut(entry) => write_timetable(&tx, &entry)?,
            AtomicWrite::AttendancePut(record) => write_attendance(&tx, &record)?,
            AtomicWrite::GradePut(record) => write_grade(&tx, &record)?,
            AtomicWrite::AssetPut(record) => write_asset(&tx, &record)?,
            AtomicWrite::ReviewPropose(review) => write_review_propose(&tx, &review)?,
            AtomicWrite::ReviewApprove {
                school_id,
                operation_id,
                approver_id,
                expected_after,
            } => {
                // 乐观并发校验：必须仍处于 proposed 且 approver_id 为空，否则回滚。
                let changed = tx
                    .execute(
                        "UPDATE review_approval SET approver_id=?1,state=?2
                         WHERE school_id=?3 AND operation_id=?4 AND state='proposed' AND approver_id IS NULL",
                        params![
                            approver_id,
                            expected_after.state.as_str(),
                            school_id,
                            operation_id
                        ],
                    )
                    .map_err(|_| AdminError::Storage)?;
                if changed == 0 {
                    return Err(AdminError::Conflict);
                }
            }
            AtomicWrite::ReviewReject {
                school_id,
                operation_id,
                rejecter_id,
                expected_after,
            } => {
                // 同样只允许从 proposed 跃迁；rejecter_id 由审计日志记录，不占 approver_id。
                let changed = tx
                    .execute(
                        "UPDATE review_approval SET state=?1
                         WHERE school_id=?2 AND operation_id=?3 AND state='proposed' AND proposer_id<>?4",
                        params![
                            expected_after.state.as_str(),
                            school_id,
                            operation_id,
                            rejecter_id
                        ],
                    )
                    .map_err(|_| AdminError::Storage)?;
                if changed == 0 {
                    return Err(AdminError::Conflict);
                }
            }
        }

        write_audit(&tx, audit)?;
        if let Some(entry) = &outbox {
            write_outbox(&tx, entry)?;
        }
        tx.commit().map_err(|_| AdminError::Storage)?;
        Ok(())
    }
}
