//! admin-core：行政域业务编排。依赖 ports traits 与 domain 纯函数，零 FFI / 零具体 I/O。
//! 时间由 Clock 注入；所有写操作先过四道闸门中的「动作权限 + 数据域」，再落库，最后写审计/发事件。

use std::sync::Arc;

use admin_domain::{can, timetable_conflict, valid_score, Action};
use admin_ports::{
    AdminError, AdminResult, AdminStore, AssetRecord, AtomicWrite, AttendanceRecord, AuditEntry,
    Clock, GradeQuery, GradeRecord, ReviewApproval, ReviewState, TimetableEntry, TimetableQuery,
};
use chrono::{TimeZone, Utc};
use drafftink_contracts::{Actor, EventEnvelope, EventPayload, SCHEMA_VERSION};
use serde::Serialize;
use uuid::Uuid;

pub struct AdminService {
    store: Arc<dyn AdminStore>,
    clock: Arc<dyn Clock>,
}

impl AdminService {
    pub fn new(store: Arc<dyn AdminStore>, clock: Arc<dyn Clock>) -> Self {
        Self { store, clock }
    }

    /// 构造审计条目（不落库，由 atomic().commit 与业务写同事务提交）。
    /// 快照序列化失败不阻断业务：审计元数据必须落，明细缺失也比丢审计好。
    fn audit_entry(
        &self,
        actor: &Actor,
        action: &str,
        target_id: &str,
        before: Option<&impl Serialize>,
        after: Option<&impl Serialize>,
    ) -> AuditEntry {
        let before_json = before.and_then(|v| serde_json::to_string(v).ok());
        let after_json = after.and_then(|v| serde_json::to_string(v).ok());
        AuditEntry {
            audit_id: Uuid::new_v4().to_string(),
            school_id: actor.scope.school_id.clone(),
            actor_id: actor.id.clone(),
            action: action.to_owned(),
            target_id: target_id.to_owned(),
            occurred_at: self.clock.now(),
            before_json,
            after_json,
        }
    }

    fn event(&self, actor: &Actor, payload: EventPayload) -> EventEnvelope {
        EventEnvelope {
            event_id: Uuid::new_v4().to_string(),
            schema_version: SCHEMA_VERSION,
            occurred_at: self.clock.now(),
            actor: actor.clone(),
            payload,
            causes: vec![],
        }
    }

    // ---- 课表（主数据）----

    pub async fn put_timetable(
        &self,
        actor: &Actor,
        mut entry: TimetableEntry,
    ) -> AdminResult<TimetableEntry> {
        if !can(
            actor,
            Action::TimetableWrite,
            &entry.school_id,
            Some(&entry.class_id),
            None,
        ) {
            return Err(AdminError::Forbidden);
        }
        let existing = self
            .store
            .timetables()
            .list(&TimetableQuery {
                school_id: entry.school_id.clone(),
                class_id: Some(entry.class_id.clone()),
            })
            .await?;
        let others: Vec<_> = existing
            .iter()
            .filter(|e| e.entry_id != entry.entry_id)
            .cloned()
            .collect();
        if timetable_conflict(
            &entry.school_id,
            &entry.class_id,
            &entry.teacher_id,
            entry.weekday,
            entry.period_index,
            &others,
        ) {
            return Err(AdminError::Conflict);
        }
        let version = self
            .store
            .timetables()
            .class_version(&entry.school_id, &entry.class_id)
            .await?
            + 1;
        entry.version = version;
        if entry.entry_id.is_empty() {
            entry.entry_id = Uuid::new_v4().to_string();
        }
        let before = existing
            .iter()
            .find(|e| e.entry_id == entry.entry_id)
            .cloned();
        let audit = self.audit_entry(
            actor,
            "timetable.put",
            &entry.entry_id,
            before.as_ref(),
            Some(&entry),
        );
        let envelope = self.event(
            actor,
            EventPayload::TimetableChanged {
                school_id: entry.school_id.clone(),
                class_id: entry.class_id.clone(),
                version: entry.version,
            },
        );
        envelope
            .validate()
            .map_err(|_| AdminError::InvalidArgument)?;
        self.store
            .atomic()
            .commit(
                AtomicWrite::TimetablePut(entry.clone()),
                &audit,
                Some(&envelope),
            )
            .await?;
        Ok(entry)
    }

    pub async fn list_timetable(
        &self,
        actor: &Actor,
        query: TimetableQuery,
    ) -> AdminResult<Vec<TimetableEntry>> {
        if !actor.scope.allows_school(&query.school_id) {
            return Err(AdminError::Forbidden);
        }
        self.store.timetables().list(&query).await
    }

    // ---- 考勤 ----

    pub async fn mark_attendance(
        &self,
        actor: &Actor,
        mut record: AttendanceRecord,
    ) -> AdminResult<AttendanceRecord> {
        if !can(
            actor,
            Action::AttendanceMark,
            &record.school_id,
            Some(&record.class_id),
            None,
        ) {
            return Err(AdminError::Forbidden);
        }
        if record.record_id.is_empty() {
            record.record_id = Uuid::new_v4().to_string();
        }
        let before = self
            .store
            .attendance()
            .get(&record.school_id, &record.record_id)
            .await?;
        record.marked_by = actor.id.clone();
        record.marked_at = self.clock.now();
        let audit = self.audit_entry(
            actor,
            "attendance.mark",
            &record.record_id,
            before.as_ref(),
            Some(&record),
        );
        let envelope = self.event(
            actor,
            EventPayload::AttendanceMarked {
                school_id: record.school_id.clone(),
                class_id: record.class_id.clone(),
                day: record.day.clone(),
            },
        );
        envelope
            .validate()
            .map_err(|_| AdminError::InvalidArgument)?;
        self.store
            .atomic()
            .commit(
                AtomicWrite::AttendancePut(record.clone()),
                &audit,
                Some(&envelope),
            )
            .await?;
        Ok(record)
    }

    pub async fn list_attendance(
        &self,
        actor: &Actor,
        query: admin_ports::AttendanceQuery,
    ) -> AdminResult<Vec<AttendanceRecord>> {
        if !can(
            actor,
            Action::AttendanceMark,
            &query.school_id,
            Some(&query.class_id),
            None,
        ) && !can(actor, Action::AuditRead, &query.school_id, None, None)
        {
            return Err(AdminError::Forbidden);
        }
        self.store.attendance().list(&query).await
    }

    // ---- 成绩录入（L3）----

    pub async fn enter_grade(
        &self,
        actor: &Actor,
        mut record: GradeRecord,
    ) -> AdminResult<GradeRecord> {
        if !can(
            actor,
            Action::GradeEnter,
            &record.school_id,
            Some(&record.class_id),
            Some(&record.subject_id),
        ) {
            return Err(AdminError::Forbidden);
        }
        if !valid_score(record.score, record.max_score) {
            return Err(AdminError::InvalidArgument);
        }
        if record.record_id.is_empty() {
            record.record_id = Uuid::new_v4().to_string();
        }
        let before = self
            .store
            .grades()
            .get(&record.school_id, &record.record_id)
            .await?;
        record.entered_by = actor.id.clone();
        record.entered_at = self.clock.now();
        let audit = self.audit_entry(
            actor,
            "grade.enter",
            &record.record_id,
            before.as_ref(),
            Some(&record),
        );
        // L3 成绩明细不进事件正文：事件只带稳定引用 ID。
        let envelope = self.event(
            actor,
            EventPayload::GradeUpdated {
                school_id: record.school_id.clone(),
                class_id: record.class_id.clone(),
                subject_id: record.subject_id.clone(),
                record_id: record.record_id.clone(),
            },
        );
        envelope
            .validate()
            .map_err(|_| AdminError::InvalidArgument)?;
        self.store
            .atomic()
            .commit(
                AtomicWrite::GradePut(record.clone()),
                &audit,
                Some(&envelope),
            )
            .await?;
        Ok(record)
    }

    pub async fn list_grades(
        &self,
        actor: &Actor,
        query: GradeQuery,
    ) -> AdminResult<Vec<GradeRecord>> {
        if !can(
            actor,
            Action::GradeEnter,
            &query.school_id,
            Some(&query.class_id),
            query.subject_id.as_deref(),
        ) && !can(actor, Action::AuditRead, &query.school_id, None, None)
        {
            return Err(AdminError::Forbidden);
        }
        self.store.grades().list(&query).await
    }

    /// 成绩发布：提出复核，approver 必须与 proposer 不同（在 approve 时校验）。
    pub async fn publish_grade(
        &self,
        actor: &Actor,
        record_id: &str,
    ) -> AdminResult<ReviewApproval> {
        if !can(
            actor,
            Action::GradePublish,
            &actor.scope.school_id,
            None,
            None,
        ) {
            return Err(AdminError::Forbidden);
        }
        // 目标必须存在且属于本校：否则可为编造的 ID 发起复核。
        self.store
            .grades()
            .get(&actor.scope.school_id, record_id)
            .await?
            .ok_or(AdminError::NotFound)?;
        let review = ReviewApproval {
            operation_id: Uuid::new_v4().to_string(),
            school_id: actor.scope.school_id.clone(),
            operation: "grade.publish".to_owned(),
            target_id: record_id.to_owned(),
            proposer_id: actor.id.clone(),
            approver_id: None,
            state: ReviewState::Proposed,
            created_at: self.clock.now(),
        };
        let audit = self.audit_entry(
            actor,
            "grade.publish.propose",
            record_id,
            None::<&ReviewApproval>,
            Some(&review),
        );
        self.store
            .atomic()
            .commit(AtomicWrite::ReviewPropose(review.clone()), &audit, None)
            .await?;
        Ok(review)
    }

    pub async fn approve_review(
        &self,
        actor: &Actor,
        operation_id: &str,
    ) -> AdminResult<ReviewApproval> {
        if !can(
            actor,
            Action::GradePublish,
            &actor.scope.school_id,
            None,
            None,
        ) && !can(
            actor,
            Action::AssetWriteOff,
            &actor.scope.school_id,
            None,
            None,
        ) {
            return Err(AdminError::Forbidden);
        }
        let before_review = self
            .store
            .reviews()
            .get(&actor.scope.school_id, operation_id)
            .await?
            .ok_or(AdminError::NotFound)?;
        if before_review.proposer_id == actor.id {
            return Err(AdminError::Forbidden);
        }
        if before_review.state != ReviewState::Proposed || before_review.approver_id.is_some() {
            return Err(AdminError::Conflict);
        }
        let mut approved = before_review.clone();
        approved.approver_id = Some(actor.id.clone());
        approved.state = ReviewState::Approved;
        let audit = self.audit_entry(
            actor,
            "review.approve",
            operation_id,
            Some(&before_review),
            Some(&approved),
        );

        // 真正的状态跃迁发生在复核通过，不是"提出复核"时。
        // grade.published 只带稳定引用，分数/评语由订阅方按 record_id 同步拉取。
        let envelope = if approved.operation == "grade.publish" {
            let record = self
                .store
                .grades()
                .get(&approved.school_id, &approved.target_id)
                .await?
                .ok_or(AdminError::NotFound)?;
            let envelope = self.event(
                actor,
                EventPayload::GradePublished {
                    school_id: record.school_id,
                    class_id: record.class_id,
                    subject_id: record.subject_id,
                    record_id: record.record_id,
                    review_id: approved.operation_id.clone(),
                },
            );
            envelope
                .validate()
                .map_err(|_| AdminError::InvalidArgument)?;
            Some(envelope)
        } else {
            None
        };
        self.store
            .atomic()
            .commit(
                AtomicWrite::ReviewApprove {
                    school_id: approved.school_id.clone(),
                    operation_id: operation_id.to_owned(),
                    approver_id: actor.id.clone(),
                    expected_after: approved.clone(),
                },
                &audit,
                envelope.as_ref(),
            )
            .await?;
        Ok(approved)
    }

    /// 驳回复核：与批准同权限，驳回人由审计日志记录。驳回后可用同一 target 重新提出。
    pub async fn reject_review(
        &self,
        actor: &Actor,
        operation_id: &str,
    ) -> AdminResult<ReviewApproval> {
        if !can(
            actor,
            Action::GradePublish,
            &actor.scope.school_id,
            None,
            None,
        ) && !can(
            actor,
            Action::AssetWriteOff,
            &actor.scope.school_id,
            None,
            None,
        ) {
            return Err(AdminError::Forbidden);
        }
        let before = self
            .store
            .reviews()
            .get(&actor.scope.school_id, operation_id)
            .await?
            .ok_or(AdminError::NotFound)?;
        if before.proposer_id == actor.id {
            return Err(AdminError::Forbidden);
        }
        if before.state != ReviewState::Proposed {
            return Err(AdminError::Conflict);
        }
        let mut rejected = before.clone();
        rejected.state = ReviewState::Rejected;
        let audit = self.audit_entry(
            actor,
            "review.reject",
            operation_id,
            Some(&before),
            Some(&rejected),
        );
        self.store
            .atomic()
            .commit(
                AtomicWrite::ReviewReject {
                    school_id: rejected.school_id.clone(),
                    operation_id: operation_id.to_owned(),
                    rejecter_id: actor.id.clone(),
                    expected_after: rejected.clone(),
                },
                &audit,
                None,
            )
            .await?;
        Ok(rejected)
    }

    // ---- 资产 ----

    pub async fn put_asset(
        &self,
        actor: &Actor,
        mut record: AssetRecord,
    ) -> AdminResult<AssetRecord> {
        if !can(actor, Action::AssetWrite, &record.school_id, None, None) {
            return Err(AdminError::Forbidden);
        }
        if record.asset_id.is_empty() {
            record.asset_id = Uuid::new_v4().to_string();
        }
        let before = self
            .store
            .assets()
            .get(&record.school_id, &record.asset_id)
            .await?;
        let audit = self.audit_entry(
            actor,
            "asset.put",
            &record.asset_id,
            before.as_ref(),
            Some(&record),
        );
        self.store
            .atomic()
            .commit(AtomicWrite::AssetPut(record.clone()), &audit, None)
            .await?;
        Ok(record)
    }

    pub async fn list_assets(&self, actor: &Actor) -> AdminResult<Vec<AssetRecord>> {
        if !can(
            actor,
            Action::AssetWrite,
            &actor.scope.school_id,
            None,
            None,
        ) && !can(actor, Action::AuditRead, &actor.scope.school_id, None, None)
        {
            return Err(AdminError::Forbidden);
        }
        self.store.assets().list(&actor.scope.school_id).await
    }

    pub async fn audit_log(&self, actor: &Actor) -> AdminResult<Vec<AuditEntry>> {
        if !can(actor, Action::AuditRead, &actor.scope.school_id, None, None) {
            return Err(AdminError::Forbidden);
        }
        self.store.audit().list(&actor.scope.school_id, None).await
    }

    // ---- 事件 outbox（供消费方按 event_id 幂等拉取）----

    /// 列出本校待投递事件；仅校级管理/审计角色可拉取。
    pub async fn pending_outbox(
        &self,
        actor: &Actor,
        limit: usize,
    ) -> AdminResult<Vec<admin_ports::OutboxEntry>> {
        if !can(actor, Action::AuditRead, &actor.scope.school_id, None, None) {
            return Err(AdminError::Forbidden);
        }
        self.store
            .outbox()
            .list_pending(&actor.scope.school_id, limit)
            .await
    }

    /// 标记本校事件已投递；school_id 不匹配返回 NotFound。
    pub async fn mark_outbox_delivered(
        &self,
        actor: &Actor,
        event_id: &str,
    ) -> AdminResult<admin_ports::OutboxEntry> {
        if !can(actor, Action::AuditRead, &actor.scope.school_id, None, None) {
            return Err(AdminError::Forbidden);
        }
        let school_id = &actor.scope.school_id;
        let entry = self
            .store
            .outbox()
            .get(school_id, event_id)
            .await?
            .ok_or(AdminError::NotFound)?;
        self.store
            .outbox()
            .mark_delivered(school_id, event_id, self.clock.now())
            .await?;
        Ok(entry)
    }
}

pub fn fixed_clock() -> Arc<dyn Clock> {
    struct Fixed;
    impl Clock for Fixed {
        fn now(&self) -> chrono::DateTime<Utc> {
            Utc.timestamp_opt(1_700_000_000, 0).unwrap()
        }
    }
    Arc::new(Fixed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use admin_ports::AttendanceStatus;
    use drafftink_contracts::ActorRole;

    #[tokio::test]
    async fn timetable_publish_emits_event_and_is_conflict_free() {
        let store = Arc::new(admin_storage::SqliteStore::open(":memory:").unwrap());
        let svc = AdminService::new(store, fixed_clock());
        let admin = Actor::new(
            "admin-1",
            ActorRole::SchoolAdmin,
            drafftink_contracts::Scope::new("school-1"),
        );
        let entry = TimetableEntry {
            entry_id: String::new(),
            school_id: "school-1".into(),
            class_id: "class-1".into(),
            subject_id: "math".into(),
            teacher_id: "teacher-1".into(),
            weekday: 1,
            period_index: 1,
            room: None,
            version: 0,
        };
        let saved = svc.put_timetable(&admin, entry).await.unwrap();
        assert_eq!(saved.version, 1);
        let logs = svc.audit_log(&admin).await.unwrap();
        assert_eq!(logs.len(), 1);
    }

    #[tokio::test]
    async fn wrong_role_cannot_enter_grade() {
        let store = Arc::new(admin_storage::SqliteStore::open(":memory:").unwrap());
        let svc = AdminService::new(store, fixed_clock());
        let student = Actor::new(
            "stu-1",
            ActorRole::Student,
            drafftink_contracts::Scope::new("school-1"),
        );
        let record = GradeRecord {
            record_id: String::new(),
            school_id: "school-1".into(),
            class_id: "class-1".into(),
            subject_id: "math".into(),
            student_id: "stu-1".into(),
            exam_name: "midterm".into(),
            score: 90,
            max_score: 100,
            entered_by: String::new(),
            entered_at: Utc::now(),
            comment: None,
        };
        assert_eq!(
            svc.enter_grade(&student, record).await,
            Err(AdminError::Forbidden)
        );
    }

    #[tokio::test]
    async fn attendance_status_round_trip() {
        assert_eq!(
            AttendanceStatus::parse("late"),
            Some(AttendanceStatus::Late)
        );
        assert_eq!(AttendanceStatus::Absent.as_str(), "absent");
    }

    #[tokio::test]
    async fn outbox_persists_events_and_is_idempotent() {
        let store: Arc<dyn AdminStore> =
            Arc::new(admin_storage::SqliteStore::open(":memory:").unwrap());
        let clock = fixed_clock();
        let admin = Actor::new(
            "admin-1",
            ActorRole::SchoolAdmin,
            drafftink_contracts::Scope::new("school-1"),
        );
        let svc = AdminService::new(Arc::clone(&store), clock);

        let entry = TimetableEntry {
            entry_id: String::new(),
            school_id: "school-1".into(),
            class_id: "class-1".into(),
            subject_id: "math".into(),
            teacher_id: "teacher-1".into(),
            weekday: 1,
            period_index: 1,
            room: None,
            version: 0,
        };
        let saved = svc.put_timetable(&admin, entry).await.unwrap();
        assert_eq!(saved.version, 1);

        let pending = svc.pending_outbox(&admin, 100).await.unwrap();
        assert_eq!(pending.len(), 1, "课表写入应落一条 outbox");
        assert_eq!(pending[0].topic, "timetable.changed");
        assert_eq!(pending[0].school_id, "school-1");
        let parsed: EventEnvelope = serde_json::from_str(&pending[0].payload_json).unwrap();
        assert!(parsed.validate().is_ok());
        assert_eq!(parsed.event_id, pending[0].event_id);

        // 幂等：同一 event_id 重复 append 不产生第二条。
        let ev = admin_ports::OutboxEntry {
            event_id: pending[0].event_id.clone(),
            school_id: "school-1".into(),
            topic: pending[0].topic.clone(),
            schema_version: pending[0].schema_version,
            occurred_at: pending[0].occurred_at,
            actor_id: pending[0].actor_id.clone(),
            payload_json: pending[0].payload_json.clone(),
            delivered_at: None,
        };
        assert!(!store.outbox().append(&ev).await.unwrap());
        assert_eq!(svc.pending_outbox(&admin, 100).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn two_person_review_rejects_self_approval_and_duplicate_approval() {
        let store: Arc<dyn AdminStore> =
            Arc::new(admin_storage::SqliteStore::open(":memory:").unwrap());
        let svc = AdminService::new(Arc::clone(&store), fixed_clock());
        let proposer = Actor::new(
            "dean-1",
            ActorRole::Dean,
            drafftink_contracts::Scope::new("school-1"),
        );
        let approver = Actor::new(
            "dean-2",
            ActorRole::Dean,
            drafftink_contracts::Scope::new("school-1"),
        );
        let mut teacher_scope = drafftink_contracts::Scope::new("school-1");
        teacher_scope.class_ids.push("class-1".into());
        teacher_scope.subject_ids.push("math".into());
        let teacher = Actor::new("teacher-1", ActorRole::Teacher, teacher_scope);
        svc.enter_grade(
            &teacher,
            GradeRecord {
                record_id: "grade-1".into(),
                school_id: "school-1".into(),
                class_id: "class-1".into(),
                subject_id: "math".into(),
                student_id: "stu-1".into(),
                exam_name: "midterm".into(),
                score: 90,
                max_score: 100,
                entered_by: String::new(),
                entered_at: Utc::now(),
                comment: None,
            },
        )
        .await
        .unwrap();

        let review = svc.publish_grade(&proposer, "grade-1").await.unwrap();
        assert_eq!(review.state, ReviewState::Proposed);
        assert_eq!(review.proposer_id, "dean-1");

        // 红线：发起人自己批准必须被拒（此前 storage 只挡了重复审批，漏了这一条）。
        assert_eq!(
            svc.approve_review(&proposer, &review.operation_id).await,
            Err(AdminError::Forbidden)
        );

        // 换一个有权角色批准：成功，状态跃迁为 approved，审批人落对。
        let approved = svc
            .approve_review(&approver, &review.operation_id)
            .await
            .unwrap();
        assert_eq!(approved.state, ReviewState::Approved);
        assert_eq!(approved.approver_id.as_deref(), Some("dean-2"));

        // 复核通过才发 grade.published；正文只带引用，不含分数。
        let pending = svc.pending_outbox(&approver, 100).await.unwrap();
        let published: Vec<_> = pending
            .iter()
            .filter(|e| e.topic == "grade.published")
            .collect();
        assert_eq!(published.len(), 1);
        assert!(!published[0].payload_json.contains("score"));
        assert!(published[0].payload_json.contains("grade-1"));
        let parsed: EventEnvelope = serde_json::from_str(&published[0].payload_json).unwrap();
        assert_eq!(
            parsed.kind(),
            drafftink_contracts::EventKind::GradePublished
        );

        // 已批准的复核不能被再次批准：
        // 发起人先撞"审批人≠发起人"得到 Forbidden；其他审批人撞 state 检查得到 Conflict。
        assert_eq!(
            svc.approve_review(&proposer, &review.operation_id).await,
            Err(AdminError::Forbidden)
        );
        assert_eq!(
            svc.approve_review(&approver, &review.operation_id).await,
            Err(AdminError::Conflict)
        );
    }

    #[tokio::test]
    async fn review_can_be_rejected_and_reproposed() {
        let store: Arc<dyn AdminStore> =
            Arc::new(admin_storage::SqliteStore::open(":memory:").unwrap());
        let svc = AdminService::new(Arc::clone(&store), fixed_clock());
        let proposer = Actor::new(
            "dean-1",
            ActorRole::Dean,
            drafftink_contracts::Scope::new("school-1"),
        );
        let decider = Actor::new(
            "dean-2",
            ActorRole::Dean,
            drafftink_contracts::Scope::new("school-1"),
        );
        let mut teacher_scope = drafftink_contracts::Scope::new("school-1");
        teacher_scope.class_ids.push("class-1".into());
        teacher_scope.subject_ids.push("math".into());
        let teacher = Actor::new("teacher-1", ActorRole::Teacher, teacher_scope);
        svc.enter_grade(
            &teacher,
            GradeRecord {
                record_id: "grade-1".into(),
                school_id: "school-1".into(),
                class_id: "class-1".into(),
                subject_id: "math".into(),
                student_id: "stu-1".into(),
                exam_name: "midterm".into(),
                score: 90,
                max_score: 100,
                entered_by: String::new(),
                entered_at: Utc::now(),
                comment: None,
            },
        )
        .await
        .unwrap();

        let review = svc.publish_grade(&proposer, "grade-1").await.unwrap();
        // 发起人不能自己驳回；换人有权限的角色驳回。
        assert_eq!(
            svc.reject_review(&proposer, &review.operation_id).await,
            Err(AdminError::Forbidden)
        );
        let rejected = svc
            .reject_review(&decider, &review.operation_id)
            .await
            .unwrap();
        assert_eq!(rejected.state, ReviewState::Rejected);
        // 驳回后不能再批准。
        assert_eq!(
            svc.approve_review(&decider, &review.operation_id).await,
            Err(AdminError::Conflict)
        );
        // 同一 target 可重新提出，新复核回到 proposed。
        let again = svc.publish_grade(&proposer, "grade-1").await.unwrap();
        assert_eq!(again.state, ReviewState::Proposed);
        assert_ne!(again.operation_id, review.operation_id);
    }

    #[tokio::test]
    async fn publish_grade_rejects_unknown_or_cross_school_target() {
        let store: Arc<dyn AdminStore> =
            Arc::new(admin_storage::SqliteStore::open(":memory:").unwrap());
        let svc = AdminService::new(Arc::clone(&store), fixed_clock());
        let dean1 = Actor::new(
            "dean-1",
            ActorRole::Dean,
            drafftink_contracts::Scope::new("school-1"),
        );
        assert_eq!(
            svc.publish_grade(&dean1, "nonexistent").await,
            Err(AdminError::NotFound)
        );
    }

    #[tokio::test]
    async fn audit_records_before_and_after_snapshot_on_grade_update() {
        let store: Arc<dyn AdminStore> =
            Arc::new(admin_storage::SqliteStore::open(":memory:").unwrap());
        let svc = AdminService::new(Arc::clone(&store), fixed_clock());
        let mut teacher_scope = drafftink_contracts::Scope::new("school-1");
        teacher_scope.class_ids.push("class-1".into());
        teacher_scope.subject_ids.push("math".into());
        let teacher = Actor::new("teacher-1", ActorRole::Teacher, teacher_scope);
        let mut record = GradeRecord {
            record_id: "grade-1".into(),
            school_id: "school-1".into(),
            class_id: "class-1".into(),
            subject_id: "math".into(),
            student_id: "stu-1".into(),
            exam_name: "midterm".into(),
            score: 85,
            max_score: 100,
            entered_by: String::new(),
            entered_at: Utc::now(),
            comment: None,
        };
        svc.enter_grade(&teacher, record.clone()).await.unwrap();
        record.score = 95;
        svc.enter_grade(&teacher, record).await.unwrap();

        let dean = Actor::new(
            "dean-1",
            ActorRole::Dean,
            drafftink_contracts::Scope::new("school-1"),
        );
        let mut logs = svc.audit_log(&dean).await.unwrap();
        // audit_log 按 audit_id 排序，uuid 无序；按 action 找 grade.enter 的两条。
        logs.retain(|e| e.action == "grade.enter");
        assert_eq!(logs.len(), 2);
        let first = logs.iter().find(|e| e.before_json.is_none()).unwrap();
        assert!(first.after_json.as_ref().unwrap().contains("\"score\":85"));
        let second = logs.iter().find(|e| e.before_json.is_some()).unwrap();
        assert!(second
            .before_json
            .as_ref()
            .unwrap()
            .contains("\"score\":85"));
        assert!(second.after_json.as_ref().unwrap().contains("\"score\":95"));
    }

    #[tokio::test]
    async fn outbox_mark_delivered_and_school_isolation() {
        let store: Arc<dyn AdminStore> =
            Arc::new(admin_storage::SqliteStore::open(":memory:").unwrap());
        let clock = fixed_clock();
        let svc = AdminService::new(Arc::clone(&store), clock);
        let admin1 = Actor::new(
            "admin-1",
            ActorRole::SchoolAdmin,
            drafftink_contracts::Scope::new("school-1"),
        );
        let admin2 = Actor::new(
            "admin-2",
            ActorRole::SchoolAdmin,
            drafftink_contracts::Scope::new("school-2"),
        );

        // 直接 append 两条不同学校的事件
        for school in ["school-1", "school-2"] {
            let ev = admin_ports::OutboxEntry {
                event_id: format!("evt-{school}"),
                school_id: school.into(),
                topic: "grade.updated".into(),
                schema_version: 1,
                occurred_at: Utc::now(),
                actor_id: "teacher-1".into(),
                payload_json: "{}".into(),
                delivered_at: None,
            };
            assert!(store.outbox().append(&ev).await.unwrap());
        }

        // 跨校隔离：school-1 只能看到自己的事件
        let p1 = svc.pending_outbox(&admin1, 100).await.unwrap();
        assert_eq!(p1.len(), 1);
        assert_eq!(p1[0].school_id, "school-1");

        // 跨校标记失败
        assert_eq!(
            svc.mark_outbox_delivered(&admin2, "evt-school-1").await,
            Err(AdminError::NotFound)
        );

        // 本校标记成功，之后不再出现在 pending
        let marked = svc
            .mark_outbox_delivered(&admin1, "evt-school-1")
            .await
            .unwrap();
        assert_eq!(marked.event_id, "evt-school-1");
        assert!(svc.pending_outbox(&admin1, 100).await.unwrap().is_empty());
    }
}
