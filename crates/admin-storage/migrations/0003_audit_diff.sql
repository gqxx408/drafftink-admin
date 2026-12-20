-- 审计可追溯：记录变更前后的快照，让"谁在什么时候把什么改成什么"可查。
-- append-only 触发器保留：新列只能随 INSERT 写入，不允许 UPDATE。
ALTER TABLE audit_log ADD COLUMN before_json TEXT;
ALTER TABLE audit_log ADD COLUMN after_json TEXT;
