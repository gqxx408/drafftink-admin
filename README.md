# drafftink-admin

校本行政域。按提案 M5 建设：课表（主数据）→ 考勤 → 成绩录入 → 资产，配一个网页控制面板。

> 技术栈：Rust + axum + SQLite（独立库）｜Vue 3 + Vite 网页端｜复用 `@drafftink/ui` 的 `DtScoreGrid`
>
> 分层：`admin-ports → admin-domain → admin-core → admin-storage / admin-api`；core 零 FFI、零具体 I/O，时间由 `Clock` 注入。
>
> 原子性：所有写操作经 `AtomicCommit` 在单个 SQLite IMMEDIATE 事务内完成「业务写 + 审计 + outbox 事件」，任一步失败整体回滚，不存在无审计的修改或无事件的已发布状态。
>
> 四道闸门：Tauri/网页入口 → Rust 验短 token（aud=admin）→ RBAC + 数据域 → 存储层 `school_id` 强制过滤，默认拒绝。

## 硬性约束

1. **契约复用**：Actor / Scope / 事件 / 错误载荷来自 `drafftink-contracts`，不自造 wire 结构。
2. **身份只验签**：同机读 `ID_KEY_DIR` 的 KeyRing，`aud` 固定 `admin`；`drafftink-id` 的 `ID_ALLOWED_AUDIENCES` 必须含 `admin`。
3. **课表是主数据**：考勤与成绩引用课表；课表变更发 `timetable.changed` 事件，消费端自设终止条件避免循环。
4. **事件脱敏**：正文只放 ID / 版本 / 日期，成绩分数、评语、学生个人信息一律不进事件。
5. **L3 敏感**：成绩分数与评语字段加密是后续项，当前版本不进搜索索引与事件正文；发布必须双人复核（存储层强制审批人 ≠ 发起人，且复核只能从 proposed 跃迁一次）。
6. **审计 append-only**：SQLite 触发器拒绝 UPDATE/DELETE；每条记录带 `beforeJson`/`afterJson` 前后快照，可回答"改成了什么"；成绩发布与资产核销留痕。
7. **错误信息**：`E_ADMIN_*` 稳定码只增不改；消息不含密钥、凭据、连接串。

## Crate 结构

| Crate | 职责 |
|---|---|
| `admin-ports` | 零 I/O DTO / trait / 稳定错误码 / Clock / EventPublisher |
| `admin-domain` | 纯规则：RBAC+ABAC `can()`、课表冲突、成绩范围、L3 字段识别 |
| `admin-core` | 编排：四模块写操作、审计、事件、双人复核；零具体 I/O |
| `admin-storage` | SQLite 适配器：6 仓储、独立库、所有 SQL 带 `school_id`、审计触发器 |
| `admin-api` | axum 路由 + 静态网页托管 + 登录代理（HttpOnly cookie）+ Bearer 验签 + 错误码映射 |

## 启动

```bash
# 需要 drafftink-id 的密钥目录已初始化，且其 ID_ALLOWED_AUDIENCES 含 admin
export ID_KEY_DIR='../drafftink-id/drafftink-id-keys'
export ID_ISSUER='drafftink-id'
export ID_BASE_URL='http://127.0.0.1:8080'   # 启用网页用户名/密码登录代理
export ADMIN_DB_PATH='drafftink-admin.sqlite3'
export ADMIN_BIND='127.0.0.1:8082'
cargo run --release -p admin-api
```

浏览器打开 `http://127.0.0.1:8082/`，用 drafftink-id 账号登录。登录由 admin 后端固定 `audience=admin` 代理 `POST {ID_BASE_URL}/api/id/token`，签发的 token 以 `HttpOnly; SameSite=Lax` cookie 下发，浏览器脚本不接触 token 明文；写操作校验 `Origin` 与 `Host` 一致防 CSRF，登录按 IP 限流（60 秒 10 次）。未配置 `ID_BASE_URL` 时登录路由不启用，仅保留 `Authorization: Bearer` 供 API / 网关内部调用。

开发模式（前端热更新，API 代理到 8082）：

```bash
cd web && npm install && npm run dev     # http://127.0.0.1:5273
```

## API

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/health` | 健康检查 |
| GET | `/.well-known/admin.json` | 发现：issuer / audience / RS256 / modules |
| POST | `/api/admin/login` | 用户名/密码登录（需 `ID_BASE_URL`，代理 id 签发后下发 HttpOnly cookie） |
| POST | `/api/admin/logout` | 清除登录 cookie |
| GET | `/api/admin/session` | 探测当前登录态与操作人 |
| GET/POST | `/api/admin/timetable` | 课表列表（按学校/班级）/ 写入（冲突检测 + 发事件） |
| GET/POST | `/api/admin/attendance` | 考勤列表 / 登记（发 `attendance.marked`） |
| GET/POST | `/api/admin/grades` | 成绩列表 / 录入（L3，发 `grade.updated`） |
| POST | `/api/admin/grades/publish` | 成绩发布：校验目标存在后提出双人复核（复核通过才发 `grade.published`） |
| POST | `/api/admin/reviews/approve` | 复核通过（proposer ≠ approver） |
| POST | `/api/admin/reviews/reject` | 驳回复核（仅 proposed 可驳回，驳回后可按同一对象重新提出） |
| GET/POST | `/api/admin/assets` | 资产列表 / 台账写入 |
| GET | `/api/admin/audit` | append-only 审计日志 |
| GET | `/api/admin/outbox?limit=100` | 拉取本校待投递事件（消费方按 `event_id` 幂等处理） |
| POST | `/api/admin/outbox/deliver` | 标记事件已投递（`{"eventId":"..."}`） |

## 事件 outbox（生产端）

课表 / 考勤 / 成绩录入时发 `timetable.changed` / `attendance.marked` / `grade.updated`；**成绩经双人复核通过后**另发 `grade.published`——这是草稿到正式发布的跃迁点，不是"提出复核"时。`OutboxEventPublisher` 把契约 `EventEnvelope` 序列化后落 `event_outbox` 表——进程重启不丢。消费方通过 `GET /api/admin/outbox` 拉取本校待投递事件，处理后用 `POST /api/admin/outbox/deliver` 确认；同一 `event_id` 重复追加不会产生第二条（幂等）。查询与确认都强制 `school_id` 过滤，跨校返回 `E_ADMIN_NOT_FOUND`。

事件正文只有 ID / 版本 / 日期 / 稳定引用，不含成绩分数、评语、学生个人信息；`grade.published` 只带 `record_id` 与 `review_id`，订阅方按需同步详情。消费端尚未接入（当前只完成生产端）——跨产品订阅将在后续版本实现。

## 数据模型

SQLite 独立库，7 个迁移对象：`timetable`（版本 + 唯一班级时段）、`attendance`（学校/班级/学生/日/节次唯一）、`grade`（分数/满分/评语）、`asset`、`audit_log`（触发器禁改删 + `before_json`/`after_json` 前后快照）、`review_approval`（状态机 proposed → approved / rejected）、`event_outbox`（幂等键 `event_id`、`delivered_at` 标记投递）。所有查询带 `school_id`。

## 网页控制面板

`web/` 下 Vue 3 + Vite，五个页签：课表 / 考勤 / 成绩 / 资产 / 审计。

- 成绩页直接用 `@drafftink/ui` 的 `DtScoreGrid`，通过 Vite alias 指向共享 UI 源码，不依赖预先打 lib 包。
- 组件红线不变：UI 只展示，保存动作由页面调 API 完成。
- 登录用 `aud=admin` 短 token，401 时页面显示错误。

## 验证（全部 release）

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --release -- -D warnings
cargo test --workspace --release
cargo build --release
cd web && npm ci && npm run build
```

后端 10 个测试：领域规则 5、core 编排 3、ports 1、storage 1、api 1。前端 `vue-tsc + vite build` 通过。
