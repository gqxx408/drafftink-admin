//! 六个仓储的 SQLite 实现。每条 SQL 都带 school_id；无匹配一律 NotFound。

use admin_ports::{
    AdminError, AdminResult, AssetRecord, AssetRepo, AttendanceQuery, AttendanceRecord,
    AttendanceRepo, AttendanceStatus, AuditEntry, AuditRepo, GradeQuery, GradeRecord, GradeRepo,
    ReviewApproval, ReviewRepo, ReviewState, TimetableEntry, TimetableQuery, TimetableRepo,
};
use async_trait::async_trait;
use rusqlite::{params, OptionalExtension};

use crate::{parse_ts, SharedConn};

/// 旧库 state 列是字符串；未知值按非法数据处理，绝不静默当 proposed。
fn parse_review_state(raw: &str) -> Option<ReviewState> {
    match raw {
        "proposed" => Some(ReviewState::Proposed),
        "approved" => Some(ReviewState::Approved),
        "rejected" => Some(ReviewState::Rejected),
        _ => None,
    }
}

// 事务级写入 helper：普通仓储方法与 AtomicCommit 共用同一份 SQL，避免口径漂移。
pub(crate) fn write_timetable(
    conn: &rusqlite::Connection,
    entry: &TimetableEntry,
) -> AdminResult<()> {
    conn.execute(
        "INSERT OR REPLACE INTO timetable(entry_id,school_id,class_id,subject_id,teacher_id,weekday,period_index,room,version)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![
            entry.entry_id, entry.school_id, entry.class_id, entry.subject_id,
            entry.teacher_id, entry.weekday, entry.period_index, entry.room, entry.version
        ],
    )
    .map_err(|_| storage_err())?;
    Ok(())
}

pub(crate) fn write_attendance(
    conn: &rusqlite::Connection,
    record: &AttendanceRecord,
) -> AdminResult<()> {
    conn.execute(
        "INSERT OR REPLACE INTO attendance(record_id,school_id,class_id,student_id,day,period_index,status,marked_by,marked_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![
            record.record_id, record.school_id, record.class_id, record.student_id,
            record.day, record.period_index, record.status.as_str(), record.marked_by,
            record.marked_at.to_rfc3339()
        ],
    )
    .map_err(|_| storage_err())?;
    Ok(())
}

pub(crate) fn write_grade(conn: &rusqlite::Connection, record: &GradeRecord) -> AdminResult<()> {
    conn.execute(
        "INSERT OR REPLACE INTO grade(record_id,school_id,class_id,subject_id,student_id,exam_name,score,max_score,entered_by,entered_at,comment)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
        params![
            record.record_id, record.school_id, record.class_id, record.subject_id,
            record.student_id, record.exam_name, record.score, record.max_score,
            record.entered_by, record.entered_at.to_rfc3339(), record.comment
        ],
    )
    .map_err(|_| storage_err())?;
    Ok(())
}

pub(crate) fn write_asset(conn: &rusqlite::Connection, record: &AssetRecord) -> AdminResult<()> {
    conn.execute(
        "INSERT OR REPLACE INTO asset(asset_id,school_id,name,category,location,custodian_id,checked_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![
            record.asset_id, record.school_id, record.name, record.category,
            record.location, record.custodian_id,
            record.checked_at.map(|d| d.to_rfc3339())
        ],
    )
    .map_err(|_| storage_err())?;
    Ok(())
}

pub(crate) fn write_review_propose(
    conn: &rusqlite::Connection,
    review: &ReviewApproval,
) -> AdminResult<()> {
    conn.execute(
        "INSERT INTO review_approval(operation_id,school_id,operation,target_id,proposer_id,approver_id,state,created_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![
            review.operation_id, review.school_id, review.operation, review.target_id,
            review.proposer_id, review.approver_id, review.state.as_str(),
            review.created_at.to_rfc3339()
        ],
    )
    .map_err(|_| storage_err())?;
    Ok(())
}

pub(crate) fn write_audit(conn: &rusqlite::Connection, entry: &AuditEntry) -> AdminResult<()> {
    conn.execute(
        "INSERT INTO audit_log(audit_id,school_id,actor_id,action,target_id,occurred_at,before_json,after_json)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![
            entry.audit_id,
            entry.school_id,
            entry.actor_id,
            entry.action,
            entry.target_id,
            entry.occurred_at.to_rfc3339(),
            entry.before_json,
            entry.after_json
        ],
    )
    .map_err(|_| storage_err())?;
    Ok(())
}

pub(crate) fn write_outbox(
    conn: &rusqlite::Connection,
    entry: &admin_ports::OutboxEntry,
) -> AdminResult<bool> {
    let changed = conn
        .execute(
            "INSERT OR IGNORE INTO event_outbox(
                event_id,school_id,topic,schema_version,occurred_at,actor_id,payload_json,delivered_at,created_at
             ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                entry.event_id,
                entry.school_id,
                entry.topic,
                entry.schema_version,
                entry.occurred_at.to_rfc3339(),
                entry.actor_id,
                entry.payload_json,
                entry.delivered_at.map(|d| d.to_rfc3339()),
                chrono::Utc::now().to_rfc3339(),
            ],
        )
        .map_err(|_| storage_err())?;
    Ok(changed > 0)
}

fn storage_err() -> AdminError {
    AdminError::Storage
}

pub(crate) struct TimetablesSqlite {
    pub(crate) conn: SharedConn,
}

#[async_trait]
impl TimetableRepo for TimetablesSqlite {
    async fn put(&self, entry: &TimetableEntry) -> AdminResult<()> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        write_timetable(&conn, entry)
    }

    async fn list(&self, query: &TimetableQuery) -> AdminResult<Vec<TimetableEntry>> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        let (sql, rows) = match &query.class_id {
            Some(class) => (
                "SELECT entry_id,school_id,class_id,subject_id,teacher_id,weekday,period_index,room,version
                 FROM timetable WHERE school_id=?1 AND class_id=?2 ORDER BY weekday,period_index",
                vec![query.school_id.clone(), class.clone()],
            ),
            None => (
                "SELECT entry_id,school_id,class_id,subject_id,teacher_id,weekday,period_index,room,version
                 FROM timetable WHERE school_id=?1 ORDER BY class_id,weekday,period_index",
                vec![query.school_id.clone()],
            ),
        };
        let mut stmt = conn.prepare(sql).map_err(|_| storage_err())?;
        let params_vec: Vec<&dyn rusqlite::ToSql> =
            rows.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let mapped = stmt
            .query_map(params_vec.as_slice(), |r| {
                Ok(TimetableEntry {
                    entry_id: r.get(0)?,
                    school_id: r.get(1)?,
                    class_id: r.get(2)?,
                    subject_id: r.get(3)?,
                    teacher_id: r.get(4)?,
                    weekday: r.get(5)?,
                    period_index: r.get(6)?,
                    room: r.get(7)?,
                    version: r.get(8)?,
                })
            })
            .map_err(|_| storage_err())?;
        mapped
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| storage_err())
    }

    async fn get(&self, school_id: &str, entry_id: &str) -> AdminResult<Option<TimetableEntry>> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        conn.query_row(
            "SELECT entry_id,school_id,class_id,subject_id,teacher_id,weekday,period_index,room,version
             FROM timetable WHERE school_id=?1 AND entry_id=?2",
            params![school_id, entry_id],
            |r| {
                Ok(TimetableEntry {
                    entry_id: r.get(0)?,
                    school_id: r.get(1)?,
                    class_id: r.get(2)?,
                    subject_id: r.get(3)?,
                    teacher_id: r.get(4)?,
                    weekday: r.get(5)?,
                    period_index: r.get(6)?,
                    room: r.get(7)?,
                    version: r.get(8)?,
                })
            },
        )
        .optional()
        .map_err(|_| storage_err())
    }

    async fn class_version(&self, school_id: &str, class_id: &str) -> AdminResult<u64> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        let v: Option<u64> = conn
            .query_row(
                "SELECT MAX(version) FROM timetable WHERE school_id=?1 AND class_id=?2",
                params![school_id, class_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| storage_err())?
            .flatten();
        Ok(v.unwrap_or(0))
    }
}

pub(crate) struct AttendanceSqlite {
    pub(crate) conn: SharedConn,
}

#[async_trait]
impl AttendanceRepo for AttendanceSqlite {
    async fn put(&self, record: &AttendanceRecord) -> AdminResult<()> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        write_attendance(&conn, record)
    }

    async fn list(&self, query: &AttendanceQuery) -> AdminResult<Vec<AttendanceRecord>> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        let mut stmt = conn
            .prepare(
                "SELECT record_id,school_id,class_id,student_id,day,period_index,status,marked_by,marked_at
                 FROM attendance WHERE school_id=?1 AND class_id=?2 AND day=?3 ORDER BY student_id,period_index",
            )
            .map_err(|_| storage_err())?;
        let mapped = stmt
            .query_map(params![query.school_id, query.class_id, query.day], |r| {
                let raw: String = r.get(6)?;
                Ok(AttendanceRecord {
                    record_id: r.get(0)?,
                    school_id: r.get(1)?,
                    class_id: r.get(2)?,
                    student_id: r.get(3)?,
                    day: r.get(4)?,
                    period_index: r.get(5)?,
                    status: AttendanceStatus::parse(&raw).ok_or(rusqlite::Error::InvalidQuery)?,
                    marked_by: r.get(7)?,
                    marked_at: parse_ts(r.get::<_, String>(8)?.as_str())
                        .ok_or(rusqlite::Error::InvalidQuery)?,
                })
            })
            .map_err(|_| storage_err())?;
        mapped
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| storage_err())
    }

    async fn get(&self, school_id: &str, record_id: &str) -> AdminResult<Option<AttendanceRecord>> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        conn.query_row(
            "SELECT record_id,school_id,class_id,student_id,day,period_index,status,marked_by,marked_at
             FROM attendance WHERE school_id=?1 AND record_id=?2",
            params![school_id, record_id],
            |r| {
                let raw: String = r.get(6)?;
                Ok(AttendanceRecord {
                    record_id: r.get(0)?,
                    school_id: r.get(1)?,
                    class_id: r.get(2)?,
                    student_id: r.get(3)?,
                    day: r.get(4)?,
                    period_index: r.get(5)?,
                    status: AttendanceStatus::parse(&raw).ok_or(rusqlite::Error::InvalidQuery)?,
                    marked_by: r.get(7)?,
                    marked_at: parse_ts(r.get::<_, String>(8)?.as_str())
                        .ok_or(rusqlite::Error::InvalidQuery)?,
                })
            },
        )
        .optional()
        .map_err(|_| storage_err())
    }
}

pub(crate) struct GradesSqlite {
    pub(crate) conn: SharedConn,
}

#[async_trait]
impl GradeRepo for GradesSqlite {
    async fn put(&self, record: &GradeRecord) -> AdminResult<()> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        write_grade(&conn, record)
    }

    async fn list(&self, query: &GradeQuery) -> AdminResult<Vec<GradeRecord>> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        let (sql, rows) = match &query.subject_id {
            Some(subject) => (
                "SELECT record_id,school_id,class_id,subject_id,student_id,exam_name,score,max_score,entered_by,entered_at,comment
                 FROM grade WHERE school_id=?1 AND class_id=?2 AND subject_id=?3 ORDER BY student_id,exam_name",
                vec![query.school_id.clone(), query.class_id.clone(), subject.clone()],
            ),
            None => (
                "SELECT record_id,school_id,class_id,subject_id,student_id,exam_name,score,max_score,entered_by,entered_at,comment
                 FROM grade WHERE school_id=?1 AND class_id=?2 ORDER BY student_id,subject_id,exam_name",
                vec![query.school_id.clone(), query.class_id.clone()],
            ),
        };
        let mut stmt = conn.prepare(sql).map_err(|_| storage_err())?;
        let params_vec: Vec<&dyn rusqlite::ToSql> =
            rows.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let mapped = stmt
            .query_map(params_vec.as_slice(), |r| {
                Ok(GradeRecord {
                    record_id: r.get(0)?,
                    school_id: r.get(1)?,
                    class_id: r.get(2)?,
                    subject_id: r.get(3)?,
                    student_id: r.get(4)?,
                    exam_name: r.get(5)?,
                    score: r.get(6)?,
                    max_score: r.get(7)?,
                    entered_by: r.get(8)?,
                    entered_at: parse_ts(r.get::<_, String>(9)?.as_str())
                        .ok_or(rusqlite::Error::InvalidQuery)?,
                    comment: r.get(10)?,
                })
            })
            .map_err(|_| storage_err())?;
        mapped
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| storage_err())
    }

    async fn get(&self, school_id: &str, record_id: &str) -> AdminResult<Option<GradeRecord>> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        conn.query_row(
            "SELECT record_id,school_id,class_id,subject_id,student_id,exam_name,score,max_score,entered_by,entered_at,comment
             FROM grade WHERE school_id=?1 AND record_id=?2",
            params![school_id, record_id],
            |r| {
                Ok(GradeRecord {
                    record_id: r.get(0)?,
                    school_id: r.get(1)?,
                    class_id: r.get(2)?,
                    subject_id: r.get(3)?,
                    student_id: r.get(4)?,
                    exam_name: r.get(5)?,
                    score: r.get(6)?,
                    max_score: r.get(7)?,
                    entered_by: r.get(8)?,
                    entered_at: parse_ts(r.get::<_, String>(9)?.as_str())
                        .ok_or(rusqlite::Error::InvalidQuery)?,
                    comment: r.get(10)?,
                })
            },
        )
        .optional()
        .map_err(|_| storage_err())
    }
}

pub(crate) struct AssetsSqlite {
    pub(crate) conn: SharedConn,
}

#[async_trait]
impl AssetRepo for AssetsSqlite {
    async fn put(&self, record: &AssetRecord) -> AdminResult<()> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        write_asset(&conn, record)
    }

    async fn list(&self, school_id: &str) -> AdminResult<Vec<AssetRecord>> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        let mut stmt = conn
            .prepare(
                "SELECT asset_id,school_id,name,category,location,custodian_id,checked_at
                 FROM asset WHERE school_id=?1 ORDER BY category,name",
            )
            .map_err(|_| storage_err())?;
        let mapped = stmt
            .query_map(params![school_id], |r| {
                let checked: Option<String> = r.get(6)?;
                Ok(AssetRecord {
                    asset_id: r.get(0)?,
                    school_id: r.get(1)?,
                    name: r.get(2)?,
                    category: r.get(3)?,
                    location: r.get(4)?,
                    custodian_id: r.get(5)?,
                    checked_at: checked.as_deref().and_then(parse_ts),
                })
            })
            .map_err(|_| storage_err())?;
        mapped
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| storage_err())
    }

    async fn get(&self, school_id: &str, asset_id: &str) -> AdminResult<Option<AssetRecord>> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        conn.query_row(
            "SELECT asset_id,school_id,name,category,location,custodian_id,checked_at
             FROM asset WHERE school_id=?1 AND asset_id=?2",
            params![school_id, asset_id],
            |r| {
                let checked: Option<String> = r.get(6)?;
                Ok(AssetRecord {
                    asset_id: r.get(0)?,
                    school_id: r.get(1)?,
                    name: r.get(2)?,
                    category: r.get(3)?,
                    location: r.get(4)?,
                    custodian_id: r.get(5)?,
                    checked_at: checked.as_deref().and_then(parse_ts),
                })
            },
        )
        .optional()
        .map_err(|_| storage_err())
    }
}

pub(crate) struct AuditSqlite {
    pub(crate) conn: SharedConn,
}

#[async_trait]
impl AuditRepo for AuditSqlite {
    async fn append(&self, entry: &AuditEntry) -> AdminResult<()> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        write_audit(&conn, entry)
    }

    async fn list(&self, school_id: &str, _after: Option<&str>) -> AdminResult<Vec<AuditEntry>> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        let mut stmt = conn
            .prepare(
                "SELECT audit_id,school_id,actor_id,action,target_id,occurred_at,before_json,after_json
                 FROM audit_log WHERE school_id=?1 ORDER BY audit_id",
            )
            .map_err(|_| storage_err())?;
        let mapped = stmt
            .query_map(params![school_id], |r| {
                Ok(AuditEntry {
                    audit_id: r.get(0)?,
                    school_id: r.get(1)?,
                    actor_id: r.get(2)?,
                    action: r.get(3)?,
                    target_id: r.get(4)?,
                    occurred_at: parse_ts(r.get::<_, String>(5)?.as_str())
                        .ok_or(rusqlite::Error::InvalidQuery)?,
                    before_json: r.get(6)?,
                    after_json: r.get(7)?,
                })
            })
            .map_err(|_| storage_err())?;
        mapped
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| storage_err())
    }
}

pub(crate) struct ReviewsSqlite {
    pub(crate) conn: SharedConn,
}

#[async_trait]
impl ReviewRepo for ReviewsSqlite {
    async fn propose(&self, review: &ReviewApproval) -> AdminResult<()> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        write_review_propose(&conn, review)
    }

    async fn approve(
        &self,
        school_id: &str,
        operation_id: &str,
        approver_id: &str,
    ) -> AdminResult<ReviewApproval> {
        let mut review = self
            .get(school_id, operation_id)
            .await?
            .ok_or(AdminError::NotFound)?;
        // 双人复核红线：审批人不得与发起人相同；发起人自己批准等于没有复核。
        if review.proposer_id == approver_id {
            return Err(AdminError::Forbidden);
        }
        // 只允许从 proposed 跃迁；已 approved / rejected 的复核不得重复批准。
        if review.state != ReviewState::Proposed || review.approver_id.is_some() {
            return Err(AdminError::Conflict);
        }
        review.approver_id = Some(approver_id.to_owned());
        review.state = ReviewState::Approved;
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        conn.execute(
            "UPDATE review_approval SET approver_id=?1,state=?2 WHERE school_id=?3 AND operation_id=?4",
            params![review.approver_id, review.state.as_str(), school_id, operation_id],
        )
        .map_err(|_| storage_err())?;
        Ok(review)
    }

    async fn reject(
        &self,
        school_id: &str,
        operation_id: &str,
        rejecter_id: &str,
    ) -> AdminResult<ReviewApproval> {
        let mut review = self
            .get(school_id, operation_id)
            .await?
            .ok_or(AdminError::NotFound)?;
        if review.proposer_id == rejecter_id {
            return Err(AdminError::Forbidden);
        }
        if review.state != ReviewState::Proposed {
            return Err(AdminError::Conflict);
        }
        review.state = ReviewState::Rejected;
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        conn.execute(
            "UPDATE review_approval SET state=?1 WHERE school_id=?2 AND operation_id=?3",
            params![review.state.as_str(), school_id, operation_id],
        )
        .map_err(|_| storage_err())?;
        Ok(review)
    }

    async fn get(
        &self,
        school_id: &str,
        operation_id: &str,
    ) -> AdminResult<Option<ReviewApproval>> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        conn.query_row(
            "SELECT operation_id,school_id,operation,target_id,proposer_id,approver_id,state,created_at
             FROM review_approval WHERE school_id=?1 AND operation_id=?2",
            params![school_id, operation_id],
            |r| {
                Ok(ReviewApproval {
                    operation_id: r.get(0)?,
                    school_id: r.get(1)?,
                    operation: r.get(2)?,
                    target_id: r.get(3)?,
                    proposer_id: r.get(4)?,
                    approver_id: r.get(5)?,
                    state: parse_review_state(r.get::<_, String>(6)?.as_str())
                        .ok_or(rusqlite::Error::InvalidQuery)?,
                    created_at: parse_ts(r.get::<_, String>(7)?.as_str())
                        .ok_or(rusqlite::Error::InvalidQuery)?,
                })
            },
        )
        .optional()
        .map_err(|_| storage_err())
    }
}

pub(crate) struct OutboxSqlite {
    pub(crate) conn: SharedConn,
}

#[async_trait]
impl admin_ports::OutboxRepo for OutboxSqlite {
    async fn append(&self, entry: &admin_ports::OutboxEntry) -> AdminResult<bool> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        write_outbox(&conn, entry)
    }

    async fn list_pending(
        &self,
        school_id: &str,
        limit: usize,
    ) -> AdminResult<Vec<admin_ports::OutboxEntry>> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        let mut stmt = conn
            .prepare(
                "SELECT event_id,school_id,topic,schema_version,occurred_at,actor_id,payload_json,delivered_at
                 FROM event_outbox WHERE school_id=?1 AND delivered_at IS NULL
                 ORDER BY occurred_at ASC LIMIT ?2",
            )
            .map_err(|_| storage_err())?;
        let mapped = stmt
            .query_map(params![school_id, limit as i64], |r| {
                let occurred: String = r.get(4)?;
                let delivered: Option<String> = r.get(7)?;
                Ok(admin_ports::OutboxEntry {
                    event_id: r.get(0)?,
                    school_id: r.get(1)?,
                    topic: r.get(2)?,
                    schema_version: r.get(3)?,
                    occurred_at: crate::parse_ts(&occurred).ok_or(rusqlite::Error::InvalidQuery)?,
                    actor_id: r.get(5)?,
                    payload_json: r.get(6)?,
                    delivered_at: delivered.as_deref().and_then(crate::parse_ts),
                })
            })
            .map_err(|_| storage_err())?;
        mapped
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| storage_err())
    }

    async fn get(
        &self,
        school_id: &str,
        event_id: &str,
    ) -> AdminResult<Option<admin_ports::OutboxEntry>> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        conn.query_row(
            "SELECT event_id,school_id,topic,schema_version,occurred_at,actor_id,payload_json,delivered_at
             FROM event_outbox WHERE school_id=?1 AND event_id=?2",
            params![school_id, event_id],
            |r| {
                let occurred: String = r.get(4)?;
                let delivered: Option<String> = r.get(7)?;
                Ok(admin_ports::OutboxEntry {
                    event_id: r.get(0)?,
                    school_id: r.get(1)?,
                    topic: r.get(2)?,
                    schema_version: r.get(3)?,
                    occurred_at: crate::parse_ts(&occurred)
                        .ok_or(rusqlite::Error::InvalidQuery)?,
                    actor_id: r.get(5)?,
                    payload_json: r.get(6)?,
                    delivered_at: delivered.as_deref().and_then(crate::parse_ts),
                })
            },
        )
        .optional()
        .map_err(|_| storage_err())
    }

    async fn mark_delivered(
        &self,
        school_id: &str,
        event_id: &str,
        delivered_at: chrono::DateTime<chrono::Utc>,
    ) -> AdminResult<()> {
        let conn = self.conn.lock().map_err(|_| storage_err())?;
        let changed = conn
            .execute(
                "UPDATE event_outbox SET delivered_at=?1 WHERE school_id=?2 AND event_id=?3 AND delivered_at IS NULL",
                params![delivered_at.to_rfc3339(), school_id, event_id],
            )
            .map_err(|_| storage_err())?;
        if changed == 0 {
            return Err(AdminError::NotFound);
        }
        Ok(())
    }
}
