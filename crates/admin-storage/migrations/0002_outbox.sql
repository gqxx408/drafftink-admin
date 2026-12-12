-- 事件 outbox：生产端持久化，联网后按 event_id 幂等投递。
-- 正文只放契约允许的 ID / 哈希 / 版本，不放成绩分数、评语、学生姓名或文件路径。
CREATE TABLE IF NOT EXISTS event_outbox (
  event_id TEXT PRIMARY KEY,
  school_id TEXT NOT NULL,
  topic TEXT NOT NULL,
  schema_version INTEGER NOT NULL,
  occurred_at TEXT NOT NULL,
  actor_id TEXT NOT NULL,
  payload_json TEXT NOT NULL,
  delivered_at TEXT,
  created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_outbox_pending ON event_outbox(school_id, delivered_at, occurred_at);
