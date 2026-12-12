# 参与贡献（drafftink-admin）

提交 PR 前读完本文。行政域涉及学生成绩与审计，默认拒绝是设计原则。

## 架构红线

```
admin-ports（零 I/O） → admin-domain（纯函数） → admin-core（编排）
                                                   ↓
                              admin-storage / admin-api（组装层）
```

- `admin-core` 零 FFI、零具体存储实现；**时间由 `Clock` 注入**，不直接取 `Utc::now()`。
- `admin-domain::can()` 是动作权限 + 数据域的唯一判定点；新增 API 必须先在此登记 Action。
- `admin-storage` 每条 SQL 都带 `school_id`；无匹配返回 NotFound，不返回空集合冒充成功。
- `admin-api` 只做参数解析、Bearer 验签与错误码映射，不承载业务规则。
- 契约复用 `drafftink-contracts` 的 Actor / Scope / EventPayload / 错误载荷，不自造 wire 结构。

## 数据与隐私红线

1. **课表是主数据**：考勤、成绩引用课表；课表写入发 `TimetableChanged`，版本号递增。
2. **冲突显式化**：同学期同班同节不能排两门；同教师同节不能跨班。冲突返回 `E_ADMIN_CONFLICT`，不静默覆盖。
3. **事件脱敏**：事件正文只放 ID、班级、日期、版本号；分数、评语、学生姓名一律不进事件。
4. **L3 成绩**：评语与分数不进搜索索引；发布必须两人复核，proposer ≠ approver。
5. **审计 append-only**：触发器拒绝 UPDATE/DELETE；所有写操作都要 `audit()`。
6. **权限默认拒绝**：角色不匹配、跨校、班级/学科不在数据域内，一律 Forbidden。
7. **错误信息**：`E_ADMIN_*` 稳定码只增不改；消息不含密钥、凭据、连接串。

## 开发环境

- Rust 1.90+（rustfmt / clippy），Node.js 20+ / npm。
- drafftink-id 密钥目录已初始化；`ID_ALLOWED_AUDIENCES` 含 `admin`。
- SQLite（rusqlite bundled，零系统依赖）。

## 验证（全部 release）

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --release -- -D warnings
cargo test --workspace --release
cargo build --release
cd web && npm ci && npm run build
```

CI 用同一组命令；clippy 开 `-D warnings`，任何警告都视为失败。

## 提交规范

- 一个 PR 一件事：领域规则、存储、API、网页、文档分开提。
- 新增 Action 必须在 `admin-domain` 登记并补权限测试。
- 新增稳定错误码在 `admin-ports/src/lib.rs` 登记，只增不改。
- 新增迁移用下一个序号文件，不修改已发布的迁移。
- 网页组件优先复用 `@drafftink/ui`；不得在 web 里引入 pinia / naive-ui / tauri api。

## 相关文档

- 提案：`../校本教学行政一体系统提案.pdf`（§9 行政域与权限模型、M5）
- 产品线四维度总览：`../docs/产品线四维度总览.md`
- 统一契约：`../drafftink-contracts/README.md`
- 共享 UI：`../packages/drafftink-ui/README.md`
