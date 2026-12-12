//! admin-core：行政域业务编排。依赖 ports traits 与 domain 纯函数，零 FFI / 零具体 I/O。
//! 时间由 Clock 注入；所有写操作先过四道闸门中的「动作权限 + 数据域」，再落库，最后写审计/发事件。

use std::sync::Arc;

use admin_domain::{can, timetable_conflict, valid_score, Action};
use admin_ports::{
    AdminError, AdminResult, AdminStore, AssetRecord, AttendanceRecord, AuditEntry, Clock,
    EventPublisher, GradeQuery, GradeRecord, ReviewApproval, TimetableEntry, TimetableQuery,
};
use chrono::{TimeZone, Utc};
use drafftink_contracts::{Actor, EventEnvelope, EventPayload, SCHEMA_VERSION};
use uuid::Uuid;

pub struct AdminService {
    store: Arc<dyn AdminStore>,
    events: Arc<dyn EventPublisher>,
    clock: Arc<dyn Clock>,
}

impl AdminService {
    pub fn new(
        store: Arc<dyn AdminStore>,
        events: Arc<dyn EventPublisher>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            store,
            events,
            clock,
        }
    }

    async fn audit(&self, actor: &Actor, action: &str, target_id: &str) -> AdminResult<()> {
        let entry = AuditEntry {
            audit_id: Uuid::new_v4().to_string(),
            school_id: actor.scope.school_id.clone(),
            actor_id: actor.id.clone(),
            action: action.to_owned(),
            target_id: target_id.to_owned(),
            occurred_at: self.clock.now(),
        };
        self.store.audit().append(&entry).await
    }

    fn event(&self, actor: &Actor, payload: EventPayload) -> EventEnvelope {
        EventEnvelope {
            event_id: Uuid::new_v4().to_string(),
            schema_version: SCHEMA_VERSION,
            occurred_at: self.clock.now(),
            actor: actor.clone(),
            payload,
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
        self.store.timetables().put(&entry).await?;
        self.audit(actor, "timetable.put", &entry.entry_id).await?;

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
        self.events.publish(envelope).await?;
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
        record.marked_by = actor.id.clone();
        record.marked_at = self.clock.now();
        self.store.attendance().put(&record).await?;
        self.audit(actor, "attendance.mark", &record.record_id)
            .await?;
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
        self.events.publish(envelope).await?;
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
        record.entered_by = actor.id.clone();
        record.entered_at = self.clock.now();
        self.store.grades().put(&record).await?;
        self.audit(actor, "grade.enter", &record.record_id).await?;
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
        self.events.publish(envelope).await?;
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
        let review = ReviewApproval {
            operation_id: Uuid::new_v4().to_string(),
            school_id: actor.scope.school_id.clone(),
            operation: "grade.publish".to_owned(),
            target_id: record_id.to_owned(),
            proposer_id: actor.id.clone(),
            approver_id: None,
            state: "proposed".to_owned(),
            created_at: self.clock.now(),
        };
        self.store.reviews().propose(&review).await?;
        self.audit(actor, "grade.publish.propose", record_id)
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
        let approved = self
            .store
            .reviews()
            .approve(&actor.scope.school_id, operation_id, &actor.id)
            .await?;
        self.audit(actor, "review.approve", operation_id).await?;
        Ok(approved)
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
        self.store.assets().put(&record).await?;
        self.audit(actor, "asset.put", &record.asset_id).await?;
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
}

/// 测试用事件发布器：记录事件数，不落库。
#[derive(Default)]
pub struct RecordingEvents {
    count: std::sync::atomic::AtomicUsize,
}

impl RecordingEvents {
    pub fn count(&self) -> usize {
        self.count.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[async_trait::async_trait]
impl EventPublisher for RecordingEvents {
    async fn publish(&self, event: EventEnvelope) -> AdminResult<()> {
        event.validate().map_err(|_| AdminError::InvalidArgument)?;
        self.count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(())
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
        let events = Arc::new(RecordingEvents::default());
        let svc = AdminService::new(store, events.clone(), fixed_clock());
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
        assert_eq!(events.count(), 1);
    }

    #[tokio::test]
    async fn wrong_role_cannot_enter_grade() {
        let store = Arc::new(admin_storage::SqliteStore::open(":memory:").unwrap());
        let svc = AdminService::new(store, Arc::new(RecordingEvents::default()), fixed_clock());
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
}
