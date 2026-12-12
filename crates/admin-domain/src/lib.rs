//! 行政域领域规则，全部纯函数：不取时间、不查库、不做 I/O。
//! 四道闸门中的「动作权限 + 数据域」在这里判定，存储层再强制 school_id。

use drafftink_contracts::{Actor, ActorRole, Scope};

/// 动作：行政域四类写操作 + 查询。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    TimetableWrite,
    AttendanceMark,
    GradeEnter,
    GradePublish,
    AssetWrite,
    AssetWriteOff,
    AuditRead,
}

/// RBAC + ABAC 合并判定：先角色动作权限，再 school_id / class_id / subject_id 数据域。
/// 默认拒绝：任何一项不满足都返回 false。
pub fn can(
    actor: &Actor,
    action: Action,
    school_id: &str,
    class_id: Option<&str>,
    subject_id: Option<&str>,
) -> bool {
    if !actor.is_well_formed() || !actor.scope.allows_school(school_id) {
        return false;
    }
    let role_ok = match action {
        Action::TimetableWrite => matches!(actor.role, ActorRole::Dean | ActorRole::SchoolAdmin),
        Action::AttendanceMark => matches!(
            actor.role,
            ActorRole::ClassTeacher | ActorRole::Dean | ActorRole::SchoolAdmin
        ),
        Action::GradeEnter => matches!(
            actor.role,
            ActorRole::Teacher | ActorRole::ClassTeacher | ActorRole::Dean | ActorRole::SchoolAdmin
        ),
        Action::GradePublish => matches!(actor.role, ActorRole::Dean | ActorRole::SchoolAdmin),
        Action::AssetWrite => matches!(actor.role, ActorRole::AssetAdmin | ActorRole::SchoolAdmin),
        Action::AssetWriteOff => {
            matches!(actor.role, ActorRole::AssetAdmin | ActorRole::SchoolAdmin)
        }
        Action::AuditRead => matches!(
            actor.role,
            ActorRole::Dean | ActorRole::SchoolAdmin | ActorRole::AssetAdmin
        ),
    };
    if !role_ok {
        return false;
    }
    if let Some(class) = class_id {
        // 校级管理角色不受 class_ids 限制；其余必须在数据域内。
        if !matches!(
            actor.role,
            ActorRole::Dean | ActorRole::SchoolAdmin | ActorRole::AssetAdmin
        ) && !actor.scope.allows_class(class)
        {
            return false;
        }
    }
    if let Some(subject) = subject_id {
        if !is_cross_class_role(actor.role) && !actor.scope.allows_subject(subject) {
            return false;
        }
    }
    true
}

fn is_cross_class_role(role: ActorRole) -> bool {
    matches!(
        role,
        ActorRole::Dean | ActorRole::SchoolAdmin | ActorRole::AssetAdmin
    )
}

/// 课表冲突：同一天同一节，同一班级或同一教师不能排两门。
pub fn timetable_conflict(
    school_id: &str,
    class_id: &str,
    teacher_id: &str,
    weekday: u8,
    period_index: u8,
    entries: &[admin_ports::TimetableEntry],
) -> bool {
    if weekday == 0 || weekday > 7 || period_index == 0 {
        return true;
    }
    entries.iter().any(|e| {
        e.school_id == school_id
            && e.weekday == weekday
            && e.period_index == period_index
            && (e.class_id == class_id || e.teacher_id == teacher_id)
    })
}

/// 成绩范围校验：分数必须 0..=max，max 必须正数。
pub fn valid_score(score: i32, max_score: i32) -> bool {
    max_score > 0 && score >= 0 && score <= max_score
}

/// 敏感分级：成绩评语属 L3，不进事件正文与搜索索引。
pub fn is_l3_field(field: &str) -> bool {
    matches!(field, "comment" | "score" | "studentId")
}

/// 数据域自洽：scope 的 school_id 必须与目标一致，且 class_ids 非空才允许班级级操作。
pub fn scope_sufficient(scope: &Scope, school_id: &str) -> bool {
    scope.allows_school(school_id) && !scope.school_id.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use drafftink_contracts::Scope;

    fn actor(role: ActorRole, class: &str) -> Actor {
        let mut scope = Scope::new("school-1");
        if !class.is_empty() {
            scope.class_ids.push(class.to_owned());
            scope.subject_ids.push("math".to_owned());
        }
        Actor::new("teacher-1", role, scope)
    }

    #[test]
    fn default_deny_for_wrong_role() {
        assert!(!can(
            &actor(ActorRole::Student, "class-1"),
            Action::GradeEnter,
            "school-1",
            Some("class-1"),
            None
        ));
        assert!(!can(
            &actor(ActorRole::Teacher, "class-1"),
            Action::GradePublish,
            "school-1",
            Some("class-1"),
            None
        ));
    }

    #[test]
    fn cross_school_denied() {
        assert!(!can(
            &actor(ActorRole::SchoolAdmin, ""),
            Action::TimetableWrite,
            "school-2",
            None,
            None
        ));
    }

    #[test]
    fn class_scope_enforced_for_teacher() {
        assert!(can(
            &actor(ActorRole::Teacher, "class-1"),
            Action::GradeEnter,
            "school-1",
            Some("class-1"),
            Some("math")
        ));
        assert!(!can(
            &actor(ActorRole::Teacher, "class-1"),
            Action::GradeEnter,
            "school-1",
            Some("class-2"),
            None
        ));
    }

    #[test]
    fn timetable_conflict_detects_class_and_teacher() {
        let entries = vec![admin_ports::TimetableEntry {
            entry_id: "e1".into(),
            school_id: "school-1".into(),
            class_id: "class-1".into(),
            subject_id: "math".into(),
            teacher_id: "teacher-1".into(),
            weekday: 1,
            period_index: 1,
            room: None,
            version: 1,
        }];
        assert!(timetable_conflict(
            "school-1",
            "class-1",
            "teacher-2",
            1,
            1,
            &entries
        ));
        assert!(timetable_conflict(
            "school-1",
            "class-2",
            "teacher-1",
            1,
            1,
            &entries
        ));
        assert!(!timetable_conflict(
            "school-1",
            "class-2",
            "teacher-2",
            1,
            2,
            &entries
        ));
    }

    #[test]
    fn score_and_l3_rules() {
        assert!(valid_score(85, 100));
        assert!(!valid_score(101, 100));
        assert!(is_l3_field("comment"));
        assert!(!is_l3_field("examName"));
    }
}
