# step#0 证据：T6-02 误锚定复核与静态排除（audit，纯静态只读）

| 项 | 值 |
|---|---|
| task_id | `T-1795911337314-9cb49918` |
| step_id | `S-1795911337322-9d380be0`（step_index 0） |
| action | `audit` |
| assignment_id | `A-63dd18de6cad5328e6fb31bd` |
| target_file 白名单 | `rust_ext/src/daemon/task_collab.rs` + `task_collab_tests.rs` + `task_collab_tests_prerequisites.rs` |
| 执行身份 | `agent_id=callwarden-alm-executor` / `agent_instance_id=cwalm-exec-inst-t6-s0-01` / `session_id=cwalm-exec-sess-t6-s0-01` / `role=executor` |
| 设计基线 commit | `ff7314abd28b1dbd6fb41d2a63b9dc144c7ee06e`（`.design/t6-02-card-fix/` 三份工件） |
| 执行时主仓 HEAD | `019c5c625b9042488652fbabff22be1abf02b707` |
| 证据性质 | **全部为静态读取与只读命令**；`cargo test` / `cargo build` 执行 **0 次** |

## 0. 边界声明（先写，防误读）

- 本 step 只做静态审计。**未运行任何 `cargo test` / `cargo build` / 测试二进制**（0 次）。
- **未改任何生产代码**（0 行）；本次唯一落盘为 `docs/evidence/t6-02-card-fix/` 下证据文件。
- 未 apply / close / supersede；未扩 target_file 白名单；未 `git add -A` / stash / gc。
- 本文所有"泄漏"相关表述均为**静态排除结论**，不是实测结论。S3/S4 的实测判据由后续 step 产出。

## 1. 结论先行

**结论 A（误锚定）：属实。** `task_collab_tests_prerequisites` **不是函数符号**，而是 `#[path]` 挂载的测试子模块名（同时也是文件名）。原卡 `T-1795894872707-25b337dc` 把它当可测函数符号建 step，属**对象不存在**的误锚定。

**结论 B（静态排除）：成立。** 依据 6 条静态判据（§6），`task_collab_tests_prerequisites.rs` **不可能是 GB 级泄漏源**——该文件内不存在任何其分配量可随测试规模增长到 GB 量级的代码路径，且全部状态生命周期限制在单个测试用例内。

**结论 C（诚实边界）：** "该文件不是泄漏源" ≠ "该文件的测试不会触发泄漏"。这 4 个测试会调用生产代码（`claim_step` / `evaluate_next_action` / `handle_task_status` / `handle_task_status_tree` / `set_task_contract` / `create_task`）。若泄漏位于这些被调用函数内部，本文件的测试只是**触发者**，不是**源**。此边界正是 step#1（三候选排序）存在的理由。

## 2. 复核 1：`#[path]` 注册链三跳（源码原文）

### 跳 1 —— `rust_ext/src/daemon/task_collab.rs:4010-4012`

```rust
4010: #[cfg(test)]
4011: #[path = "task_collab_tests.rs"]
4012: mod tests;
```

### 跳 2 —— `rust_ext/src/daemon/task_collab_tests.rs:17-18`

```rust
  17: #[path = "task_collab_tests_prerequisites.rs"]
  18: mod prerequisites;
```

（同文件 1-33 行共有 14 个同类 `#[path]` 子模块挂载：`support` / `core` / `lease` / `governance` / `p0l_repair` / `projection` / `prerequisites` / `parent_create` / `ws_authority` / `owner_acl` / `bridge` / `verdict_compat` / `cascade` / `verdict_gate`。`prerequisites` 只是其中之一，进一步佐证它是模块名而非函数名。）

### 跳 3 —— 结论

完整模块路径为 `daemon::task_collab::tests::prerequisites`。`task_collab_tests_prerequisites` 是该路径的**末段模块名**，在 Rust 语义中不可作为"函数符号"被测试过滤器或 `search_symbols` 直接命中。

## 3. 复核 2：`cw` 只读命令原始输出

从主仓 `/c/git_work/callwarden` 执行。

### 3.1 `cw search task_collab_tests_prerequisites`

```
Search results: 'task_collab_tests_prerequisites'  (12 total, showing 12):

  [  1] depth=  ? [ ] fn       rust_ext/src/daemon/task_collab_tests_prerequisites.frozen
         :32
  [  2] depth=  ? [ ] fn       rust_ext/src/daemon/task_collab_tests_prerequisites.loop_create_task
         :41
  [  3] depth=  ? [ ] fn       rust_ext/src/daemon/task_collab_tests_prerequisites.loop_setup_contract
         :82
  [  4] depth=  ? [ ] fn       rust_ext/src/daemon/task_collab_tests_prerequisites.setup_step
         :119
  [  5] depth=  ? [ ] fn       rust_ext/src/daemon/task_collab_tests_prerequisites.insert_provider
         :136
  [  6] depth=  ? [ ] fn       rust_ext/src/daemon/task_collab_tests_prerequisites.insert_decl
         :146
  [  7] depth=  ? [ ] fn       rust_ext/src/daemon/task_collab_tests_prerequisites.claim_input
         :170
  [  8] depth=  ? [ ] fn       rust_ext/src/daemon/task_collab_tests_prerequisites.claim_key
         :180
  [  9] depth=  ? [ ] fn       rust_ext/src/daemon/task_collab_tests_prerequisites.prerequisite_unmet_blocks_claim_and_three_projections_agree
         :191
  [ 10] depth=  ? [ ] fn       rust_ext/src/daemon/task_collab_tests_prerequisites.prerequisite_satisfied_allows_claim_and_projection_empty
         :285
  [ 11] depth=  ? [ ] fn       rust_ext/src/daemon/task_collab_tests_prerequisites.prerequisite_gate_disabled_keeps_claim_compatible
         :354
  [ 12] depth=  ? [ ] fn       rust_ext/src/daemon/task_collab_tests_prerequisites.capability_projection_exposes_prerequisite_gate_v1
         :398
```

**判读（关键，勿被 "12 total" 误导）**：12 条结果**全部**是 `task_collab_tests_prerequisites.<函数名>` 形式的**限定名**，其符号名是 `frozen` / `loop_create_task` / … / `capability_projection_exposes_prerequisite_gate_v1`；**没有一条**的符号名等于 `task_collab_tests_prerequisites`。即"同名符号 = 0 个"，12 条是模块路径命中的子符号。

### 3.2 `cw symbol task_collab_tests_prerequisites`

```
Symbol not found: task_collab_tests_prerequisites
Hint: use --search to find symbol names
```

→ 决定性命中：该名字作为独立符号**不存在**。

### 3.3 `cw callers task_collab_tests_prerequisites`

```
Functions calling task_collab_tests_prerequisites (0):
```

→ 调用方 0（模块名在调用图中无节点，符合预期）。

### 3.4 `cw file rust_ext/src/daemon/task_collab_tests_prerequisites.rs`

```
Symbols in rust_ext/src/daemon/task_collab_tests_prerequisites.rs (12):
  32-34: fn frozen (private)
  41-79: fn loop_create_task (private)
  82-116: fn loop_setup_contract (private)
  119-134: fn setup_step (private)
  136-143: fn insert_provider (private)
  146-168: fn insert_decl (private)
  170-178: fn claim_input (private)
  180-186: fn claim_key (private)
  191-282: fn prerequisite_unmet_blocks_claim_and_three_projections_agree (private)
  285-351: fn prerequisite_satisfied_allows_claim_and_projection_empty (private)
  354-395: fn prerequisite_gate_disabled_keeps_claim_compatible (private)
  398-412: fn capability_projection_exposes_prerequisite_gate_v1 (private)
```

文件规模：**412 行 / 15,412 字节**。12 个符号 = **8 个 helper（32–186 行）+ 4 个 `#[test]`（191–412 行）**，无遗漏。

## 4. 复核 3：4 个 `#[test]` + 8 个 helper 清单（与 §3.4 交叉核对）

### 4.1 `#[test]`（4 个，`grep -c '^\s*#\[test\]'` = 4）

| # | 函数名 | 行号 | 覆盖点 | 是否触 DB |
|---|---|---|---|---|
| T1 | `prerequisite_unmet_blocks_claim_and_three_projections_agree` | 190-282 | 硬依赖未满足 → claim 阻断 + 三投影同构 | 是 |
| T2 | `prerequisite_satisfied_allows_claim_and_projection_empty` | 284-351 | provider=closed → claim 放行 + 投影空数组 | 是 |
| T3 | `prerequisite_gate_disabled_keeps_claim_compatible` | 353-395 | `gate_enabled=false` → 兼容分支 | 是 |
| T4 | `capability_projection_exposes_prerequisite_gate_v1` | 397-412 | capability 投影三键 | **否**（纯内存断言） |

### 4.2 helper（8 个）

| # | 函数名 | 行号 | 作用 | 分配特征 |
|---|---|---|---|---|
| H1 | `frozen()` | 32-34 | 返回 `FrozenAuthorityInput::default()` | 零分配（`Default`） |
| H2 | `loop_create_task` | 41-79 | 建 task + workspace binding | 2 次 `sha256_hex`（固定短输入）+ 1 个小 JSON |
| H3 | `loop_setup_contract` | 82-116 | 建 contract revision | 1 个 `ContractPayload`（5 个小 `vec!` 字面量） |
| H4 | `setup_step` | 119-134 | INSERT 1 行 `task_steps` | 单行 |
| H5 | `insert_provider` | 136-143 | INSERT 1 行 `tasks` | 单行 |
| H6 | `insert_decl` | 146-167 | INSERT 1 行 `task_dependencies` | 单行 |
| H7 | `claim_input` | 170-178 | 构造 `ClaimStepInput` | 小 struct |
| H8 | `claim_key` | 180-186 | 构造 `LedgerKey` | 小 struct |

## 5. 复核 4：静态排除逐项 grep 证据

全部在 `rust_ext/src/daemon/` 下对 `task_collab_tests_prerequisites.rs` 执行。

### 5.1 process-global 状态 —— 无

```
$ grep -n 'static \|OnceLock\|OnceCell\|lazy_static\|thread_local\|AtomicUsize\|Mutex<' task_collab_tests_prerequisites.rs
  [NONE FOUND]
```

→ 该文件**无任何** `static` / `OnceLock` / `OnceCell` / `lazy_static` / `thread_local` / 全局 `Mutex`。文件内无跨测试存活的状态载体。

### 5.2 文件 I/O —— 无

```
$ grep -n 'fs::\|File::\|read_to_end\|read_to_string\|Vec::with_capacity\|vec!\[\|reserve(' task_collab_tests_prerequisites.rs
89:        allowed_paths: vec!["src/".to_string()],
90:        forbidden_paths: vec!["target/".to_string()],
91:        commands: vec!["echo".to_string()],
92:        acceptance_checks: vec!["pass".to_string()],
93:        required_evidence: vec!["log".to_string()],
```

判读：**零** `fs::` / `File::` / `read_to_end` / `read_to_string` / `with_capacity` / `reserve`。唯一命中的 5 个 `vec![]` 是 `ContractPayload` 里的**单元素字符串字面量**（`"src/"`、`"target/"`、`"echo"`、`"pass"`、`"log"`），与"批量分配"无关。**该文件完全不做文件读取**，因此结构上不具备"读大文件 → GB 级峰值"的路径（这点与 step#1 的 `fs_handlers.rs` / `summary_read_file_normalized` 候选恰好相反）。

### 5.3 隔离基座 —— 每测试独立

`task_collab_test_support.rs:5-9`：

```rust
5:     pub(crate) fn temp_db() -> (tempfile::TempDir, std::path::PathBuf) {
6:         let dir = tempfile::tempdir().unwrap();
7:         let db_path = dir.path().join("test_collab.db");
8:         (dir, db_path)
9:     }
```

→ 每个测试拿**独立 TempDir**；`_dir` 绑定到局部变量，测试结束即 drop → 目录与文件回收。

`task_collab.rs:2338-2378`（`TaskCollabStore::new`）关键片段：

```rust
2339:         let conn = Connection::open(&db_path).map_err(|e| {
...
2367:             seq_counter: Arc::new(Mutex::new(max_seq)),
2368:             dedup_cache: Arc::new(Mutex::new(HashMap::new())),
```

→ 每次 `new` 建**独立 `Connection`** + **独立空 `dedup_cache`** + **独立 `seq_counter`**。`TaskCollabStore` 无 `static`，`dedup_cache` 虽是无界 `HashMap`，但**每测试实例一个、测试结束即 drop**，不存在跨测试累积。

`task_collab_test_support.rs:38-62`（`seed_workspace`）：1 条 workspace 行 + 12 条 `seed_task_binding`（id 字面量列表，固定 12 个）。数据量 KB 级、恒定。

### 5.4 support 模块本身也无全局状态

```
$ grep -n 'static \|OnceLock\|lazy_static' task_collab_test_support.rs
  [NONE]
```

（`task_collab_test_support.rs` 412 行。）

## 6. 判定 B 的 6 条静态判据

| # | 判据 | 证据 | 结论 |
|---|---|---|---|
| J1 | 无 process-global 状态载体 | §5.1 / §5.4 grep 全空 | 不可能跨测试累积 |
| J2 | 状态生命周期封闭在单测试内 | §5.3 `temp_db()` + `TaskCollabStore::new` | 每测试独立 DB/连接/cache，drop 即释放 |
| J3 | 无文件读取，无大对象来源 | §5.2 零 `fs::` / `File::` / `read_*` | 结构上不存在"读入 GB 数据"路径 |
| J4 | 无批量/无界分配调用 | §5.2 无 `with_capacity` / `reserve`；仅 5 个单元素 `vec![]` | 分配量与固定小字面量同级 |
| J5 | 数据量恒定且极小 | §5.3 1 workspace + 12 binding + 每测试 ≤4 行 INSERT | KB 级、与测试次数线性无关的常数 |
| J6 | 4 个测试中 1 个完全不触 DB | §4.1 T4 = 纯内存 `capability_projection()` 断言 | 至少 25% 测试零 DB 分配 |

**综合判定**：该文件的单测试峰值上限由"一个空 SQLite 库 + 十几行 fixture + 若干 KB JSON"决定，量级在 **MB 以下**，且测试结束即回收。**不存在任何静态可见的、可将内存推至 GB 量级的路径** → 不可能作为 GB 级泄漏的**源**。

## 7. 可达性说明（供 step#1 使用）

- 该模块路径 `daemon::task_collab::tests::prerequisites` 不含 `snapshot_state` 子串 → `cargo test --lib -- --skip snapshot_state` **不会过滤掉**这 4 个测试，即它们**在 T6 的测试集内、会被真实执行**。
- 结合 §6：这 4 个测试"会被跑"且"不可能自身泄漏" → 它们是 T6 泄漏的**同行者**而非**病灶**。这条排除了"泄漏就在误锚定文件里"的假设，支持原卡必须重锚定。
- 诚实标注：该可达性是从模块嵌套关系**静态推导**的，**未实测**（本 step 禁跑 cargo）。精确的 `--list` 输出由 step#2 采集。

## 8. 与设计工件的一致性核对（差异如实记录）

| 设计工件表述 | 本 step 复核结果 | 一致性 |
|---|---|---|
| `cw search_symbols` 返回 0 个同名符号，只返回 12 个真符号（8 helper + 4 test） | 12 条**全部为限定名**，同名符号 0 个；12 = 8 + 4 精确吻合 | ✅ 一致 |
| `cw get_callers` 空 | `cw callers` → 0 | ✅ 一致 |
| 注册链 `task_collab.rs:4011-4012` → `task_collab_tests.rs:17-18` | 原文逐行核对，行号精确命中 | ✅ 一致 |
| 4 `#[test]` + 8 helper，无 static / fs::read / 批量分配 | 逐项 grep 复核通过 | ✅ 一致 |
| 基线 HEAD `ff7314a` | 执行时 HEAD 已前进至 `019c5c6`；**但三文件自 `ff7314a` 起无任何提交**（`git log ff7314a..HEAD -- <三文件>` 输出为空） | ⚠️ **已核对，无影响**：基线静态结论在当前 HEAD 仍成立 |
| `job_runner` / `fs_handlers` / `query_compat_handlers` 三候选 | 属 step#1 范围，**本 step 未复核** | ➖ 不在本 step scope |

## 9. 复现指南（供 reviewer 独立重跑，全部只读）

```bash
cd /c/git_work/callwarden

# 1) 注册链
sed -n '4010,4012p' rust_ext/src/daemon/task_collab.rs
sed -n '17,18p'    rust_ext/src/daemon/task_collab_tests.rs

# 2) 符号锚定（决定性三连）
cw search task_collab_tests_prerequisites     # 12 条限定名，同名 0
cw symbol task_collab_tests_prerequisites     # Symbol not found
cw callers task_collab_tests_prerequisites    # 0

# 3) 符号清单
cw file rust_ext/src/daemon/task_collab_tests_prerequisites.rs   # 12 = 8 helper + 4 test

# 4) 静态排除 grep（期望：static 组全空；fs 组只命中 5 个单元素 vec![]）
cd rust_ext/src/daemon
grep -n 'static \|OnceLock\|OnceCell\|lazy_static\|thread_local' task_collab_tests_prerequisites.rs
grep -n 'fs::\|File::\|read_to_end\|read_to_string\|Vec::with_capacity\|reserve(' task_collab_tests_prerequisites.rs

# 5) 基线漂移核对（期望：输出为空 = 三文件自基线未改）
git log --oneline ff7314abd28b1dbd6fb41d2a63b9dc144c7ee06e..HEAD -- \
  rust_ext/src/daemon/task_collab.rs \
  rust_ext/src/daemon/task_collab_tests.rs \
  rust_ext/src/daemon/task_collab_tests_prerequisites.rs
```

## 10. 产物核验

本 step 不涉及二进制/构建产物，无产物核验项。涉及源码文件的 sha256 指纹如下（供 reviewer 对齐复核对象）：

```
ba65f3c3794b7c29794fac47165b2da487bc34b86c03d75f042002d757dbd89e *rust_ext/src/daemon/task_collab.rs
9f474de45cad2534339c2a9b47001ba80a0d411a23b599d33e84aee47772b6d7 *rust_ext/src/daemon/task_collab_tests.rs
adf6fa609bc9e3eb3df00e3b18f41d7c48762d4c1a02c21e45848986d2f1bb4c *rust_ext/src/daemon/task_collab_tests_prerequisites.rs
4daf5d99b6aa09eb54f0c332ab911ea1ce6cbd6a68b65bb4771201e91574d99a *rust_ext/src/daemon/task_collab_test_support.rs
c35deff19cf71c06a5b0047bbffdef771271868474f9baebc9c6568016778092 *rust_ext/src/daemon/task_collab_types.rs
```

## 11. 未覆盖 / 遗留

1. **未实测**：本 step 全程 0 次 `cargo test` / `cargo build`。所有"不会泄漏"表述均为静态排除，非实测结论。
2. **可达性未实测**：§7 的"这 4 个测试会进入 T6 测试集"由模块路径推导，未用 `cargo test --list` 验证（属 step#2 范围）。
3. **不覆盖触发者角色**：§1 结论 C 已声明，本文件可能是别处泄漏的触发者；step#1 的三候选排序负责此事。
4. **snapshot_id 不可用**：`cw daemon status 1` 显示 `status: null`（无已发布 snapshot），`cw daemon snapshot-list` 的 `generation=29` 是代码图代数、不是 `snapshot.publish` 引用。因此 step#0 report **不带 snapshot_id**（no_snapshot），已在本文件与回执中如实记录。
