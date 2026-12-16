# REQ-15 · HTTP-DEBT-01：http_server.rs 拆分设计及可独立验收的实施顺序

| 项 | 值 |
|---|---|
| 卡号 | T-1797347833858-06f4528c（dispatch REQ15-7844b4a5-HTTP-DEBT-01） |
| 步骤 | S-1797347833869-0798ab98（step #0，action=audit，唯一白名单文件即本报告） |
| 基线 | `7844b4a5da336abcc97d3c0fed2bd9ffd23211cd`（canonical `C:/git_work/callwarden`，隔离工作树 `/c/git_work/cw-httpdebt01-t1797347833858`） |
| 冻结说明 | `HTTP-DEBT-01/brief.md`，SHA256 `dc2eba49c952105f225e6ef70cc8b1279aeb93dfe63e17362fcb96b8b690def9`（已核一致） |
| 目标文件 | `rust_ext/src/daemon/http_server.rs`（基线 7964 行，SHA256 `a87000511580a356f182e69c21f2cc0ec20f30f1fbd6ca2abee7857056604f28`） |
| 结论性质 | **设计验收，不含任何代码改动。本报告通过 ≠ 拆分完成；代码实施须另行建卡。无运行时行为或性能结论。** |

证据目录：`HTTP-DEBT-01/evidence/T-1797347833858-06f4528c/`（冻结清单 `static-checklist-frozen.md`、`baseline_recount.txt`、`graph_file_symbols.txt`、`graph_callers.txt`、`test_names.txt`、注册/领取/租约回执）。下文 [B-x] 编号均指冻结清单条目。

---

## AC1 固定基线盘点

### 1.1 行数复算（可复跑）

```bash
cd /c/git_work/callwarden && git rev-parse HEAD          # 7844b4a5da336abcc97d3c0fed2bd9ffd23211cd
wc -l rust_ext/src/daemon/http_server.rs                 # 7964
git show 7844b4a5:rust_ext/src/daemon/http_server.rs | wc -l   # 7964
git show 7844b4a5:rust_ext/src/daemon/http_server.rs | sha256sum   # a8700051…4f28（与工作树逐字节一致）
python -c "open('rust_ext/src/daemon/http_server.rs','rb').read().decode('utf-8')"   # UTF-8 OK，290298 字节
```

**7964 行，与冻结说明预期一致。** 工作树与 `git show` 基线版本 SHA256 相同，本报告全部行号以该版本为准（[B1]）。

### 1.2 现有模块构成

文件头通过 `#[path]` 已外置 3 个兄弟子模块（`http_server.rs` 23-33 行声明，[B2.2]）：

| 已外置模块 | 行数 | 说明（本卡只读引用，**不重复计入待迁出**，[B6]） |
|---|---|---|
| `pki_api.rs` | 1918 | PKI：CA/证书签发、rotate-ca、LocalCa/PkiError |
| `pki_handlers.rs` | 212 | `/v1/enroll`、`/v1/enroll/renew` handler |
| `auth_principal.rs` | 1102 | principal 身份层与 workspace 授权（含吊销热更新、`MAX_CONNECTION_AGE`） |

另有 `server.rs`（112 行）承载 transport 线程 spawn（`spawn_http_transport` / `spawn_http_transport_prebound`），已独立（[B6.2]）。

**待迁出的只有 `http_server.rs` 本体 7964 行**，其内部按段落注释（[B2.1]）与源码回读分为以下职责区：

| # | 职责区 | 行段 | 行数 | 内容 |
|---|---|---|---|---|
| R1 | 模块文档与依赖 | 1-67 | 67 | ADR-002 单轨 HTTPS+mTLS 契约说明；`#[path]` 声明；use |
| R2 | 常量与错误 | 69-138 | 70 | `MAX_BODY_BYTES`(64MiB)、`SECURITY_PROFILE`、`MANIFEST_SCHEMA`、`HttpServerError` + Display/Error/From |
| R3 | 端点配置 | 140-232 | 93 | `HttpServerConfig`（14 字段）、`HTTP_PROFILE_ENV`、`validate_security_profile_from_env`、`remote_bind_allowed_from_env` |
| R4 | mutation 去重存储 | 234-462 | 229 | `DedupStore`（StdMutex<rusqlite::Connection>）、`DedupCheck`、`DEDUP_DDL`、`DEDUP_RETENTION_SECS`(24h)、open/check_and_reserve/store_result |
| R5 | 共享状态 | 464-502 | 39 | `JobRecord`、`AppState<S>`（7 个 Arc 字段）+ Clone |
| R6 | 绑定与校验 | 504-555 | 52 | `resolve_loopback`、`validate_loopback_bind`、`resolve_bind` |
| R7 | 预绑与启动编排 | 557-754 | 198 | `BoundHttp`、`bind_http`、`serve`、`serve_prebound`（bind_scope→compat worker→manifest 回写→dedup→principal_registry→build_router→watcher→accept_loop）、`http_drain_timeout` |
| R8 | TLS 证书热加载 | 756-946 | 191 | `HotTls`（Arc<RwLock<Arc<ServerConfig>>>）、`TlsReloadOutcome`、`reload_tls_now`、`process_tls_reload`、`tls_reload_watcher`、`watcher_loop`（1s 哨兵 + 6h 周期 + 30s 退避） |
| R9 | 连接生命周期 | 948-1052 | 105 | `accept_loop`：JoinSet 在途连接、stop→drain（100ms tick）、每新连接重建 TlsAcceptor（热切换语义）、`MAX_CONNECTION_AGE` 兜底 |
| R10 | 孤儿入口 | 1053-1084 | 32 | `run_http_transport`（见 1.4，无调用方） |
| R11 | 中间件与授权 | 1086-1205 | 120 | `enforce_max_body_size`(413)、`TlsPeer`、`tls_peer_of`、`CLIENT_CERT_EXEMPT_PATHS`(/health、/v1/enroll)、`AuthPrincipal`、`authorize_principal`(403) |
| R12 | 路由 | 1207-1233 | 27 | `build_router`：10 条路由 + 2 层中间件 + with_state |
| R13 | 处理器 | 1235-2198 | 964 | health/capabilities/meta_tools、`COMPAT_ROUTE_WHITELIST`(当前 0 项)+`compat_route`、`rpc_handler`(210)、`validate_rpc_envelope`(99)、`rpc_multipart_handler`(276)、`jobs_handler`(157)、`job_get_handler`/`job_cancel_handler` |
| R14 | 响应构造 | 2200-2323 | 124 | `json_response`、`json_rpc_error`、`build_rpc_response`、`jsonrpc_int_code` |
| R15 | 身份与工具 | 2325-2435 | 111 | `synthetic_local_owner_peer`、`http_authority_id`、`http_manifest_filename`、`http_manifest_dir`、`current_git_commit`、`compute_binary_sha256`、`sha256_hex`、`now_unix`、`make_id` |
| R16 | Manifest | 2437-2771 | 335 | `build_manifest`(v2)、`canonical_json`、`publish_manifest_atomic`、`refuse_if_manifest_owned_by_live_daemon`、`publish_manifest_windows`(SDDL) |
| R17 | Capability registry | 2773-6005 | 3233 | `build_capability_registry` **单函数 3134 行**（2790-5923，声明式 `add(...)` 行表）+ 4 个校验常量 + `validate_capability_rows`（fail closed） |
| R18 | 单元测试 | 6007-7964 | 1958 | `#[cfg(test)] mod tests`（6012 行起）：51 个真实测试 + 17 个夹具（详见 1.3） |

合计 7964 行（各区内容行相加 = 7948，另加 16 个区间分隔空行：68、139、233、463、503、556、755、947、1085、1206、1234、2199、2324、2436、2772、6006，逐段可复算）。

### 1.3 测试区与测试清单

- `mod tests` 位于 6012-7964（1953 行，[B2.4]），内部 69 个 fn（[B2.4]）：**51 个真实测试**（`#[test]` 23 + `#[tokio::test]` 28，[B2.5]）+ 1 个无属性夹具 `test_pki` + 16 个其他夹具（`spawn_server_with`、`raw_request_with_conn`、`tls_connect_with`、`multipart_body` 等，全列见 [B5.3]）。
- 52 个 `test_*` 名称全表见证据 `test_names.txt`（机器提取，可复跑：`grep -oE '^    (async )?fn test_[a-z0-9_]+' rust_ext/src/daemon/http_server.rs`）。
- 按职责分组的测试归属（切片复验引用，逐名存在于 [B5.2]）：manifest 13、dedup 4、capability registry 5、TLS 热加载 4、auth/accept/shutdown 6、router/handlers/rpc 22（含 multipart 9、envelope 4）、其他 1。
- **`rust_ext/tests/` 集成测试不触及 http_server**（仅 `timing_flag.rs` 注释提及）；全部 HTTP 测试都在本文件 `mod tests` 内（源码回读）。

### 1.4 关键符号、调用者与可见性

图谱（daemon `get_file_symbols`，file_instance_id 1587，**95 个符号** #939970-#940064，[B3.1]）与源码双重核对：

| 符号 | 图谱 id | 行段 | 可见性 | 调用者（图谱 @行 / 源码补充） |
|---|---|---|---|---|
| `bind_http` | #940003 | 581-630 | pub | `serve`@641；`cw_daemon.rs:1546、3789`（跨 crate，源码 grep） |
| `accept_loop` | #940020 | 961-1052 | **private** | `serve_prebound`@740；测试直调（源码） |
| `run_http_transport` | #940021 | 1058-1084 | pub | **无调用者**（图谱 0；全仓 grep 仅定义处；其 doc 注释 1057 行自述"当前仓库内无调用方，生产启动走 server.rs::spawn_http_transport_prebound"） |
| `process_tls_reload` | #940017 | 848-861 | pub | `watcher_loop`@904；测试直调（源码 7458/7463/7482） |
| `build_router` | #940028 | 1207-1233 | pub | `serve_prebound`@728 |
| `serve` | #940004 | 633-643 | pub | `run_http_transport`@1078；`server.rs::spawn_http_transport`@60 |
| `serve_prebound` | #940005 | 649-742 | pub | `serve`@642；`server.rs::spawn_http_transport_prebound`@102 |

**生产启动链**（源码回读，[B4.8]）：`cw_daemon.rs`（bin；1546/3789 预绑 `bind_http` 并早期发布 manifest）→ `server.rs::spawn_http_transport_prebound`（1807/4039 调用）→ `serve_prebound` → `build_router`@728 → `tls_reload_watcher`@734 → `accept_loop`@740。`serve` 仅被 `run_http_transport`（孤儿）与 `server.rs::spawn_http_transport` 引用。

### 1.5 共享状态与锁（拆分不可改变项）

| 状态 | 类型/锁 | 持有者 |
|---|---|---|
| `AppState.state` | `Arc<TokioMutex<S>>` | 全部 handler、serve_prebound（bind_scope 写入） |
| `AppState.jobs` | `Arc<StdMutex<HashMap<String, JobRecord>>>` | jobs/multipart/refresh handler |
| `DedupStore.conn` | `StdMutex<rusqlite::Connection>` | rpc/multipart/jobs 的 mutation 去重 |
| `HotTls.cell` | `Arc<RwLock<Arc<rustls::ServerConfig>>>` | accept_loop（每连接 `get`）、watcher（`swap`） |
| `CAPABILITY_REGISTRY_CACHE` | `static OnceLock` | capabilities_handler |
| `shutdown_flag` | `Arc<AtomicBool>` | config 持有；accept_loop tick、daemon.shutdown |
| `principal_registry` | `Arc<PrincipalRegistry>`（外置 auth_principal） | authorize_principal 中间件 |

### 1.6 依赖

- 外部 crate：axum 0.8、hyper 1、hyper-util、tokio、tokio-rustls、rustls、serde_json、sha2、rusqlite（use 区 38-67 行源码回读）。
- 内部模块：`super::compat_adapter`（CompatAdapter/Config）、`super::dispatch`（DaemonStateExt、PeerCredential、current_daemon_owner_key、is_protected_mutation、InlinePayload）、`super::serialization::SerializationPoint`、`super::SCHEMA_VERSION`、`crate::daemon::peercred::PrincipalIdentity`、`crate::daemon::task_loop::strict_transport`、`pki_api`、`auth_principal`、`pki_handlers`。
- 被跨文件使用（pub API 面，源码 grep [B4]）：`cw_daemon.rs` 用 `bind_http`、`HttpServerConfig`、`BoundHttp`、`HttpServerError` 三变体、`http_authority_id`、`http_manifest_dir`、`http_manifest_filename`、`pki_api::*`；`server.rs` 用 `serve`、`serve_prebound`、`HttpServerConfig`、`BoundHttp`；`last_gasp.rs` 用 `http_manifest_dir`、`current_git_commit`、`compute_binary_sha256`；`single_instance.rs`、`config.rs`、`services/pki.rs` 用 `http_manifest_dir` 等。

### 1.7 图谱范围、缺失与源码回读依据

- **范围**：daemon 图谱对本文件收录 95 个符号（#939970-#940064），锚点行号与基线源码逐一一致（[B3.2]）。
- **缺失**（[B3.3]，记录为缺口，不在本卡补建）：① `mod tests`（6012-7964）整体未入图——52 个测试名与 17 个夹具无符号记录；② 跨 crate 边 `cw_daemon.rs→bind_http` 未入图；③ 测试对 `accept_loop`/`process_tls_reload` 的直调未入图。
- **污染**（[B3.4]）：短名 `get_callers` 会返回历史文件实例（绝对路径旧 id 3497xx，如 `server.rs:447 start_server→accept_loop` 在当前 112 行的 server.rs 中不存在）与 `evidence/T-1795513761767-d77a6c10/f595dac-http_server.rs` 副本行；本报告一律按当前实例行号过滤核对。
- **源码回读依据**：全部行号来自基线 `git show 7844b4a5` 与工作树逐字节一致版本上的 grep/awk/sed 实测；图谱行号仅作交叉验证，冲突时以源码为准。

---

## AC2 拆分方案对比

### 2.0 规则 47 阈值对照（docs/agent-lessons.md §6 规则 47）

| 阈值 | 规则 47 要求 | 本文件现状 |
|---|---|---|
| >800 软阈值 | 规划时说明是否顺带拆分；新增 >200 行须提拆分建议 | 7964 行，远超 |
| >1500 硬阈值 | 禁止新建超线文件、禁止既有文件越线；触碰超线文件须记录行数并提出**按职责**的可执行拆分方案 | 7964 行 = 硬阈值 5.3 倍 |
| >3000 灾难线 | 必须立独立技术债任务，不得以"只改几行"继续累积 | 7964 行 = 灾难线 2.65 倍（本卡即该独立技术债任务） |

规则 47 同时明确：拆分必须按职责（参考 `task_collab*.rs` 21 文件/最大 1847 行、`task_loop/` 29 文件/最大 1477 行的先例，mod 只聚合），**禁止机械按行切**；测试文件同标准；常量表等可豁免但须显式记录理由。**未决项**见 §2.5。

### 2.1 方案 A（选定）：职责域垂直拆分为 `http_server/` 子目录模块

**拓扑**：保留 `rust_ext/src/daemon/http_server.rs` 作为模块根（Rust 2018 允许 `http_server.rs` + `http_server/` 目录共存），逐步把 R2-R17 迁入子模块，根文件最终只剩模块文档、`mod` 声明与 `pub use` 再导出。**关键收益：`#[path = "pki_api.rs"]` 等三个外置声明相对根文件目录解析，根文件不移动则它们零改动**（源码回读 23-33 行）。

**迁移目标与每阶段预计行数**（纯搬移 + 再导出，估算 ±10%）：

| 新文件 | 职责（源行段） | 预计行数 |
|---|---|---|
| `http_server/error.rs` | HttpServerError + impls（R2 部分） | ~45 |
| `http_server/config.rs` | 常量 + HttpServerConfig + env 校验（R2/R3） | ~125 |
| `http_server/dedup.rs` | DedupStore 全族（R4） | ~235 |
| `http_server/state.rs` | JobRecord + AppState（R5） | ~45 |
| `http_server/tls_reload.rs` | HotTls/Outcome/reload/process/watcher（R8） | ~195 |
| `http_server/accept.rs` | accept_loop（R9） | ~110 |
| `http_server/auth.rs` | body 中间件 + TlsPeer/authorize（R11） | ~125 |
| `http_server/router.rs` | build_router（R12） | ~30 |
| `http_server/handlers/` | health/meta、rpc、envelope、multipart、jobs（R13，可 1-3 个文件） | ~970 |
| `http_server/respond.rs` | 响应构造（R14） | ~128 |
| `http_server/identity.rs` | 身份/工具 9 fn（R15） | ~115 |
| `http_server/manifest.rs` | manifest 构建/原子发布/活进程守卫（R16） | ~340 |
| `http_server/capability_registry.rs` | 行表 + validate（R17；S3b 再按类别分文件，单文件 ≤1500） | ~3240→拆后 ≤1500/文件 |
| `http_server/bind.rs` | resolve_*/BoundHttp/serve/serve_prebound/drain/run_http_transport（R6/R7/R10） | ~230 |
| `http_server/tests/` | 51 测试 + 夹具按职责组拆 4-6 个文件（R18） | ~1960 |
| 根 `http_server.rs` | 文档 + mod 声明 + pub use | ~180 |

**依赖方向（DAG，箭头=依赖）**：

```text
error ← config ← dedup ← state ← handlers ← router ← bind
  ↑        ↑       ↑                  ↑
respond ←←← handlers/auth      tls_reload ← config/pki_api/manifest
identity ← manifest/capability_registry（叶子）
accept ← tls_reload/auth/router
```

- 叶子层：error、config、respond、identity、manifest、capability_registry（仅依赖 config/identity/pki_api）。
- 中间层：dedup→error/config；state→config/dedup；auth→respond/auth_principal；tls_reload→config/manifest/pki_api；handlers→state/respond/identity/capability_registry/strict_transport；accept→tls_reload/auth/router。
- 编排层：bind→config/dedup/state/tls_reload/manifest/router/accept（唯一高扇入点，最后迁出）。

**避免循环依赖的办法**：① 共享类型（AppState、HotTls、HttpServerConfig、DedupStore）先下沉到无下游依赖的 state/tls_reload/config/dedup 叶子，编排层单向引用；② `bind.rs` 是唯一允许"什么都能引"的编排模块，handlers 层禁止反向 import bind；③ 再导出只在根文件发生，子模块间用 `super::` 互引，禁止跨层回引；④ 每切片后跑 `cargo check -p callwarden-core && cargo check -p cw-daemon`，环会在编译期暴露（Rust 模块环即编译错误）。

### 2.2 方案 B（否决）：传输面 / API 面两分

把 R6-R10（bind/serve/accept/tls）留作 `http_server.rs` "传输面"，R4/R5/R11-R17（dedup/state/handlers/registry）抽为兄弟模块 "API 面"。

**失败模式**：API 面需要 `AppState`/`DedupStore`（若留在传输面则 API→传输），传输面 `serve_prebound` 需要 `build_router`（传输→API）——**模块级循环依赖**，Rust 直接编译失败。解环必须把 state/dedup/config 再抽到中立第三模块，最终收敛为方案 A 的分层形态，等于多绕一步且中间态不可交付、不可独立验收。**否决理由：循环依赖 + 中间态无独立可编译点。**

### 2.3 方案 C（否决）：机械按行分片（`http_server_part1.rs`/`part2.rs`…）

**失败模式**：同一职责的符号被切到不同文件（如 rpc_handler 与其 validate_rpc_envelope、DedupStore 与其调用方分离），review 无法按职责审；两个任务只要各改半片就共写冲突，违反规则 40 所有权不相交判据；规则 47 明文禁止。**否决理由：违反规则 47 的显式禁止 + ownership 不可并行。**

### 2.4 选择结论

选**方案 A**：与仓内 `task_collab*.rs`/`task_loop/` 先例同构（规则 47 点名参考）、每阶段有独立可编译点、根文件再导出保证 `crate::daemon::http_server::X` 外部路径零变化（`cw_daemon.rs`/`server.rs`/`last_gasp.rs` 等调用方零改动）、`#[path]` 外置三模块零改动。方案 B/C 的否决理由如上。

### 2.5 规则 47 阈值与未决项

1. **capability_registry 行表**：`build_capability_registry` 单函数 3134 行，本质是声明式元数据表（`add(...)` 闭包行）。拆出后整文件仍 ~3240 行 >3000 灾难线。**未决**：S3b 按表内既有类别注释（H1/H4C 等）拆为 rows_* 文件（每文件 ≤1500，轻微结构性改动：闭包提升为共享行构造器）；或按规则 47"常量表"申请豁免（须在文件头记录理由）。豁免与拆分的选择权归 Planner，本卡只立靶。
2. **测试区**：1953 行 >1500 硬阈值，按规则 47"测试文件同标准"须拆；具体分组（建议按 §1.3 的 7 组归并为 4-6 文件）由实施卡冻结，本卡给出分组依据（B5.2）。
3. **`run_http_transport` 孤儿**：无调用方，doc 自述生产不走此路径。属**相邻缺陷/死代码候选**，删除与否超出本卡范围（本卡禁改代码），登记为 adjacent finding，交后续卡决定（删除可再减 32 行）。
4. **可见性策略**：迁出符号跨子模块引用需 `pub(super)`（仅 http_server 树内可见），根文件 `pub use` 保持对外 `pub` 面不变。该策略须 Reviewer 认可后由实施卡执行。

---

## AC3 有序切片（可单独提交/测试/回滚）

**全局约束**：以下每片都写 `http_server.rs`（删被迁代码 + 加 mod/pub use），**共写 http_server.rs 的切片必须串行**，按 S1→S10 顺序执行，不得并行派工；单执行体、单工作树。每片独立提交（hunk 级、含 task_id）、独立复验、可独立 revert。

**语义不变承诺（全部切片）**：不改 HTTPS+mTLS 握手与免证书路径（/health、/v1/enroll）、不改 SAN URI 授权与 403 语义、不改 10 条路由与 JSON-RPC 2.0 envelope/错误码（E_*）、不改去重/幂等语义、不改上述 §1.5 全部锁与兼容约定、不改 manifest v2 结构与原子发布语义。

**通用复验命令**（每片必跑，工作树内）：

```bash
cargo check -p callwarden-core && cargo check -p cw-daemon     # 编译 + 外部 API 面不变
cargo test -p callwarden-core --lib http_server                # 51 个测试全过
cargo test -p callwarden-core --lib http_server 2>&1 | grep "test result"   # 行数=51 不变
git diff --check                                                # 无空白错误
```

---

### S1 error.rs + config.rs（纯叶子，~165 行迁出）

- **白名单**：`rust_ext/src/daemon/http_server.rs`、新增 `rust_ext/src/daemon/http_server/error.rs`、`rust_ext/src/daemon/http_server/config.rs`。
- **冲突文件**：仅 `http_server.rs`（后续每片同，不再重复列）。
- **必要依赖**：无（error 零依赖；config 仅依赖 error）。
- **现有测试**：`test_http_manifest_dir_prefers_callwarden_home`、`test_http_manifest_dir_trims_callwarden_home`、`test_http_manifest_dir_ignores_blank_callwarden_home`、`test_http_manifest_dir_falls_back_to_default_data_root`、`test_nonloopback_bind_rejected_no_manifest`（config 路径与 bind_spec 校验路径）。
- **正例**：`grep -c "pub enum HttpServerError" rust_ext/src/daemon/http_server/error.rs` = 1；根文件出现 `pub use error::*; pub use config::*;`；`cargo check -p cw-daemon` 过（`HttpServerError::RemoteNotAllowed` 等 bin 侧引用路径不变）。
- **负例**：`grep -c "pub enum HttpServerError" rust_ext/src/daemon/http_server.rs` = 0（不得留重复定义）；`cargo check` 失败即回滚（漏导出的编译期捕获）。
- **回滚触发**：51 测试任一失败 / bin 编译失败 / 测试计数 ≠ 51 / diff 出白名单。

### S2 respond.rs + identity.rs（纯叶子，~243 行迁出）

- **白名单**：`http_server.rs` + 新增 `respond.rs`、`identity.rs`。
- **必要依赖**：respond→error；identity→config（`http_authority_id` 用 `SECURITY_PROFILE`? 源码回读后以实际为准，编译期定）。
- **现有测试**：`test_synthetic_local_owner_peer_collapses_to_daemon_owner`、`test_structured_business_error_preserved_200`（走 `build_rpc_response`/`json_rpc_error`）。
- **正例**：`json_rpc_error` 在 respond.rs 且根文件再导出；`http_manifest_dir` 在 identity.rs 且 `single_instance.rs`/`config.rs`/`last_gasp.rs` 零改动编译通过。
- **负例**：根文件 `grep -c "fn json_rpc_error"` = 0；重复定义 = 0。
- **回滚触发**：同通用 + `last_gasp.rs`/`single_instance.rs` 编译失败（说明再导出遗漏）。

### S3 capability_registry.rs（~3240 行迁出，本片收益最大）

- **白名单**：`http_server.rs` + 新增 `capability_registry.rs`（S3a）；S3b 再拆 `capability_registry/rows_*.rs`（白名单追加该目录）。
- **必要依赖**：→config（常量）、respond（无）、serde_json。
- **现有测试**：`test_capability_registry_valid_rows_pass`、`test_capability_registry_duplicate_method_fails_closed`、`test_capability_registry_task_plane_exclusion_contract`、`test_capability_registry_invalid_enum_fails_closed`、`test_capabilities_methods_map`。
- **正例**：`build_capability_registry`/`validate_capability_rows` 整体搬出（含 5929-5947 常量）；`CAPABILITY_REGISTRY_CACHE` 留 handlers 或随迁（编译期定，不改变 OnceLock 语义）；`grep -c "fn build_capability_registry" http_server.rs` = 0 且新文件 = 1。
- **负例**：行表 `add(...)` 调用序列不得增删行（`grep -c '        "' capability_registry.rs` 与搬移前基线计数一致——行表条目数可复算）；S3b 后单文件 ≤1500 或豁免理由入文件头。
- **回滚触发**：5 个 registry 测试任一失败；行表条目计数变化（语义漂移信号）。

### S4 manifest.rs（~340 行迁出）

- **白名单**：`http_server.rs` + 新增 `manifest.rs`。
- **必要依赖**：→config、identity、pki_api（LocalCa/ServerCertificate/PreviousCa 类型）。
- **现有测试**：`test_prebind_publishes_manifest_and_accepts_connect`、`test_manifest_publish_allows_missing_manifest`、`test_manifest_publish_allows_dead_daemon_manifest`、`test_manifest_publish_allows_self_manifest`、`test_manifest_publish_refuses_live_daemon_manifest`、`test_manifest_publish_allows_corrupt_manifest`、`test_publish_manifest_atomic_refuses_live_owner`。
- **正例**：`publish_manifest_windows` 的 SDDL 范式注释随迁（pki_api.rs 注释引用它，路径语义不变）；活进程守卫行为测试全过。
- **负例**：`grep -c "fn publish_manifest_atomic" http_server.rs` = 0。
- **回滚触发**：7 个 manifest 测试任一失败（守卫语义敏感，一票回滚）。

### S5 dedup.rs + state.rs（~280 行迁出）

- **白名单**：`http_server.rs` + 新增 `dedup.rs`、`state.rs`。
- **必要依赖**：dedup→error；state→config/dedup/dispatch（DaemonStateExt）/serialization/compat_adapter/auth_principal。
- **现有测试**：`test_duplicate_mutation_request_id_returns_original`、`test_dedup_stale_placeholder_cleaned_on_open`、`test_dedup_failure_response_not_cached_retry_is_first`、`test_dedup_success_response_still_replayed`。
- **正例**：`AppState` 字段类型与锁类型逐字节不变（TokioMutex/StdMutex/Arc 包装原样）；`DEDUP_DDL` 原样。
- **负例**：`grep -c "StdMutex<rusqlite::Connection>" dedup.rs` = 1（锁类型未变）；`AppState` 定义处 `grep "TokioMutex"` = 1。
- **回滚触发**：4 个 dedup 测试任一失败；锁类型变化（违反语义不变承诺，立即回滚）。

### S6 tls_reload.rs（~195 行迁出）

- **白名单**：`http_server.rs` + 新增 `tls_reload.rs`。
- **必要依赖**：→config、manifest（重发布）、pki_api（PkiError/证书重签）。
- **现有测试**：`test_rotate_ca_dual_root_window_handshake`、`test_tls_reload_hot_swap_new_conn_new_cert_inflight_unaffected`、`test_process_tls_reload_sentinel_manifest_and_fail_safe`、`test_tls_reload_watcher_processes_sentinel_and_stops`。
- **正例**：`HotTls` 的 `Arc<RwLock<Arc<ServerConfig>>>` 原样；三个 interval 常量（1s/6h/30s）数值不变。
- **负例**：`grep -c "TLS_RELOAD_SCAN_INTERVAL" tls_reload.rs` = 1 且值仍 `from_secs(1)`。
- **回滚触发**：4 个 TLS 测试任一失败（热切换/dual-root 语义敏感）。

### S7 auth.rs + accept.rs（~235 行迁出）

- **白名单**：`http_server.rs` + 新增 `auth.rs`、`accept.rs`。
- **必要依赖**：auth→respond/auth_principal/dispatch（PeerCredential）；accept→tls_reload（HotTls）、auth（TlsPeer）、auth_principal（MAX_CONNECTION_AGE）、router（Router 类型）。
- **现有测试**：`test_missing_client_cert_is_forbidden`、`test_enroll_issues_certificate_and_token_is_single_use`、`test_accept_loop_returns_after_stop_with_no_connections`、`test_accept_loop_drain_timeout_aborts_hanging_connection`、`test_rpc_daemon_shutdown_sets_flag`、`test_rpc_daemon_shutdown_rejected_when_allow_remote`。
- **正例**：`CLIENT_CERT_EXEMPT_PATHS` 仍为 `["/health", "/v1/enroll"]`；accept_loop 的 100ms tick、drain 超时 abort、每连接重建 acceptor 逻辑原样。
- **负例**：`grep -c "MAX_CONNECTION_AGE" accept.rs` = 1（连接寿命兜底未丢）；`grep -c "E_MTLS_CLIENT_CERT_MISSING" auth.rs` = 1。
- **回滚触发**：6 个 auth/accept 测试任一失败。

### S8 router.rs + handlers/（~1000 行迁出，最大切片）

- **白名单**：`http_server.rs` + 新增 `router.rs`、`handlers/`（建议 `mod.rs`+`rpc.rs`+`multipart.rs`+`jobs.rs`+`meta.rs`，实施卡可调）。
- **必要依赖**：handlers→state/respond/identity/capability_registry/strict_transport/dispatch/pki_handlers；router→handlers/auth/state。
- **现有测试**：`test_health_returns_200_with_security_profile`、`test_rpc_ping_works`、`test_malformed_json_returns_400`、`test_body_too_large_returns_413`、`test_non_json_content_type_returns_415`、`test_protocol_version_neq_1_returns_426`、`test_validate_rpc_envelope_ok`、`test_validate_rpc_envelope_missing_protocol_version`、`test_validate_rpc_envelope_bad_jsonrpc`、`test_validate_rpc_envelope_missing_id`、`test_rpc_multipart_ping_without_payload`、`test_rpc_multipart_missing_params_part`、`test_rpc_multipart_payload_conflict`、`test_rpc_multipart_malformed_params`、`test_rpc_multipart_duplicate_json_key`、`test_rpc_multipart_refresh_returns_202_async`、`test_rpc_multipart_refresh_sync_with_wait_header`、`test_rpc_multipart_refresh_poll_replays_final_result`。
- **正例**：`build_router` 的 10 条路由路径与顺序、2 层中间件顺序（body 上限在外、authorize 在内——以源码 layer 叠加语义为准）原样；`COMPAT_ROUTE_WHITELIST` 仍为 0 项（死分支语义不变）。
- **负例**：`grep -c ".route(" router.rs` = 10（路由数复算）；`E_DUPLICATE_JSON_KEY`/`E_CONTENT_TYPE_NOT_JSON`/`E_PARSE_ERROR` 字面量随迁不丢。
- **回滚触发**：18 个 router/handlers 测试任一失败；路由计数 ≠ 10。

### S9 bind.rs（~280 行迁出，编排层最后）

- **白名单**：`http_server.rs` + 新增 `bind.rs`。
- **必要依赖**：→config/dedup/state/tls_reload/manifest/router/accept/pki_api/auth_principal/server（无：bind 不依赖 server.rs，反向才对）。
- **现有测试**：`test_nonloopback_bind_rejected_no_manifest`、`test_prebind_publishes_manifest_and_accepts_connect`。
- **正例**：`serve_prebound` 内部步骤顺序不变（bind_scope→compat→manifest 回写→dedup→principal_registry→build_router→watcher→accept_loop）；`resolve_bind` 的 loopback/allow_remote fail-closed 语义不变。
- **负例**：`grep -c "fn serve_prebound" bind.rs` = 1 且根文件 = 0；`E_HTTP_BIND_REMOTE_NOT_ALLOWED` 字面量随迁。
- **回滚触发**：2 个 bind 测试失败；或 `server.rs`/`cw_daemon.rs` 编译失败（外部入口面破坏）。

### S10 tests/ 拆分（~1960 行迁出，测试文件同标准）

- **白名单**：`http_server.rs` + 新增 `http_server/tests/`（按 §1.3 七组归并 4-6 文件，如 `tests/manifest.rs`、`tests/dedup.rs`、`tests/rpc.rs`、`tests/multipart.rs`、`tests/tls_reload.rs`、`tests/accept_auth.rs`；夹具入 `tests/common.rs`）。
- **必要依赖**：`use super::*` 改为显式路径导入（编译期兜底）；夹具共享。
- **现有测试**：全部 51 个（迁移后计数必须仍为 51）。
- **正例**：`cargo test -p callwarden-core --lib http_server` 仍 51 过；夹具 `test_pki` 等仅定义一次（`grep -c "fn test_pki" http_server/tests/*.rs` 合计 = 1）。
- **负例**：测试名集合与基线 `test_names.txt` 逐一相等（`cargo test -- --list | sort` diff 为空）。
- **回滚触发**：测试计数/名称集合漂移；任一测试失败。

**收尾核验（随 S10 提交）**：根文件 ≤200 行（`wc -l`）；最大子文件 ≤1500（capability rows 已 S3b 处理）；`cargo check -p cw-daemon` 过；图谱重建后 `cw file rust_ext/src/daemon/http_server.rs` 根文件符号数与新文件符号分布复核（模块路径变化属预期，须在实施卡记录）。

---

## AC4 静态核验结果

### 4.1 引用完整性（逐项核对，全部命中）

- **文件路径**：`rust_ext/src/daemon/http_server.rs`、`pki_api.rs`、`pki_handlers.rs`、`auth_principal.rs`、`server.rs`、`bin/cw_daemon.rs`、`last_gasp.rs`、`single_instance.rs`、`config.rs`、`services/pki.rs`、`docs/agent-lessons.md`（规则 47）——均在基线 `git ls-tree` 存在。
- **符号**：`bind_http`、`accept_loop`、`run_http_transport`、`process_tls_reload`、`build_router`、`serve`、`serve_prebound`、`HttpServerError`、`HttpServerConfig`、`DedupStore`、`AppState`、`HotTls`、`TlsPeer`、`AuthPrincipal`、`build_router`、`build_capability_registry`、`validate_capability_rows`、`build_manifest`、`publish_manifest_atomic`、`publish_manifest_windows`、`refuse_if_manifest_owned_by_live_daemon`、`canonical_json`、`http_authority_id`、`http_manifest_dir`、`http_manifest_filename`、`current_git_commit`、`compute_binary_sha256`、`synthetic_local_owner_peer`、`json_rpc_error`、`build_rpc_response`、`validate_rpc_envelope`、`rpc_handler`、`rpc_multipart_handler`、`jobs_handler`、`authorize_principal`、`enforce_max_body_size`、`tls_peer_of`、`reload_tls_now`、`tls_reload_watcher`、`watcher_loop`、`http_drain_timeout`、`COMPAT_ROUTE_WHITELIST`、`CLIENT_CERT_EXEMPT_PATHS`、`DEDUP_DDL`、`MAX_CONNECTION_AGE`（auth_principal.rs）——均在源码或图谱 [B3] 命中，行号已核。
- **测试名**：§AC3 引用的 51 个测试名全部存在于 `test_names.txt`（52 名 = 51 测试 + 夹具 `test_pki`）。
- **数量可复算**：7964 行；95 图谱符号；51 测试（23+28）；52 test_* 名；69 tests-mod fn；3134 行（build_capability_registry 2790-5923）；1953 行（mod tests 6012-7964）；10 条路由（build_router 源码 `.route(` 计数）；重复/遗漏检查：报告引用符号集合与 B3/B5 集合差为空。

### 4.2 建议新增测试与当前缺口（明示）

| 建议新增测试 | 防护的回归 | 当前缺口 |
|---|---|---|
| 根文件再导出面编译守卫（`cargo check -p cw-daemon` 已覆盖编译，但无显式断言） | 拆分后 `crate::daemon::http_server::X` 路径漂移 | 现有 51 测试全在文件内部，无法发现对外路径破坏；bin 编译是目前唯一兜底 |
| 路由白名单快照测试（10 条 method+path 集合断言） | S8 路由迁移丢路由 | 现无路由集合断言（`test_health_returns_200_with_security_profile` 等仅逐点探活） |
| 锁类型静态断言（`AppState`/`HotTls`/`DedupStore` 字段类型编译期断言） | S5/S6 锁语义漂移 | 无 |
| capability 行表条目计数测试 | S3 行表漂移 | `test_capability_registry_valid_rows_pass` 只验结构不验条目数 |

上述为实施卡建议，本卡不落码。

### 4.3 可复跑检查清单（本报告自证）

```bash
cd /c/git_work/callwarden
git rev-parse HEAD                                   # = 7844b4a5…
wc -l rust_ext/src/daemon/http_server.rs             # = 7964
git show 7844b4a5:rust_ext/src/daemon/http_server.rs | sha256sum   # = a8700051…
cw file rust_ext/src/daemon/http_server.rs | head -1             # Symbols in … (95)
cw callers run_http_transport                        # Functions calling run_http_transport (0)
grep -oE '^    (async )?fn test_[a-z0-9_]+' rust_ext/src/daemon/http_server.rs | wc -l   # = 52
grep -c '#\[test\]' rust_ext/src/daemon/http_server.rs      # = 23
grep -c '#\[tokio::test\]' rust_ext/src/daemon/http_server.rs  # = 28
awk 'NR>=2790 && NR<=5923' rust_ext/src/daemon/http_server.rs | wc -l   # = 3134
awk 'NR>=6012' rust_ext/src/daemon/http_server.rs | wc -l               # = 1953
```

### 4.4 候选 diff 范围

本卡候选 diff **仅含新增 `docs/reports/REQ-15-http-server-decomposition.md` 一个文件**；`git diff --check` 干净；不改任何 Rust 实现、不搬文件、不部署（冻结说明红线）。拆分完成与否以未来实施卡的提交与测试回执为准，**本报告不构成拆分完成声明**。

---

## 附：本卡边界声明

- 本卡只验收方案：无运行时行为结论、无性能结论、无代码改动。
- 相邻发现（不在本卡修复）：`run_http_transport` 无调用方（死代码候选）；图谱 `mod tests` 未索引；图谱含历史实例与 evidence 副本污染（查询须按当前 file instance 过滤）。
- 实施须另行建卡，按 §AC3 切片顺序串行执行，每片按通用复验命令独立验收。
