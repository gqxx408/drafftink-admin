//! admin-api：axum 路由 + 网页控制面板静态托管。
//! 身份复用 drafftink-id 的 TokenService（同机读取 KeyRing），aud 固定 admin。
//! 网页端只调本 API；所有业务规则在 domain/core，本层只做参数解析与错误映射。

use std::sync::Arc;

use admin_core::{AdminService, OutboxEventPublisher};
use admin_ports::{
    AdminError, AdminResult, AssetRecord, AttendanceQuery, AttendanceRecord, AttendanceStatus,
    AuditEntry, GradeQuery, GradeRecord, OutboxEntry, ReviewApproval, SystemClock, TimetableEntry,
    TimetableQuery,
};
use admin_storage::SqliteStore;
use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Json, Response},
    routing::{get, post},
    Router,
};
use drafftink_contracts::Actor;
use drafftink_id::{KeyRing, TokenService};
use serde::Deserialize;

pub mod config;

pub use config::Config;

#[derive(Clone)]
pub struct AppState {
    pub service: Arc<AdminService>,
    pub tokens: Arc<TokenService>,
    pub audience: String,
}

impl AppState {
    pub fn new(service: Arc<AdminService>, tokens: Arc<TokenService>, audience: String) -> Self {
        Self {
            service,
            tokens,
            audience,
        }
    }
}

fn bearer(headers: &HeaderMap) -> AdminResult<String> {
    let raw = headers
        .get(header::AUTHORIZATION)
        .ok_or(AdminError::Unauthorized)?
        .to_str()
        .map_err(|_| AdminError::Unauthorized)?;
    raw.strip_prefix("Bearer ")
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .ok_or(AdminError::Unauthorized)
}

fn actor(headers: &HeaderMap, state: &AppState) -> AdminResult<Actor> {
    let token = bearer(headers)?;
    state
        .tokens
        .verify_access(&token, &state.audience)
        .map_err(|_| AdminError::Unauthorized)
}

/// 稳定错误码 → HTTP 状态。消息只给人看，程序按 code 分支。
pub fn status_for(err: AdminError) -> StatusCode {
    match err {
        AdminError::InvalidArgument => StatusCode::BAD_REQUEST,
        AdminError::Unauthorized => StatusCode::UNAUTHORIZED,
        AdminError::Forbidden => StatusCode::FORBIDDEN,
        AdminError::NotFound => StatusCode::NOT_FOUND,
        AdminError::Conflict => StatusCode::CONFLICT,
        AdminError::Storage | AdminError::Internal => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

/// 新类型包装，绕开 orphan rule：外部 AdminError 不能直接实现 IntoResponse。
pub struct ApiError(pub AdminError);

impl From<AdminError> for ApiError {
    fn from(e: AdminError) -> Self {
        Self(e)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let code = self.0.code();
        let message = self.0.to_string();
        let status = status_for(self.0);
        let body = serde_json::json!({ "error": { "code": code, "message": message } });
        (status, Json(body)).into_response()
    }
}

type ApiResult<T> = Result<T, ApiError>;

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok", "service": "drafftink-admin" }))
}

async fn discovery(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "issuer": "drafftink-id",
        "audience": state.audience,
        "algorithm": "RS256",
        "modules": ["timetable", "attendance", "grade", "asset"],
    }))
}

// ---- 课表 ----

async fn list_timetable(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<TimetableQuery>,
) -> ApiResult<Json<Vec<TimetableEntry>>> {
    let actor = actor(&headers, &state)?;
    Ok(Json(state.service.list_timetable(&actor, query).await?))
}

async fn put_timetable(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(entry): Json<TimetableEntry>,
) -> ApiResult<Json<TimetableEntry>> {
    let actor = actor(&headers, &state)?;
    Ok(Json(state.service.put_timetable(&actor, entry).await?))
}

// ---- 考勤 ----

async fn list_attendance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AttendanceQuery>,
) -> ApiResult<Json<Vec<AttendanceRecord>>> {
    let actor = actor(&headers, &state)?;
    Ok(Json(state.service.list_attendance(&actor, query).await?))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MarkAttendanceRequest {
    school_id: String,
    class_id: String,
    student_id: String,
    day: String,
    period_index: u8,
    status: String,
}

async fn mark_attendance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<MarkAttendanceRequest>,
) -> ApiResult<Json<AttendanceRecord>> {
    let actor = actor(&headers, &state)?;
    let status =
        AttendanceStatus::parse(&req.status).ok_or(ApiError(AdminError::InvalidArgument))?;
    let record = AttendanceRecord {
        record_id: String::new(),
        school_id: req.school_id,
        class_id: req.class_id,
        student_id: req.student_id,
        day: req.day,
        period_index: req.period_index,
        status,
        marked_by: String::new(),
        marked_at: chrono::Utc::now(),
    };
    Ok(Json(state.service.mark_attendance(&actor, record).await?))
}

// ---- 成绩 ----

async fn list_grades(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<GradeQuery>,
) -> ApiResult<Json<Vec<GradeRecord>>> {
    let actor = actor(&headers, &state)?;
    Ok(Json(state.service.list_grades(&actor, query).await?))
}

async fn put_grade(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(record): Json<GradeRecord>,
) -> ApiResult<Json<GradeRecord>> {
    let actor = actor(&headers, &state)?;
    Ok(Json(state.service.enter_grade(&actor, record).await?))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OperationRequest {
    target_id: String,
}

async fn publish_grade(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<OperationRequest>,
) -> ApiResult<Json<ReviewApproval>> {
    let actor = actor(&headers, &state)?;
    Ok(Json(
        state.service.publish_grade(&actor, &req.target_id).await?,
    ))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApproveRequest {
    operation_id: String,
}

async fn approve_review(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ApproveRequest>,
) -> ApiResult<Json<ReviewApproval>> {
    let actor = actor(&headers, &state)?;
    Ok(Json(
        state
            .service
            .approve_review(&actor, &req.operation_id)
            .await?,
    ))
}

async fn reject_review(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ApproveRequest>,
) -> ApiResult<Json<ReviewApproval>> {
    let actor = actor(&headers, &state)?;
    Ok(Json(
        state
            .service
            .reject_review(&actor, &req.operation_id)
            .await?,
    ))
}

// ---- 资产 ----

async fn list_assets(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Vec<AssetRecord>>> {
    let actor = actor(&headers, &state)?;
    Ok(Json(state.service.list_assets(&actor).await?))
}

async fn put_asset(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(record): Json<AssetRecord>,
) -> ApiResult<Json<AssetRecord>> {
    let actor = actor(&headers, &state)?;
    Ok(Json(state.service.put_asset(&actor, record).await?))
}

// ---- 审计 ----

async fn audit_log(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Vec<AuditEntry>>> {
    let actor = actor(&headers, &state)?;
    Ok(Json(state.service.audit_log(&actor).await?))
}

// ---- 事件 outbox（消费方按 event_id 幂等拉取）----

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OutboxQuery {
    /// 单次拉取上限，默认 100，最大 1000。
    limit: Option<usize>,
}

async fn list_outbox(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<OutboxQuery>,
) -> ApiResult<Json<Vec<OutboxEntry>>> {
    let actor = actor(&headers, &state)?;
    let limit = query.limit.unwrap_or(100).clamp(1, 1000);
    Ok(Json(state.service.pending_outbox(&actor, limit).await?))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeliverRequest {
    event_id: String,
}

async fn mark_delivered(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<DeliverRequest>,
) -> ApiResult<Json<OutboxEntry>> {
    let actor = actor(&headers, &state)?;
    Ok(Json(
        state
            .service
            .mark_outbox_delivered(&actor, &req.event_id)
            .await?,
    ))
}

/// 构造路由。静态网页挂载在 `/`，API 在 `/api/admin/*`。
/// 网关聚合用：不注册 `/health` / 静态 fallback，由网关统一提供。
pub fn build_router_for_gateway(config: &Config) -> Result<Router, String> {
    build_router_inner(config, false)
}

/// 按配置组装行政模块 Router。独立二进制与网关共用，避免两处组装漂移。
pub fn build_router(config: &Config) -> Result<Router, String> {
    build_router_inner(config, true)
}

fn build_router_inner(config: &Config, standalone: bool) -> Result<Router, String> {
    let store = Arc::new(SqliteStore::open(&config.db_path).map_err(|e| e.to_string())?);
    let keys = Arc::new(KeyRing::open(&config.key_dir).map_err(|e| e.to_string())?);
    let tokens = Arc::new(TokenService::new(
        keys,
        config.issuer.clone(),
        900,
        3600,
        vec![config.audience.clone()],
    ));
    let clock: Arc<SystemClock> = Arc::new(SystemClock);
    let events = Arc::new(OutboxEventPublisher::new(
        Arc::clone(&store) as Arc<dyn admin_ports::AdminStore>
    ));
    let service = Arc::new(AdminService::new(store, events, clock));
    let state = AppState::new(service, tokens, config.audience.clone());
    Ok(if standalone {
        router(state)
    } else {
        router_no_health(state)
    })
}

/// 网关聚合用：不注册 `/health`、不挂静态目录 fallback（避免吞掉其它模块路由）。
pub fn router_no_health(state: AppState) -> Router {
    router_inner(state, false)
}

pub fn router(state: AppState) -> Router {
    router_inner(state, true)
}

fn router_inner(state: AppState, include_health_and_static: bool) -> Router {
    let mut r = Router::new()
        .route("/.well-known/admin.json", get(discovery))
        .route(
            "/api/admin/timetable",
            get(list_timetable).post(put_timetable),
        )
        .route(
            "/api/admin/attendance",
            get(list_attendance).post(mark_attendance),
        )
        .route("/api/admin/grades", get(list_grades).post(put_grade))
        .route("/api/admin/grades/publish", post(publish_grade))
        .route("/api/admin/reviews/approve", post(approve_review))
        .route("/api/admin/reviews/reject", post(reject_review))
        .route("/api/admin/assets", get(list_assets).post(put_asset))
        .route("/api/admin/audit", get(audit_log))
        .route("/api/admin/outbox", get(list_outbox))
        .route("/api/admin/outbox/deliver", post(mark_delivered));
    if include_health_and_static {
        r = r
            .route("/health", get(health))
            .fallback_service(tower_http::services::ServeDir::new(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../web/dist"
            )));
    }
    r.with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_are_stable() {
        assert_eq!(AdminError::Forbidden.code(), "E_ADMIN_FORBIDDEN");
        assert_eq!(
            status_for(AdminError::Unauthorized),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(status_for(AdminError::Conflict), StatusCode::CONFLICT);
    }
}
