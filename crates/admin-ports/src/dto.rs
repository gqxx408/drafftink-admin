//! 行政域 DTO。字段 camelCase，与契约一致。
//! 所有实体都带 school_id；class_id / subject_id 为稳定字符串，不使用自增主键做跨产品引用。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// L2 课表时段：一天内的第几节 + 起止时间。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Period {
    pub index: u8,
    pub start: String,
    pub end: String,
}

/// L2 课表条目，是行政域主数据：考勤与成绩都引用它。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimetableEntry {
    pub entry_id: String,
    pub school_id: String,
    pub class_id: String,
    pub subject_id: String,
    pub teacher_id: String,
    pub weekday: u8,
    pub period_index: u8,
    pub room: Option<String>,
    pub version: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TimetableQuery {
    pub school_id: String,
    pub class_id: Option<String>,
}

/// L2 考勤状态机：present / late / absent / leave，只有教师或管理员可改。
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AttendanceStatus {
    Present,
    Late,
    Absent,
    Leave,
}

impl AttendanceStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Present => "present",
            Self::Late => "late",
            Self::Absent => "absent",
            Self::Leave => "leave",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "present" => Some(Self::Present),
            "late" => Some(Self::Late),
            "absent" => Some(Self::Absent),
            "leave" => Some(Self::Leave),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AttendanceRecord {
    pub record_id: String,
    pub school_id: String,
    pub class_id: String,
    pub student_id: String,
    pub day: String,
    pub period_index: u8,
    pub status: AttendanceStatus,
    pub marked_by: String,
    pub marked_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AttendanceQuery {
    pub school_id: String,
    pub class_id: String,
    pub day: String,
}

/// L3 成绩录入：原始分数 + 满分，领域层负责校验范围。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GradeRecord {
    pub record_id: String,
    pub school_id: String,
    pub class_id: String,
    pub subject_id: String,
    pub student_id: String,
    pub exam_name: String,
    pub score: i32,
    pub max_score: i32,
    pub entered_by: String,
    pub entered_at: DateTime<Utc>,
    /// L3：评语字段单独存储，不进搜索索引与事件正文。
    pub comment: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct GradeQuery {
    pub school_id: String,
    pub class_id: String,
    pub subject_id: Option<String>,
}

/// L1 资产台账。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AssetRecord {
    pub asset_id: String,
    pub school_id: String,
    pub name: String,
    pub category: String,
    pub location: String,
    pub custodian_id: String,
    pub checked_at: Option<DateTime<Utc>>,
}

/// 审计日志：append-only，只增不改不删。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    pub audit_id: String,
    pub school_id: String,
    pub actor_id: String,
    pub action: String,
    pub target_id: String,
    pub occurred_at: DateTime<Utc>,
    /// 变更前记录快照（JSON）；None 表示新建或无法取得旧值。
    pub before_json: Option<String>,
    /// 变更后记录快照（JSON）；None 表示删除类操作。
    pub after_json: Option<String>,
}

/// 复核状态机：提出 → 批准 / 驳回。wire 值保持 snake_case，与旧库字符串兼容。
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReviewState {
    #[default]
    Proposed,
    Approved,
    Rejected,
}

impl ReviewState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Proposed => "proposed",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
        }
    }
}

/// 双人复核：成绩发布与资产核销必须两人。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewApproval {
    pub operation_id: String,
    pub school_id: String,
    pub operation: String,
    pub target_id: String,
    pub proposer_id: String,
    pub approver_id: Option<String>,
    pub state: ReviewState,
    pub created_at: DateTime<Utc>,
}

/// 事件 outbox 条目。append-only：只追加，投递后仅更新 delivered_at。
/// payload_json 是 EventEnvelope 的 serde_json 表示，消费方按契约反序列化。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OutboxEntry {
    pub event_id: String,
    pub school_id: String,
    pub topic: String,
    pub schema_version: u32,
    pub occurred_at: DateTime<Utc>,
    pub actor_id: String,
    pub payload_json: String,
    pub delivered_at: Option<DateTime<Utc>>,
}
