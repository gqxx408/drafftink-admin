//! admin-storage：SQLite 适配器。独立库，所有 SQL 显式带 school_id。
//! 时间由调用方传入（core 的 Clock），本层不做时间决策。

use std::sync::{Arc, Mutex};

use admin_ports::AdminResult;
use rusqlite::Connection;

use crate::repos::{
    AssetsSqlite, AttendanceSqlite, AuditSqlite, GradesSqlite, OutboxSqlite, ReviewsSqlite,
    TimetablesSqlite,
};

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
            #[cfg(test)]
            conn,
        })
    }
}

impl admin_ports::AdminStore for SqliteStore {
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
}
