# 任务 14.2 交付证据：project 定义存储

- 任务：T-1796110275038-6920d428（[ADR-S3] 阶段 3：workspace 与 project 接入图谱模型）
- 步骤：S-1796110275056-6a330c28（14.2 实现 project 定义存储）
- 提交：7a55f149a66431316c26d39bda01fdc7fd07da39
- 日期：2026-12-03
- 需求：Req 5.7；设计：design.md §5.1（projects / project_members / ref_selector）

## 交付物

- `rust_ext/src/daemon/identity/project_store.rs`（新增，白名单内）
- `rust_ext/src/daemon/identity/mod.rs`（接线 `pub mod project_store;`，白名单外，result 披露）

## 实现内容

1. **RefSelector 三形态严格解析**（design L617）：
   - `workspace:<id>`：十进制正整数，拒绝前导零/加号/非正数；
   - `ref:<name>`：非空、不含空白与控制字符（短名与 `refs/...` 全名均可）；
   - `commit:<sha>`：40（sha1）或 64（sha256）位十六进制全 hash，解析时小写规范化；
   - 其余输入一律 `E_PROJECT_REF_SELECTOR_INVALID` fail-closed；`parse` ↔ `as_str` 互为往返。
2. **create_project**：按 name 幂等（重名返回已有行 `created=false`，不产生第二行，与
   register_workspace 幂等语义一致）；名称 trim 入库；空白名 `E_PROJECT_NAME_REQUIRED`。
3. **add_project_member**：`(project_id, repo_id)` upsert（UPDATE 影响行数为 0 才 INSERT，
   保持 PRIMARY KEY 恰一行）；写入前显式校验 project/repo 行存在（SQLite 默认不启用外键），
   缺失分别报 `E_PROJECT_NOT_FOUND` / `E_PROJECT_REPO_NOT_FOUND`。
4. **list_projects / list_project_members**：读取接口（按 id 升序）；不存在 project 的成员
   集合语义为空集，供 ScopeResolver（任务 15.1）消费。
5. 稳定错误码集合：`E_PROJECT_STORE_FAILED` / `E_PROJECT_NAME_REQUIRED` /
   `E_PROJECT_NOT_FOUND` / `E_PROJECT_REPO_NOT_FOUND` / `E_PROJECT_REF_SELECTOR_INVALID`。

## 语义边界披露

- 本模块只校验 ref_selector **形态**，不校验其指向的 workspace/ref/commit 是否可达——
  解析期语义归 ScopeResolver（15.1），与 design 分层一致；
- 成员指向 retired/missing 状态的 repo 仍视为存在（status 不参与校验），设计未要求按状态过滤；
- `ProjectStoreError` 为独立 struct（code + message），不透传 PathError（无路径参数场景）。

## 验收

- `cargo test -p callwarden-core --lib identity::project_store`：8/8 passed, 0 failed；
- `cargo test -p callwarden-core --lib identity::`：49 passed, 0 failed（含 register_workspace
  10 个既有测试，无回归）；
- `rustfmt --check` 通过。

## 测试覆盖（8 例）

ref_selector 三形态往返、非法输入拒绝（16 组）、commit sha 小写规范化、project 幂等创建
（含 trim）、空白名拒绝、成员外键校验、成员 upsert 覆盖、list 读取往返（含空集语义）。
