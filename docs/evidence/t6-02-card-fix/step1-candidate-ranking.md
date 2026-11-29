# step#1 证据：T6-02 三候选可达性与有界性排序（audit，纯静态只读）

| 项 | 值 |
|---|---|
| task_id | `T-1795911337314-9cb49918` |
| step_id | `S-1795911337322-9d39a608`（step_index 1） |
| action | `audit` |
| assignment_id | `A-235635d31889a890c9d9950c` |
| target_file 白名单 | `rust_ext/src/daemon/job_runner.rs` + `fs_handlers.rs` + `query_compat_handlers.rs` |
| 执行身份 | `agent_id=callwarden-alm-executor` / `instance=cwalm-exec-inst-t6-s0-01` / `session=cwalm-exec-sess-t6-s0-01` / `role=executor` |
| 设计基线 commit | `ff7314abd28b1dbd6fb41d2a63b9dc144c7ee06e` |
| 执行时主仓 HEAD | `019c5c625b9042488652fbabff22be1abf02b707` |
| 证据性质 | **全部为静态读取与只读命令**；`cargo test` / `cargo build` 执行 **0 次** |

## 0. 边界声明

- 本 step 只做静态审计与排序，**不做实测**。`cargo test` / `cargo build` 各 **0 次**。
- **未改任何生产代码**（0 行）；唯一落盘为本证据文件。
- 未 apply / close / supersede；未扩 target_file 白名单。
- **本文不给"已定位根因"结论**。所有因果关联均为静态推断，明确分级见 §5。

## 1. 结论先行

### 1.1 排序（用于决定 S4 定向过滤跑的优先次序）

| 排名 | 候选 | 位置（精确行号） | 机理 | 单次峰值量级 | 可否跨测试累积 | T6 测试集可达性 | 排序理由 |
|---|---|---|---|---|---|---|---|
| **#1** | `summary_read_file_normalized` | `query_compat_handlers.rs:7228`（定义行 7227 / `fs::read` 读点 7228） | 无上限整文件 `fs::read` + 最多 3~4 份内容副本 | **≈3~4 × 单文件大小** | ❌ 否（每次循环迭代结束即 drop） | ✅ **是**（`handle_summary_guardrail_scan` 被 3 处非-ignore 测试调用） | **唯一同时满足"测试可达"+"无上限整文件读"的候选**，优先验证 |
| **#2** | `run_build_graph` 读线程 | `fs_handlers.rs:2520`（=ff7314a:2403，+117） | 无上限整文件 `fs::read`，但**紧跟 `drop(bytes)`**，单读线程顺序处理 | **≈1 × 单文件大小**（瞬时 ≤1 份） | ❌ 否 | ⚠️ **默认测试集不可达**（唯一真实全量 build 在 `#[ignore]` 测试里） | 机理同 #1 但更温和（有 drop、单线程），且默认测试跑不到 |
| **#3** | `JobRunner.jobs` 全局 map | 字段 `jobs` 在 `job_runner.rs:80`（`:85-90` 是 `global_runner`）/ insert `201-216` | **唯一真正无界累积**：只 insert，无任何删除路径 | 单条 entry **亚 KB 级** | ✅ **是**（进程级 OnceLock，永不回收） | ❌ **默认测试集零可达**（无任何测试调 `job_submit`） | 虽是唯一无界累积，但(1)测试不可达 (2)单条亚 KB，需数百万 job 才到 GB |

### 1.2 最重要的诚实结论（请主理人重点裁决）

**三候选按静态证据都不足以解释 15.88GB。** 理由逐条：

- **#1 / #2 都是"单次调用有界"**：峰值 = 单文件大小 × 常数倍，**不跨调用累积**。要达到 GB 级，必须存在一个约 250MB~1GB 的**单个文件**被读入。在 `cargo test` 的临时工作区里（fixture 全是几字节~几 KB 的临时 .sql / .db）不存在这种文件 → 实测期贡献应接近 0。
- **#3 是"无界累积"但两个方向都不成立**：单条 `JobEntry` 亚 KB（见 §2.3 实测字段清单 + `exec_*` 返回体只有计数字段），要凑 15.88GB 需约 1500 万~8000 万次 job；且**没有任何测试触发 `job_submit`**，测试进程里该 map 恒为空。
- 因此：**若 T6 的 15.88GB 确实发生在测试二进制进程内（P-01 已认定单进程真实递增），则源大概率不在这三个候选里**，而是在测试可达的其它路径（例如测试期真实建图、大 `Vec` 收集、`snapshot_state` 之外的全局缓存等）。

→ **这是 scope 层面的信号，需主理人裁决**：S4（定向过滤跑）按现排名执行可以产出"支持/推翻/证据不足"，但若目的是**定位** 15.88GB，可能需要新增候选假设或另立单。**我未自行扩大白名单**（遵守 §5.3 异常矩阵第 8 条）。

## 2. 候选 #3 详解：`job_runner.rs` 全局 map 无回收

### 2.1 结构与单例（精确原文）

`job_runner.rs:62-90`：

```rust
62: /// 单条 job 记录。
63: struct JobEntry {
64:     id: String,
65:     job_type: String,
66:     status: JobStatus,
67:     progress: f64,
68:     result: Option<Value>,
69:     error: Option<String>,
70:     cancel_flag: Arc<AtomicBool>,
71:     created_at: f64,
72:     started_at: Option<f64>,
73:     finished_at: Option<f64>,
74:     /// 落库目标 DB（jobs 表所在库，与读面同源）。None → 纯内存运行。
75:     db: Option<PathBuf>,
76: }
77:
78: /// 进程级 job 注册表（单实例 daemon 内全局唯一）。
79: pub struct JobRunner {
80:     jobs: Mutex<HashMap<String, JobEntry>>,
81:     next_id: AtomicU64,
82: }
83:
84: fn global_runner() -> &'static JobRunner {
85:     static RUNNER: OnceLock<JobRunner> = OnceLock::new();
86:     RUNNER.get_or_init(|| JobRunner {
87:         jobs: Mutex::new(HashMap::new()),
88:         next_id: AtomicU64::new(1),
89:     })
90: }
```

→ `static RUNNER: OnceLock<JobRunner>` 是**进程级单例**，生命周期 = 进程生命周期，**无 Drop 回收**。

### 2.2 insert 点（精确原文）

`job_runner.rs:199-217`：

```rust
199:         {
200:             let mut jobs = runner.jobs.lock().unwrap_or_else(|e| e.into_inner());
201:             jobs.insert(
202:                 id.clone(),
203:                 JobEntry {
204:                     id: id.clone(),
205:                     job_type: job_type.to_string(),
206:                     status: JobStatus::Queued,
207:                     progress: 0.0,
208:                     result: None,
209:                     error: None,
210:                     cancel_flag: Arc::clone(&cancel_flag),
211:                     created_at,
212:                     started_at: None,
213:                     finished_at: None,
214:                     db: db.clone(),
215:                 },
216:             );
217:         }
```

终态写入是**就地改写、不删除**（`job_runner.rs:250-272`）：

```rust
251:         let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
252:         if let Some(entry) = jobs.get_mut(id) {
253:             match outcome {
254:                 Ok(value) => {
255:                     entry.status = JobStatus::Completed;
256:                     entry.result = Some(value.clone());      // 完整结果常驻 + 额外 clone 一份
257:                     entry.progress = 1.0;
...
270:             entry.finished_at = Some(now_ts());
271:         }
```

### 2.3 清理路径穷尽检索（**超出设计工件要求，9 类全覆盖**）

在设计工件只查 `remove` 的基础上，扩展到全部可能的回收形态：

```
$ cd rust_ext/src/daemon
$ for pat in '\.remove(' '\.remove_' 'retain(' '\.clear()' 'drain(' '\.swap(' '\.take()' 'mem::take' 'impl Drop' ; do echo "--- $pat"; grep -n "$pat" job_runner.rs || echo "    [无命中]"; done

--- pattern: \.remove(
    [无命中]
--- pattern: \.remove_
    [无命中]
--- pattern: retain(
    [无命中]
--- pattern: .clear()
    [无命中]
--- pattern: drain(
    [无命中]
--- pattern: .swap(
    [无命中]
--- pattern: .take()
    [无命中]
--- pattern: mem::take
    [无命中]
--- pattern: impl Drop
    [无命中]
```

再穷尽 `jobs` 字段的**全部**访问形态：

```
$ grep -n 'jobs\.' job_runner.rs
200:            let mut jobs = runner.jobs.lock()...      // 取锁
201:            jobs.insert(                              // 唯一的写入
251:        let mut jobs = self.jobs.lock()...            // 取锁
252:        if let Some(entry) = jobs.get_mut(id) {       // 就地改写
277:        let mut jobs = runner.jobs.lock()...          // 取锁
278:        let entry = jobs.get_mut(id).ok_or_else(...   // 就地改写
298:        let jobs = self.jobs.lock()...                // 取锁
299:        let entry = jobs.get(id).ok_or_else(...       // 只读
339:        let jobs = self.jobs.lock()...                // 取锁
341:        for entry in jobs.values() {                  // 只读遍历
```

**判定（已确认，非推断）**：`jobs` map 的完整操作集合 = `insert` / `get_mut` / `get` / `values`。**不存在任何删除、清空、替换、回收路径，也无 `Drop` impl**。任务进入终态（completed/failed/cancelled）后 entry **永久驻留进程内存**。

### 2.4 单条 entry 的内存量级（修正设计工件的隐含假设）

- `JobEntry` **不保存 `params`**（`sed -n '63,76p' | grep -c params` → **0**）。`JobContext`（含 `params: Value`）被 move 进执行线程，执行完即 drop，不驻留。
- `result: Option<Value>` 的来源是各 `exec_*` 的返回，实测均为**计数字段**，例如 `exec_clone_detect`（`job_runner.rs:652-661`）只返回 `total_pairs / type1_pairs / type2_pairs / type3_pairs / scanned_symbols / skipped_symbols / similarity_threshold / min_lines` —— 约 **100~300 字节**。`exec_semgrep`（`:928`）返回 `rules_parsed / files_matched / source` —— 同样极小。
- **结论**：单条 entry 常驻量级 **亚 KB（几百字节）**。要累积到 15.88GB 需约 **1500 万~8000 万条** job。
- 注：`entry.result = Some(value.clone())`（:256）在写入瞬间额外复制一份 result，但随即原始 `value` 被 drop，**不是持久双份**。

### 2.5 可达性（**决定性：默认测试集零可达**）

```
$ grep -rn 'job_submit' --include=*.rs rust_ext/ | grep -v route_matrix.rs | grep -v dispatch.rs
rust_ext/src/daemon/job_executor_handlers.rs:11:  //!（task_rpc：`task.job_submit` + ...）   ← 注释
rust_ext/src/daemon/job_runner.rs:7,104,362,363                                ← 注释 + pub fn 定义
rust_ext/src/daemon/mod.rs:235                                                  ← 注释
rust_ext/src/daemon/snapshot_state.rs:3713,4302,4313,4424                       ← RPC 分派（生产路径）
```

- **全部命中均为生产代码注释或 RPC 分派，无一条来自测试**。
- 唯一调用链：`snapshot_state.rs:4302` 的 `"task.job_submit" =>` 分支（位于 `fn handle_convergence_rpc`，定义于 `snapshot_state.rs:3666`）→ `:4313` `job::rpc_job_submit(...)`。这是**外部 RPC 请求**入口，测试不经过。
- 间接路径排查：`detect_clones_async` / `embed_symbols_async` / `semgrep_scan_async` / `run_semgrep_scan` 在测试代码中**零命中**；`detect_clones` 的测试命中（`clone_detection.rs:1030/1038/1070`）是 `test_detect_clones_core_*`，直接测**核心算法函数**，不经过 job 提交。
- `global_runner()` 全部 7 处调用点均在 `job_runner.rs` 内，测试不触达。

**判定（已确认）**：在 `cargo test --lib` 默认测试集中，`static RUNNER` 不会被初始化（`OnceLock` 惰性），`jobs` map 恒为空 → **候选 #3 对测试期内存的贡献在静态上应为 0**。

> ⚠️ 但候选 #3 对**长跑 daemon 进程**是真实的无界增长缺陷（每次 `task.job_submit` 永久留一条）。这是独立于 T6 的问题，建议另立单，**不并入本卡**。

## 3. 候选 #2 详解：`fs_handlers.rs` 读线程无上限 `fs::read`

### 3.1 双基线锚定（设计工件在冻结基线上正确）

设计工件写 "`fs_handlers.rs:2403` 为无上限整文件读"。该行在**冻结基线 `ff7314a`** 上确为 `std::fs::read`；实跑基线 `82935bf` 相对 `ff7314a` 是**分段常数偏移**，该读点对应 `82935bf:2520`。

> **偏移是分段的，不是全局的**。`ff7314a → 82935bf` 在 `fs_handlers.rs` 上共 4 个 hunk，其中前两个决定行号映射：
> - `@@ -43,6 +43,118 @@`：净增 **112** 行（此后 `> 48` 的行整体 +112）
> - `@@ -2382,10 +2494,15 @@`：净增 **5** 行（此后 `≥ 2392` 的行再 +5）
>
> 故分段常数为：`ff7314a ≤ 2381`（第 2 个 hunk 之前）→ **+112**，如 `2259 ↔ 2371`；`ff7314a ≥ 2392`（第 2 个 hunk 之后）→ **+117**，如 `2403 ↔ 2520`、`2394-2425 ↔ 2511-2542`；`2382–2391` 位于第 2 个 hunk 内部，偏移不恒定（逐行须查 diff），不参与本节换算。
>
> 因此 `+117` 只可贴着 `2403/2520` 或任何 `≥2392` 的行使用；对 `2382` 之前的行号一律用 `+112`（反例：拿 `+117` 去反推 `2259` 会得到 `2254`，错 5 行）。五对映射已实测逐字节相同（`2259↔2371` / `2381↔2493` / `2403↔2520` / `2394↔2511` / `2425↔2542`，`diff` 均无输出）。

```
$ git show ff7314a:rust_ext/src/daemon/fs_handlers.rs | sed -n '2403p'
                let bytes = match std::fs::read(&f.abs_path) {
$ git show 82935bf:rust_ext/src/daemon/fs_handlers.rs | sed -n '2403p'
    // ===== 阶段 0：file_instances 全量预取 + mtime 快路径（单线程，零解析） =====
```

`fs_handlers.rs` 全部 `fs::read` 命中（去掉测试内 14 处）后，**生产路径**共有 4 处整读：

| 行号 | 所属函数 | 形态 |
|---|---|---|
| **2520（=ff7314a:2403，+117）** | `run_build_graph`（定义 `82935bf:2371` = `ff7314a:2259`，+112） | `std::fs::read(&f.abs_path)` + 立即 `drop` |
| 3037 | `handle_build_directory`（3001） | `std::fs::read(&path)` |
| 3400 | `handle_refresh_file`（3376） | `std::fs::read(&real)` |
| 3090 / 3164 | `handle_file_read` / `handle_file_grep` | `read_to_string`（同为无上限整读） |

→ 设计工件描述的机理真实存在，且其行号在冻结基线 `ff7314a` 上正确（锚点见上表首行的双基线并列）。本节按实跑基线 `82935bf` 的 `2520` 分析（与设计工件"读线程 + 背压"语义一致）。3037/3400/3090/3164 同属"无上限整读"类，机理相同，未逐一展开（如需可另列）。

### 3.2 精确原文与 `bytes` 生命周期

`82935bf:fs_handlers.rs:2511-2542`（= `ff7314a:2394-2425`；整块均 ≥2392，故整块统一 -117）：

```rust
2511:     // IO 读线程：读文件 + sha256 + 行数 → 有界 channel（背压：解析慢时阻塞读侧）
2512:     let reader_handle = {
2513:         let fatal = std::sync::Arc::clone(&fatal);
2514:         std::thread::spawn(move || {
2515:             for f in pending {
2516:                 if get_fatal(&fatal).is_some() {
2517:                     break;
2518:                 }
2519:                 // 读文件失败：不产生事件（保持旧行为：该文件仅计入 scanned/seen）
2520:                 let bytes = match std::fs::read(&f.abs_path) {
2521:                     Ok(b) => b,
2522:                     Err(_) => continue,
2523:                 };
2524:                 let hash = sha256_hex(&bytes);
2525:                 let total_lines = bytes.iter().filter(|&&b| b == b'\n').count() as i64;
2526:                 drop(bytes);                                  // ← 显式立即释放
2527:                 let job = ParseJob {
...
2537:                 if job_tx.send(job).is_err() {
2538:                     break;
2539:                 }
2540:             }
2541:         })
2542:     };
```

**判定（已确认，来自原文）**：
- `bytes` 作用域仅限单次循环迭代，**`:2526` 显式 `drop(bytes)`**。
- 读线程**单线程顺序**处理（`for f in pending` 在一个 `thread::spawn` 内），因此**同刻至多 1 个文件内容驻留**。
- `ParseJob` 只携带 `hash`（64 字符 hex）+ `total_lines` + 元数据，**不携带 `bytes`**（:2527-2536）→ 内容不流入 channel，背压不会滞留多个文件内容。
- **无文件大小上限检查**：`std::fs::read` 前未查 `metadata().len()`。故单次峰值 = **单文件大小 × 1**。

**结论**：机理属"瞬时单文件全量"，**不可累积**。要达 GB 级需单个 GB 级文件。

### 3.3 可达性（**决定性：默认测试集不可达**）

`run_build_graph` 的全部调用点：

| 行号 | 上下文 | 默认测试是否执行 |
|---|---|---|
| 2041 | `handle_build_graph`（:2031，同步薄包装） | ❌ 该函数**无生产调用方**（源码注释 :2026 明示），也无测试调用 |
| 2909 | `handle_build_graph_async` 内 | ⚠️ 需 begin 成功后才会跑到 |
| **7336 / 7374** | `r2_full_build_probe` | ❌ **`#[ignore]`**（:7298-7300 原文见下） |

```
$ sed -n '7297,7301p' fs_handlers.rs

    #[ignore]
    #[test]
    fn r2_full_build_probe() {
        let root = std::env::var("R2_PROBE_ROOT").expect("R2_PROBE_ROOT 未设置");
```

`handle_build_graph_async` 的 3 个测试调用点（`fs_handlers.rs:5815 / 5839 / 5864`）均为**失败路径**测试，逐一核对：

- `:5815` `test_async_open_failure_no_flight_leak` —— db 路径父目录被同名文件占用 → 断言 `err.code == "codegraph_schema_init_failed"`；在 `begin` **之前**失败。
- `:5839` 同一测试内第二次调用 —— 已手动 `flights.begin(&root_key)` → 断言 `build_in_progress`；在 `begin` 处失败。
- `:5864` `test_async_db_unconfigured_no_flight_leak` —— `codegraph_db = None` → 断言 `"codegraph db 未配置"`；`begin` 前失败。

→ 三次调用**全部在 `begin` 之前或之处失败**，`run_build_graph`（:2909）**从未进入**。`fs_handlers.rs` 全文 `#[ignore]` 计数为 **2**（两个 ignore 测试）。

**判定（已确认）**：默认 `cargo test --lib` 测试集**不会执行** `run_build_graph`，候选 #2 对测试期内存的静态贡献 ≈ **0**。

## 4. 候选 #1 详解：`query_compat_handlers.rs:7228` 无上限 `fs::read`

### 4.1 精确原文

`query_compat_handlers.rs:7225-7247`（行号与设计工件**精确一致**）：

```rust
7225: /// summary_read_file_normalized —— 复刻 config.read_file_normalized
7226: ///（BOM 检测 + UTF-8 优先 + norm_newlines）。失败返回 None。
7227: fn summary_read_file_normalized(path: &str) -> Option<String> {
7228:     let raw = std::fs::read(path).ok()?;                 // ← 无上限整文件读
7229:     let text = if raw.starts_with(&[0xEF, 0xBB, 0xBF]) {
7230:         String::from_utf8_lossy(&raw[3..]).into_owned()
7231:     } else if raw.starts_with(&[0xFF, 0xFE]) {
7232:         let utf16: Vec<u16> = raw[2..]
7233:             .chunks_exact(2)
7234:             .map(|c| u16::from_le_bytes([c[0], c[1]]))
7235:             .collect();                                  // ← 额外 Vec<u16>
7236:         String::from_utf16_lossy(&utf16)
7237:     } else if raw.starts_with(&[0xFE, 0xFF]) {
7238:         let utf16: Vec<u16> = raw[2..]
7239:             .chunks_exact(2)
7240:             .map(|c| u16::from_be_bytes([c[0], c[1]]))
7241:             .collect();
7242:         String::from_utf16_lossy(&utf16)
7243:     } else {
7244:         String::from_utf8_lossy(&raw).into_owned()
7245:     };
7246:     Some(text.replace("\r\n", "\n").replace('\r', "\n"))
7247: }
```

### 4.2 峰值放大倍数（比设计工件估计更严重）

以 N = 文件字节数计，**UTF-8 无 BOM 分支**的最坏同时驻留：

| 阶段 | 分配 | 累计 |
|---|---|---|
| `:7228` `raw` | N | N |
| `:7244` `String::from_utf8_lossy(&raw).into_owned()` | N | 2N |
| `:7246` `.replace("\r\n","\n")` | ≤N | 3N |
| `:7246` `.replace('\r',"\n")` | ≤N | 4N |

→ **瞬时峰值 ≈ 3~4 × N**（设计工件只写"可产生 raw + text 多份"，实测放大到 4 倍，UTF-16 分支另有 `Vec<u16>` 2N）。

### 4.3 `.ok()?` 的错误吞掉语义

`:7228` `std::fs::read(path).ok()?` —— `io::Result` 的 `Err` 被 `.ok()` 转为 `None` 后由 `?` 直接提前返回 `None`。

- **语义**：文件不存在 / 无权限 / 名称非法等全部 I/O 错误被**静默吞掉**，调用方只看到 `None`，**无法区分"文件不存在"与"读失败"**，也无日志。
- **风险**：若某文件因**内存不足（OOM）**而读取失败，该错误同样被吞为 `None` 并 `continue`，**故障不可观测**。这对一个"无上限整读"函数是危险的组合（失败静默 + 无尺寸上限）。

### 4.4 调用方与可达性（**决定性：默认测试集可达**）

`:7228` 的两个上层 handler：

| handler | 定义行 | 内部调用行 | 测试调用 |
|---|---|---|---|
| `handle_summary_guardrail_scan` | `:6387` | **`:6444`** | ✅ **`query_compat_handlers.rs:9440 / 9485 / 9500`（3 处，同一测试函数内）** |
| `handle_summary_guardrail_check_edit` | `:7503` | `:7527 / 7530 / 7536` | 未见直接测试调用 |

关键：`query_compat_handlers.rs` 全文 `#[ignore]` 计数 = **0** → 上述 guardrail 测试**默认执行**。

`handle_summary_guardrail_scan` 的读取循环（`:6392` / `:6439-6459`）：

```rust
6392:     const MAX_SCAN_FILES: usize = 500;                    // ← 文件数有上限
...
6439:     let mut findings: Vec<Value> = Vec::new();
6440:     for (rel_path, abs_path) in files {
6441:         if abs_path.is_empty() {
6442:             continue;
6443:         }
6444:         let Some(content) = summary_read_file_normalized(&abs_path) else {
6445:             continue;
6446:         };
6447:         let mut per_file = Vec::new();
6448:         per_file.extend(summary_detect_db_safety(&content, &rel_path));
...
6457:             findings.push(obj);
6458:         }
6459:     }
```

**判定（已确认）**：
- **可达**：默认测试集确实经过 `:7228`。
- **文件数有界**：`LIMIT ?2` 由 `MAX_SCAN_FILES = 500` 限制。
- **单文件尺寸无界**：无 `metadata().len()` 检查。
- **不跨迭代累积**：`content` 是 `for` 循环体内的 `let`，每次迭代结束即 drop；只有 `findings`（匹配片段）跨迭代累积，其规模由命中数决定、远小于文件内容。
- **测试期实际贡献 ≈ 0**：三处测试用 `Connection::open_in_memory()` + 临时 `.sql` 文件（几字节~几十字节），`abs_path` 指向临时小文件；不存在大文件。

→ 候选 #1 的**真实风险场景在 daemon 生产路径**：某 workspace 的 `file_instances` 里若有超大文件（如 GB 级日志/生成物），单次 `guardrail_scan` 即可瞬时吃 3~4× 该文件大小。这与"测试期 15.88GB"不是同一场景。

## 5. 静态推断 vs 已确认（严格分级）

### 5.1 已确认（源码原文/命令输出直接支撑，可复核）

| # | 结论 |
|---|---|
| C1 | `JobRunner.jobs` 的全操作集 = `insert/get_mut/get/values`；全文件 `remove/retain/clear/drain/swap/take/mem::take/impl Drop` **9 类清理形态零命中** |
| C2 | `JobEntry` **不保存** `params`；`result` 来源为 `exec_*` 的计数字段（约 100~300 字节） |
| C3 | `job_submit` 在 `rust_ext` 中**无任何测试调用**；仅 `snapshot_state.rs:4302/4313` 的 RPC 分派 |
| C4 | `r2_full_build_probe` 是 `#[ignore]`；其内是唯一真实全量 `run_build_graph` 调用（:7336/:7374） |
| C5 | `handle_build_graph_async` 的 3 个测试调用点（5815/5839/5864）全在 `begin` 前/处失败，`run_build_graph`(:2909) 未进入 |
| C6 | `ff7314a:2403` ≡ `82935bf:2520` 读后同区块内显式 `drop(bytes)`（`ff7314a:2409` ≡ `82935bf:2526`），单读线程顺序，`ParseJob` 不携带内容 |
| C7 | `query_compat_handlers.rs` `#[ignore]` 计数 = 0；`handle_summary_guardrail_scan` 被 :9440/9485/9500 测试调用 → `:7228` 测试可达 |
| C8 | `MAX_SCAN_FILES = 500` 限制文件数；单文件尺寸无上限；`content` 每次迭代 drop，不累积 |
| C9 | 设计工件 `fs_handlers.rs:2403` 在冻结基线 `ff7314a` 上正确（该行确为 `std::fs::read`）；实跑基线 `82935bf` 按分段常数偏移（hunk 之后 +117 / hunk 之前 +112）对应读点为 `2520`。**工件无需修正** |
| C10 | `query_compat_handlers.rs:7228` 行号与设计工件精确一致（定义行 `7227` / `fs::read` 读点 `7228`） |

### 5.2 静态推断（**假设**，未实测，禁止当结论引用）

| # | 推断 | 状态 |
|---|---|---|
| A1 | 三候选与 15.88GB 的因果关联 | `assumption` —— 本 step 未测；且 §1.2 判定三者静态上均不足以解释 GB |
| A2 | 候选 #1 在 daemon 生产路径遇到大文件时可达 GB 级 | `assumption` —— 取决于真实 `file_instances` 是否存在大文件，未核查数据 |
| A3 | 15.88GB 的真实源在这三候选之外 | `assumption` —— 由 §1.2 的排除推理得出，**需 S3/新假设验证** |
| A4 | 测试期该 4 个测试的具体 RSS 贡献 | `assumption` —— 未实测（step#2 才有量测权） |

## 6. 排序判据说明（为何 #1 > #2 > #3）

排序依据是 **"可达性 × 无界性"** 两个维度的乘积，而非单一"代码看起来危险"：

```
候选       测试可达   单次无界   可累积   综合
#1 :7228      ✅        ✅       ❌     可达且无界 → 优先验证
#2 :2520      ❌        ✅       ❌     无界但不可达 → 次要（=2403，+117）
#3 jobs map   ❌        ✅       ✅     唯一可累积，但不可达 + 单条亚KB → 最末
```

说明：
- 若目标是"解释测试期 15.88GB"，可达性是**一票否决**项 —— 不可达的代码路径不该在测试进程里分配任何内存。#2/#3 因此排在后面。
- 但 #3 是**唯一无界累积**机制，若将来证据表明观测对象是 daemon 长跑进程（而非测试二进制），排序应反转。这一点必须写进交接，防止后人误读排名。

## 7. 复现指南（全部只读）

```bash
cd /c/git_work/callwarden/rust_ext/src/daemon

# --- 候选 #3：清理路径穷尽 ---
for pat in '\.remove(' 'retain(' '\.clear()' 'drain(' '\.swap(' '\.take()' 'mem::take' 'impl Drop'; do
  echo "--- $pat"; grep -n "$pat" job_runner.rs || echo "  [无命中]"
done
grep -n 'jobs\.' job_runner.rs          # 只有 insert/get_mut/get/values

# --- 候选 #3：测试可达性 ---
grep -rn 'job_submit' --include=*.rs /c/git_work/callwarden/rust_ext/ | grep -v route_matrix | grep -v dispatch
# 期望：只有注释与 snapshot_state 的 RPC 分派

# --- 候选 #2：行号与 ignore 边界 ---
git show ff7314a:rust_ext/src/daemon/fs_handlers.rs | sed -n '2403p'   # 冻结基线：确为 fs::read
sed -n '2403p'  fs_handlers.rs          # 82935bf 工作树：注释行（该编号只在 ff7314a 成立；读点在 2520，+117 仅对 hunk 之后成立）
sed -n '2511,2542p' fs_handlers.rs      # 读线程 + drop(bytes)
sed -n '7297,7301p' fs_handlers.rs      # #[ignore] #[test] r2_full_build_probe
grep -c '#\[ignore\]' fs_handlers.rs    # 2

# --- 候选 #1：可达性与上限 ---
sed -n '7225,7247p' query_compat_handlers.rs
sed -n '6392p;6439,6459p' query_compat_handlers.rs   # MAX_SCAN_FILES + 读循环
grep -c '#\[ignore\]' query_compat_handlers.rs       # 0 → 测试默认执行
grep -n 'handle_summary_guardrail_scan' query_compat_handlers.rs  # 含 :9440/:9485/:9500 测试调用
```

## 8. 产物核验

本 step 不涉及二进制/构建产物，无产物核验项。三候选源文件 sha256 指纹（供 reviewer 对齐复核对象，执行时实测）：

```
9bc81de4c791d013874d3ea77766098ef75f344ba202db0f18c027f295975150 *rust_ext/src/daemon/job_runner.rs
be16f3070192b472e54eb3b7833c6c4886b963656b4f45613e74c702a9edb0ff *rust_ext/src/daemon/fs_handlers.rs
6fb9750ef93701df1f2f4615aa758c1e49c559639132da2d3e6316d01c1ff6ca *rust_ext/src/daemon/query_compat_handlers.rs
```

复现：`cd /c/git_work/callwarden && sha256sum rust_ext/src/daemon/{job_runner,fs_handlers,query_compat_handlers}.rs`

## 9. 未覆盖 / 遗留（如实）

1. **未实测**：`cargo test` / `cargo build` 各 0 次。所有"贡献≈0"均为静态判断。
2. **§1.2 是本次最重要的产出，也是最大的不确定性**：三候选静态上都不足以解释 15.88GB。若主理人仍要求 S4 定向过滤跑，产出可能是"证据不足"而非"定位到源"。**建议在 S3 之前先决定是否新增候选假设**（我未自行扩白名单）。
3. **候选 #2 只展开了 2520（=ff7314a:2403，+117）**；同文件的 3037 / 3400 / 3090 / 3164 也属"无上限整读"类，机理相同但未逐一定位其测试可达性（若需可另列，属白名单内）。
4. **候选 #1 的 daemon 生产风险**（大文件 → 3~4× 峰值）依赖真实 `file_instances` 数据，**未核查**数据现状。
5. **候选 #3 的独立缺陷**（job map 永不回收）建议另立单 —— 但它不是 T6 测试期泄漏源。
6. **未核查**：`snapshot_state` 之外的其它全局缓存（`OnceLock` / `lazy_static`）是否被测试触达。这属白名单外，需主理人批准后才能查。
