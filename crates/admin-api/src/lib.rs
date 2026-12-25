//! admin-api：axum 路由 + 网页控制面板静态托管。
//! 身份复用 drafftink-id 的 TokenService（同机读取 KeyRing），aud 固定 admin。
//! 网页端只调本 API；所有业务规则在 domain/core，本层只做参数解析与错误映射。

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use admin_core::AdminService;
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
use serde::{Deserialize, Serialize};

pub mod config;

pub use config::Config;

/// 登录限流：单 IP 60 秒内最多 10 次，防暴力破解。
const LOGIN_WINDOW: Duration = Duration::from_secs(60);
const LOGIN_MAX_ATTEMPTS: usize = 10;
const COOKIE_NAME: &str = "drafftink_admin_token";

#[derive(Clone)]
pub struct AppState {
    pub service: Arc<AdminService>,
    pub tokens: Arc<TokenService>,
    pub audience: String,
    pub id_base_url: Option<String>,
    pub http: reqwest::Client,
    pub login_attempts: Arc<Mutex<HashMap<String, (Instant, usize)>>>,
}

impl AppState {
    pub fn new(
        service: Arc<AdminService>,
        tokens: Arc<TokenService>,
        audience: String,
        id_base_url: Option<String>,
    ) -> Self {
        Self {
            service,
            tokens,
            audience,
            id_base_url,
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new()),
            login_attempts: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn allow_login(&self, ip: &str) -> bool {
        let now = Instant::now();
        let mut map = self
            .login_attempts
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let entry = map.entry(ip.to_owned()).or_insert((now, 0));
        if now.duration_since(entry.0) > LOGIN_WINDOW {
            *entry = (now, 0);
        }
        entry.1 += 1;
        entry.1 <= LOGIN_MAX_ATTEMPTS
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

fn cookie_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .find_map(|part| {
            let (k, v) = part.trim().split_once('=')?;
            (k == COOKIE_NAME).then(|| v.to_owned())
        })
        .filter(|s| !s.is_empty())
}

/// 优先读 HttpOnly cookie（网页登录），其次 Bearer（API / 网关内部调用）。
fn actor(headers: &HeaderMap, state: &AppState) -> AdminResult<Actor> {
    let token = cookie_token(headers)
        .or_else(|| bearer(headers).ok())
        .ok_or(AdminError::Unauthorized)?;
    state
        .tokens
        .verify_access(&token, &state.audience)
        .map_err(|_| AdminError::Unauthorized)
}

/// cookie 会自动随请求携带，所以对写操作校验浏览器 Origin 与 Host 一致，防 CSRF。
/// 无 Origin 头的请求（非浏览器客户端 / 网关内部）放行，仍由 Bearer 鉴权保护。
fn csrf_ok(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return true;
    };
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    origin
        .split("://")
        .nth(1)
        .map(|rest| rest == host)
        .unwrap_or(false)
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

/// 写操作必须通过 Origin 校验，防 cookie 自动携带引发的 CSRF。
async fn csrf_guard(
    headers: HeaderMap,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let is_write = matches!(
        request.method(),
        &axum::http::Method::POST
            | &axum::http::Method::PUT
            | &axum::http::Method::PATCH
            | &axum::http::Method::DELETE
    );
    if is_write && !csrf_ok(&headers) {
        return ApiError(AdminError::Forbidden).into_response();
    }
    next.run(request).await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoginRequest {
    username: String,
    password: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LoginResponse {
    username: String,
    expires_in: i64,
}

/// 代理 drafftink-id 签发 admin audience token，以 HttpOnly cookie 返回。
/// 身份主权仍在 id：admin 不碰密码哈希、不碰私钥，只把登录请求转交身份服务。
async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<LoginRequest>,
) -> Result<Response, ApiError> {
    let base = state
        .id_base_url
        .as_deref()
        .ok_or(ApiError(AdminError::Unauthorized))?;
    let ip = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .unwrap_or("local");
    if !state.allow_login(ip) {
        return Err(ApiError(AdminError::Forbidden));
    }
    if req.username.trim().is_empty() || req.password.is_empty() {
        return Err(ApiError(AdminError::InvalidArgument));
    }

    let upstream = state
        .http
        .post(format!("{base}/api/id/token"))
        .json(&serde_json::json!({
            "username": req.username.trim(),
            "password": req.password,
            "audience": state.audience,
        }))
        .send()
        .await
        .map_err(|_| ApiError(AdminError::Internal))?;
    if !upstream.status().is_success() {
        return Err(ApiError(AdminError::Unauthorized));
    }
    let body: serde_json::Value = upstream
        .json()
        .await
        .map_err(|_| ApiError(AdminError::Internal))?;
    let token = body
        .get("accessToken")
        .and_then(|v| v.as_str())
        .ok_or(ApiError(AdminError::Internal))?;
    let expires_in = body
        .get("expiresIn")
        .and_then(|v| v.as_i64())
        .unwrap_or(900);
    // 只把验签通过的 token 写进 cookie；验证失败直接 401。
    state
        .tokens
        .verify_access(token, &state.audience)
        .map_err(|_| ApiError(AdminError::Unauthorized))?;

    let secure = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|v| v == "https")
        .unwrap_or(false);
    let cookie = format!(
        "{COOKIE_NAME}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={expires_in}{}",
        if secure { "; Secure" } else { "" }
    );
    Ok((
        [(header::SET_COOKIE, cookie)],
        Json(LoginResponse {
            username: req.username.trim().to_owned(),
            expires_in,
        }),
    )
        .into_response())
}

async fn logout() -> Response {
    let cookie = format!("{COOKIE_NAME}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0");
    ([(header::SET_COOKIE, cookie)], StatusCode::NO_CONTENT).into_response()
}

/// 供网页刷新后探测 cookie 登录态，同时返回当前操作人。
async fn session(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<serde_json::Value>> {
    let actor = actor(&headers, &state)?;
    Ok(Json(serde_json::json!({ "actorId": actor.id })))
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
    let service = Arc::new(AdminService::new(store, clock));
    let state = AppState::new(
        service,
        tokens,
        config.audience.clone(),
        config.id_base_url.clone(),
    );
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
    if state.id_base_url.is_some() {
        r = r
            .route("/api/admin/login", post(login))
            .route("/api/admin/logout", post(logout))
            .route("/api/admin/session", get(session));
    }
    if include_health_and_static {
        r = r
            .route("/health", get(health))
            .fallback_service(tower_http::services::ServeDir::new(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../web/dist"
            )));
    }
    r.layer(axum::middleware::from_fn(csrf_guard))
        .with_state(state)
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

    #[test]
    fn cookie_token_parses_named_cookie_only() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            "other=abc; drafftink_admin_token=eyJ.payload; x=1"
                .parse()
                .unwrap(),
        );
        assert_eq!(cookie_token(&headers).as_deref(), Some("eyJ.payload"));

        let mut empty = HeaderMap::new();
        empty.insert(header::COOKIE, "other=abc".parse().unwrap());
        assert_eq!(cookie_token(&empty), None);
    }

    #[test]
    fn csrf_rejects_foreign_origin_on_write() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "127.0.0.1:8082".parse().unwrap());
        headers.insert(header::ORIGIN, "https://evil.example".parse().unwrap());
        assert!(!csrf_ok(&headers));

        headers.insert(header::ORIGIN, "http://127.0.0.1:8082".parse().unwrap());
        assert!(csrf_ok(&headers));

        // 无 Origin 的非浏览器客户端放行（仍由 Bearer 鉴权保护）
        let mut no_origin = HeaderMap::new();
        no_origin.insert(header::HOST, "127.0.0.1:8082".parse().unwrap());
        assert!(csrf_ok(&no_origin));
    }
}
