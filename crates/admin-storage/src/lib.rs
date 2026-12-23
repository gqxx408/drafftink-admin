//! admin-storage：SQLite 适配器。独立库，所有 SQL 显式带 school_id。
//! 时间由调用方传入（core 的 Clock），本层不做时间决策。

use std::sync::{Arc, Mutex};

use admin_ports::AdminResult;
use rusqlite::Connection;

use crate::{
    atomic::AtomicSqlite,
    repos::{
        AssetsSqlite, AttendanceSqlite, AuditSqlite, GradesSqlite, OutboxSqlite, ReviewsSqlite,
        TimetablesSqlite,
    },
};

mod atomic;
mod repos;

pub type SharedConn = Arc<Mutex<Connection>>;

pub struct SqliteStore {
    #[cfg(test)]
    conn: SharedConn,
    timetables: TimetablesSqlite,
    attendance: AttendanceSqlite,
    grades: GradesSqlite,
    assets: AssetsSqlite,
    audit: AuditSqlite,
    reviews: ReviewsSqlite,
    outbox: OutboxSqlite,
    atomic: AtomicSqlite,
}

impl SqliteStore {
    pub fn open(path: impl AsRef<std::path::Path>) -> AdminResult<Self> {
        let conn = Connection::open(path).map_err(|_| admin_ports::AdminError::Storage)?;
        conn.execute_batch(include_str!("../migrations/0001_init.sql"))
            .map_err(|_| admin_ports::AdminError::Storage)?;
        conn.execute_batch(include_str!("../migrations/0002_outbox.sql"))
            .map_err(|_| admin_ports::AdminError::Storage)?;
        conn.execute_batch(include_str!("../migrations/0003_audit_diff.sql"))
            .map_err(|_| admin_ports::AdminError::Storage)?;
        let conn: SharedConn = Arc::new(Mutex::new(conn));
        Ok(Self {
            timetables: TimetablesSqlite {
                conn: Arc::clone(&conn),
            },
            attendance: AttendanceSqlite {
                conn: Arc::clone(&conn),
            },
            grades: GradesSqlite {
                conn: Arc::clone(&conn),
            },
            assets: AssetsSqlite {
                conn: Arc::clone(&conn),
            },
            audit: AuditSqlite {
                conn: Arc::clone(&conn),
            },
            reviews: ReviewsSqlite {
                conn: Arc::clone(&conn),
            },
            outbox: OutboxSqlite {
                conn: Arc::clone(&conn),
            },
            atomic: AtomicSqlite {
                conn: Arc::clone(&conn),
            },
            #[cfg(test)]
            conn,
        })
    }
}

impl admin_ports::AdminStore for SqliteStore {
    fn atomic(&self) -> &dyn admin_ports::AtomicCommit {
        &self.atomic
    }
    fn timetables(&self) -> &dyn admin_ports::TimetableRepo {
        &self.timetables
    }
    fn attendance(&self) -> &dyn admin_ports::AttendanceRepo {
        &self.attendance
    }
    fn grades(&self) -> &dyn admin_ports::GradeRepo {
        &self.grades
    }
    fn assets(&self) -> &dyn admin_ports::AssetRepo {
        &self.assets
    }
    fn audit(&self) -> &dyn admin_ports::AuditRepo {
        &self.audit
    }
    fn reviews(&self) -> &dyn admin_ports::ReviewRepo {
        &self.reviews
    }
    fn outbox(&self) -> &dyn admin_ports::OutboxRepo {
        &self.outbox
    }
}

/// RFC3339 字符串 ↔ DateTime。集中处理避免各仓储重复解析口径。
pub(crate) fn parse_ts(raw: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|d| d.with_timezone(&chrono::Utc))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use rusqlite::params;

    #[test]
    fn audit_is_append_only() {
        let store = SqliteStore::open(":memory:").unwrap();
        let conn = store.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO audit_log(audit_id,school_id,actor_id,action,target_id,occurred_at) VALUES(?1,?2,?3,?4,?5,?6)",
            params!["a1", "s1", "u1", "test", "t1", Utc::now().to_rfc3339()],
        )
        .unwrap();
        assert!(conn
            .execute("UPDATE audit_log SET action='x' WHERE audit_id='a1'", [])
            .is_err());
        assert!(conn
            .execute("DELETE FROM audit_log WHERE audit_id='a1'", [])
            .is_err());
    }

    #[tokio::test]
    async fn atomic_commit_rolls_back_all_when_audit_fails() {
        use admin_ports::{AdminStore, AtomicWrite};
        use drafftink_contracts::{
            Actor, ActorRole, EventEnvelope, EventPayload, Scope, SCHEMA_VERSION,
        };

        let store = SqliteStore::open(":memory:").unwrap();
        {
            let conn = store.conn.lock().unwrap();
            // 注入故障：让特定 action 的审计插入失败，模拟审计落库异常。
            conn.execute_batch(
                "CREATE TRIGGER fail_audit BEFORE INSERT ON audit_log
                 WHEN NEW.action='grade.enter'
                 BEGIN SELECT RAISE(ABORT, 'simulated audit failure'); END;",
            )
            .unwrap();
        }

        let record = admin_ports::GradeRecord {
            record_id: "grade-1".into(),
            school_id: "school-1".into(),
            class_id: "class-1".into(),
            subject_id: "math".into(),
            student_id: "stu-1".into(),
            exam_name: "midterm".into(),
            score: 90,
            max_score: 100,
            entered_by: "teacher-1".into(),
            entered_at: Utc::now(),
            comment: None,
        };
        let audit = admin_ports::AuditEntry {
            audit_id: "audit-1".into(),
            school_id: "school-1".into(),
            actor_id: "teacher-1".into(),
            action: "grade.enter".into(),
            target_id: "grade-1".into(),
            occurred_at: Utc::now(),
            before_json: None,
            after_json: None,
        };
        let event = EventEnvelope {
            event_id: "evt-1".into(),
            schema_version: SCHEMA_VERSION,
            occurred_at: Utc::now(),
            actor: Actor::new("teacher-1", ActorRole::Teacher, Scope::new("school-1")),
            payload: EventPayload::GradeUpdated {
                school_id: "school-1".into(),
                class_id: "class-1".into(),
                subject_id: "math".into(),
                record_id: "grade-1".into(),
            },
            causes: vec![],
        };

        assert!(store
            .atomic()
            .commit(AtomicWrite::GradePut(record), &audit, Some(&event))
            .await
            .is_err());

        let conn = store.conn.lock().unwrap();
        let grade_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM grade", [], |r| r.get(0))
            .unwrap();
        let outbox_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM event_outbox", [], |r| r.get(0))
            .unwrap();
        assert_eq!(grade_count, 0, "审计失败时业务写必须回滚");
        assert_eq!(outbox_count, 0, "审计失败时事件也必须回滚");
    }
}
