-- 行政域独立库。所有业务表带 school_id；Repo 层每条 SQL 强制过滤。
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS timetable (
  entry_id TEXT PRIMARY KEY,
  school_id TEXT NOT NULL,
  class_id TEXT NOT NULL,
  subject_id TEXT NOT NULL,
  teacher_id TEXT NOT NULL,
  weekday INTEGER NOT NULL,
  period_index INTEGER NOT NULL,
  room TEXT,
  version INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX IF NOT EXISTS idx_timetable_scope ON timetable(school_id, class_id, weekday);

CREATE TABLE IF NOT EXISTS attendance (
  record_id TEXT PRIMARY KEY,
  school_id TEXT NOT NULL,
  class_id TEXT NOT NULL,
  student_id TEXT NOT NULL,
  day TEXT NOT NULL,
  period_index INTEGER NOT NULL,
  status TEXT NOT NULL,
  marked_by TEXT NOT NULL,
  marked_at TEXT NOT NULL,
  UNIQUE(school_id, class_id, student_id, day, period_index)
);
CREATE INDEX IF NOT EXISTS idx_attendance_scope ON attendance(school_id, class_id, day);

CREATE TABLE IF NOT EXISTS grade (
  record_id TEXT PRIMARY KEY,
  school_id TEXT NOT NULL,
  class_id TEXT NOT NULL,
  subject_id TEXT NOT NULL,
  student_id TEXT NOT NULL,
  exam_name TEXT NOT NULL,
  score INTEGER NOT NULL,
  max_score INTEGER NOT NULL,
  entered_by TEXT NOT NULL,
  entered_at TEXT NOT NULL,
  comment TEXT
);
CREATE INDEX IF NOT EXISTS idx_grade_scope ON grade(school_id, class_id, subject_id);

CREATE TABLE IF NOT EXISTS asset (
  asset_id TEXT PRIMARY KEY,
  school_id TEXT NOT NULL,
  name TEXT NOT NULL,
  category TEXT NOT NULL,
  location TEXT NOT NULL,
  custodian_id TEXT NOT NULL,
  checked_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_asset_scope ON asset(school_id);

CREATE TABLE IF NOT EXISTS audit_log (
  audit_id TEXT PRIMARY KEY,
  school_id TEXT NOT NULL,
  actor_id TEXT NOT NULL,
  action TEXT NOT NULL,
  target_id TEXT NOT NULL,
  occurred_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_audit_cursor ON audit_log(school_id, audit_id);

-- append-only：审计日志禁止更新与删除。
CREATE TRIGGER IF NOT EXISTS audit_no_update BEFORE UPDATE ON audit_log
BEGIN SELECT RAISE(ABORT, 'E_ADMIN_AUDIT_IMMUTABLE'); END;
CREATE TRIGGER IF NOT EXISTS audit_no_delete BEFORE DELETE ON audit_log
BEGIN SELECT RAISE(ABORT, 'E_ADMIN_AUDIT_IMMUTABLE'); END;

CREATE TABLE IF NOT EXISTS review_approval (
  operation_id TEXT PRIMARY KEY,
  school_id TEXT NOT NULL,
  operation TEXT NOT NULL,
  target_id TEXT NOT NULL,
  proposer_id TEXT NOT NULL,
  approver_id TEXT,
  state TEXT NOT NULL,
  created_at TEXT NOT NULL
);
