# Call Warden「真远端 mTLS（ADR-002）」实施方案与分阶段任务卡

> 文档性质：**只读梳理 + 实施方案**。本文不修改任何仓库文件；所有断言均附 `文件:行号`，供 Review 逐条复核。
> 基线：`callwarden` 分支 `trae/agent-0e791ba81d806e20`，工作树 clean（`git status --porcelain` 空）。
> 前序设计：`docs/design/mtls-remote-plane.md`（ADR-002，S1–S4 已裁决并 closed）、`docs/design/daemon-deploy-runbook.md`（部署/轮换/吊销）。
> 本文定位：S1–S4 解决的是**单宿主（含 WSL↔Windows 同一物理机）**的 mTLS 控制面；
> 本文解决**跨机**（daemon 在 ECS，客户端是云端 Agent 沙箱）的发现、身份、workspace 收敛与图谱权威四条断链。
> 阶段编号用 **R1–R4**（Remote-Real），避免与前序 S1–S4 混淆。

---

## 0. 事实基线（逐条复核）

### 0.1 传输层

| 断言 | 证据 | 结论 |
| --- | --- | --- |
| 生产入口是 FastMCP 默认 stdio | `server/mcp_server.py:42`（`FastMCP("callwarden", ...)`）、`:399`（`server.run()` 无 transport 参数） | **事实**。MCP 宿主配置 `command/args` 形态（`cli/main.py:1707-1713`）只能拉起 stdio |
| `cw server --transport sse` 是死参数 | `cw.py:131`（帮助文本）、`server/__main__.py:8`（用法注释）、`cicd/systemd_unit.py:7` 与 `:73`（`ExecStart=... cw.py server --transport sse --port {port}`）、`docs/deployment.md:271` | **死参数 + 工具链漂移**：`cw.py:145-146` 只是把 argv 透传给 `server.mcp_server.main()`，该函数不解析 `--transport`，SSE 从未生效；systemd unit 生成器仍在产出不可用 unit |
| 已有 HTTP 网关实现 | `server/mcp_http_gateway.py:640-647`（`FastMCP(..., stateless_http=True, json_response=True)`）、`:670`（`mcp.streamable_http_app()`）、`:671`（`/health` 路由）、`:723-725`（`uvicorn.run`） | 实现存在且做过真实客户端端到端验证 |
| 网关只有 `python -m` 入口 | `pyproject.toml:54-58` 只声明 `cw` / `cw-client` / `cw-agent` / `cw-daemon`；`mcp_http_gateway.py:678-729` 的 `main()` 仅由 `__main__` 触发 | **无 CLI、无部署物** |
| `uvicorn` 未在 pyproject 声明 | `pyproject.toml:16-40`（`dependencies`）无 `uvicorn`；`server/web_gateway.py:14` 注释称「随 `mcp[rich]` 安装」 | **隐式传递依赖**：一旦 `mcp` 上游调整依赖组合，网关与 web_gateway 同时不可启 |

### 0.2 鉴权

| 断言 | 证据 | 结论 |
| --- | --- | --- |
| 网关 Bearer 能签能验 | `mcp_http_gateway.py:160-186`（`issue_token`）、`:189-223`（`verify_token`）、`:540-600`（`BearerAuthMiddleware`） | 机制完整（HMAC-SHA256 + exp + nonce） |
| `issue_token()` 无生产调用方 | 全仓仅 `tests/acceptance/mcp/mcp_http_gateway_evidence.py:167` 与 `tests/test_mtls_enrollment.py`（后者是 Rust 侧 enroll token，与此不同源） | **半成品**：生产链路没有任何签发入口 |
| claims 的 `role`/`project` 无消费者 | `mcp_http_gateway.py:586-591` 写入 `scope["state"]["mcp_identity"]`；全仓 `grep mcp_identity` 仅 1 处（写入点） | **悬空字段**：既不参与授权，也不进审计 |
| daemon 侧 mTLS 与 PKI 全生命周期 | `rust_ext/src/daemon/http_server.rs:1151`（`CLIENT_CERT_EXEMPT_PATHS = ["/health", "/v1/enroll"]`）、`:1213`（`/v1/enroll` 路由）；`rust_ext/src/daemon/auth_principal.rs:1-37`（principal 为唯一授权主语、grant 精确匹配、fail-closed） | **完整**：enroll / renew / revoke / rotate-server 均可用（`cli/main.py:16599` 委托 `cw-daemon pki`） |
| ADR-002 明确否决「HTTPS+Bearer（无客户端证书）」 | `docs/design/mtls-remote-plane.md:29-38`（否决表第 2 行）、`:16-27`（决策 7 条） | **不可回退**：R2 不能把 Bearer 升格为授权主语 |

### 0.3 跨机发现（核心断链 1）

| 断言 | 证据 | 结论 |
| --- | --- | --- |
| `authority_id` 取自本机用户 | `config.py:1764-1777`（Unix `uid-<uid>` / Windows SID） | 远端 daemon 的 authority 与客户端 authority 必然不同 → manifest 作用域校验（`server/daemon_autostart.py:1483-1488`）无法跨机成立 |
| manifest 只认本机路径 | `config.py:1785-1793`（`~/.callwarden/http-daemon.<authority>.manifest.json`） | 无「下发/下载」通道 |
| manifest 发现路径不接受非 loopback | `server/daemon_autostart.py:1655`（`ep = validate_http_endpoint_loopback(ep)`，**未传 `allow_remote`**）；对比 `:1638-1639`（显式 endpoint 分支才按本机 manifest 的 `bind_scope` 放行） | **断点**：即使拿到远端 manifest，只要走 manifest 发现分支就被 `E_HTTP_MVP_LOOPBACK_ONLY` 拒绝；而显式 `CW_DAEMON_HTTP_ENDPOINT` 的放行又依赖**本机**存在 `bind_scope=remote` 的 manifest |
| manifest 的 pid 必须本机存活 | `server/daemon_autostart.py:1517-1538`（`_pid_alive` + `_pid_executable` 与 `daemon_executable` 逐字比对） | **断点**：ECS daemon 的 pid 在沙箱命名空间不存在 → `E_HTTP_MANIFEST_STALE`，跨机永远失败 |
| 已有 `manifest_id` 交叉核对 | 写侧 `rust_ext/src/daemon/http_server.rs:2507-2510`（manifest `manifest_id`）；读侧 `server/daemon_client.py:1650-1657`（`/health.manifest_id` 与 manifest 比对） | **半成品**：`/health` 并不返回 `manifest_id`（见下行），故该分支实际永不生效 |
| `/health` 实际返回字段 | `rust_ext/src/daemon/http_server.rs:1244-1253`：`security_profile / endpoint / pid / git_commit / schema_version / worker_status / capability_registry_revision / cert_expires_in_days` | **无 `manifest_id`**；测试注释亦确认（`tests/test_http_daemon_integration.py:334`「真实 daemon /health 无 manifest_id，仅 PID/schema」）→ 交叉核对退化为 PID 比对，跨机不可用 |
| `tls.server_cert_sha256` 只写不验 | 写侧 `rust_ext/src/daemon/http_server.rs:2471`；Python 侧仅测试引用（`tests/test_http_manifest_discovery.py:57/169/196/212`） | **断点**：客户端 `_ssl_context`（`server/daemon_client.py:1785-1824`）只做 CA 链校验（`load_verify_locations`）+ `check_hostname`，未 pin 叶证书指纹 |
| 客户端会在本地拉起 daemon | `server/mcp_server.py:62-140`（`_start_daemon_for_mcp_startup` → `spawn_http_daemon`）、`server/daemon_autostart.py:1032`（`spawn_http_daemon`）；`:577` 注释「非 loopback（远端 authority）端点不得在本机误启 daemon」 | **风险**：沙箱内会尝试 spawn 一个本机 daemon（无 ECS 图谱），形成「静默降级到空库」 |

### 0.4 workspace 跨机收敛（核心断链 2）

| 断言 | 证据 | 结论 |
| --- | --- | --- |
| remote 注册固定 `client_view_root="."` | `server/daemon_client.py:1490-1498`（注释声称「daemon canonicalize 到其 cwd」） | **设计意图** |
| daemon 侧拒绝相对路径 | `rust_ext/src/daemon/workspace.rs:2396-2401`（`canonicalize_root(client_view_root)`）→ `rust_ext/src/daemon/identity/path_canon.rs:127-134`（非绝对路径 → `E_PATH_NOT_ABSOLUTE`）；单测断言 `rust_ext/src/daemon/workspace.rs:7039-7056`「相对路径必须拒绝，绝不用 daemon 自身 cwd 解析」 | **高置信断点**：`"."` 必然被拒，与 Python 侧注释互相矛盾。需在 R1 用真实 daemon 复现确认（复现命令见 §2.1 验收） |
| remote 还会带绝对 `git_main_root` | 客户端 `server/daemon_client.py:503-513`（`main_root` 恒为 `realpath(dirname(commondir))`，绝对路径）→ 随注册参数发送（`:1497-1498`）；daemon 侧远端路径扫描 `rust_ext/src/daemon/dispatch.rs:3723-3725` + `:3549-3596`（`git_main_root` **不在**豁免表 `:3550-3556`） | **第二处独立断点**：即便 `client_view_root` 被修好，remote 请求仍会因 `git_main_root` 绝对路径被 `E_REMOTE_PATH_FORBIDDEN` 拒绝 |
| 身份公式优先 git remote | `rust_ext/src/daemon/workspace.rs:230-245`：tier1 `sha256("{owner_uid}|remote:{normalize_remote_url}")`；tier2 主仓 root；tier3 自身路径 | **收敛能力已存在**：有 origin remote 时天然跨机一致 |
| 无 origin remote 时塌陷 | `rust_ext/src/daemon/workspace.rs:871-877`（`eprintln!` 仅 warn，fail-open 回落自身路径）；`:243-244`（tier3 用 `host_real_root`） | **串库根因**：remote 注册若把 `host_real_root` 收敛到 daemon cwd，则所有无 origin 仓库共享同一 `workspace_instance_id` |
| G1 解析键是「路径全等」 | `server/daemon_client.py:3688-3702`（`_norm_root(client_view_root|host_real_root) == _norm_root(本地项目根)`）；`server/tools/tools_task.py:45-66`（解析失败即 `E_WORKSPACE_ROOT_UNRESOLVED`，禁止回退默认项目） | **跨机必 matches=0**：沙箱 clone 路径 ≠ ECS 注册路径 |
| cw-alm G1 文本 | `cw-alm:kernel/cw-gates.md:14-26`（「项目目录须与已注册根**完全一致**（含盘符大小写）」） | 门禁与跨机形态直接冲突，必须同步改写 |

### 0.5 身份（核心断链 3）

| 断言 | 证据 | 结论 |
| --- | --- | --- |
| `agent.register` 是 daemon RPC，不是 MCP 工具 | `rust_ext/src/daemon/task_collab.rs:3112-3213`（handler，接受扁平字段或 `identity` 对象）；`rust_ext/src/daemon/dispatch.rs:2773`、`:3951`（路由注册）；MCP 工具分类 `server/tools/_categories.py:276-287` 的 identity 分类 7 个工具中**没有** `register_agent` | **断链**：纯 MCP 客户端无法注册身份 |
| `owner_key` 由连接身份决定 | `rust_ext/src/daemon/task_collab.rs:3179-3185`（`peer.owner_key()`，缺省 `agent-{owner_key}`） | 跨机时 owner_key 取决于 mTLS 的 principal 映射（`auth_principal.rs`），R2 必须显式定义 |
| cw-alm G2 要求本机 Python 路径 | `cw-alm:kernel/cw-gates.md:28-41`，特别是 `:36-37`：「须先经 daemon RPC `agent.register` 注册」+「`sys.path.insert(0, r"C:\git_work")` → `HttpDaemonRpcClient().call("agent.register", {...})`」 | **断链**：沙箱无 callwarden 源码、无 `cw` 包时 G2 物理上不可执行 → 后续治理写 `E_IDENTITY_REQUIRED` |
| `smoke.target` 只影响包结构自检 | `cw-alm:smoke.target` 内容 `../callwarden` | 与运行期无关，可保持；但邻仓缺失会 `SMOKE_TARGET_MISSING`（部署脚本需注意） |

### 0.6 文件面

| 断言 | 证据 | 结论 |
| --- | --- | --- |
| `file_read/file_grep/file_list` 在 remote 分支由客户端本机执行 | `server/tools/tools_workspace.py:558-582`、`:602-641`、`:656-`（均以 `_is_remote_profile()` 分支，返回 `exec_origin="client"`）；根基准 `:104-108`（`client._project_root or os.getcwd()`） | **符合设计**（ADR-002 §8.1）；但若 MCP 网关进程跑在 ECS，`_project_root` 落到 ECS cwd → 「读 ECS 磁盘」。R1 必须禁止「网关进程 + 客户端项目根」错配 |
| 治理写仍在客户端本机 | `server/daemon_client.py:4041-4071`（`governed_write_file`：grant → 本机原子写 → commit），`:4048-4052` 只允许 remote profile | 设计一致 |

---

## 1. 目标架构与信任边界

### 1.1 拓扑

```
                    ┌──────────────────────────── ECS（受控网络区）────────────────────────────┐
                    │  cw-daemon (Rust)                                                        │
                    │   ├─ HTTPS listener 0.0.0.0:7633（mTLS 强制，rustls）                    │
                    │   ├─ PKI: /srv/callwarden/pki/{ca,server,identities,bootstrap,revocations}│
                    │   ├─ 图谱/任务库/审计（SQLite，owner-only ACL）                           │
                    │   └─ checkout: /srv/repos/<repo>（图谱权威基线，见 D1）                    │
                    │  manifest 发布: /srv/callwarden/manifest/<authority>.json（R1 下发面）    │
                    └───────────────────────────────▲──────────────────────────────────────────┘
                                                    │  ① POST /v1/enroll（一次性 token，10min）
                                                    │  ② GET /health（服务端认证，无客户端证书）
                                                    │  ③ POST /v1/rpc（强制客户端证书）
         ┌──────────────────────────────────────────┴──────────────────────────────────────────┐
         │  云端 Agent 沙箱（短生命周期，不可信）                                                   │
         │  ├─ MCP 客户端（宿主）──stdio──> `cw gateway`（本地进程，或直连远端 URL，见 D4）          │
         │  ├─ 客户端证书：tmpfs（仅本次会话，TTL 12h，不落镜像/不落仓库）                            │
         │  ├─ clone: /work/<repo>（同一 git remote）                                              │
         │  └─ 工具面：file_* / build_* 本机执行；query/治理经 mTLS RPC                                │
         └─────────────────────────────────────────────────────────────────────────────────────┘
```

### 1.2 谁能连（principal 三类）

| principal 类型 | 来源 | 授权 | 说明 |
| --- | --- | --- | --- |
| `service`（daemon owner） | ECS 本机 `cw pki init` 生成的 owner 身份 | 全量 + `workspace.migrate` 等 owner 专属 | 用于 ECS 侧建图谱基线（D1=A）、轮换与运维 |
| `agent`（每沙箱一张） | `cw pki token issue --principal sandbox-<id>` → 沙箱 `cw pki enroll` | 仅 `workspace_principal_grants` 指定 workspace，`role=agent` | 一沙箱一 principal，便于吊销与审计（ADR §5.1「一个 agent 一张证书是推荐形态」） |
| `human`（运维） | 手工 enroll | 按 grant，建议 `readonly` | 排障用 |

- **谁能连** = 持有 `ca.crt` 签发且 serial 未吊销、EKU=`clientAuth`、SAN URI `spiffe://callwarden.local/principal/<id>` 的证书者。授权判定只读 `principal_id`（`auth_principal.rs:1-6`、ADR I3）。
- **明确不能防**（写入用户文档，不承诺）：ECS 主机被攻陷（可读 CA 私钥）、ECS 上 root、拒绝服务（ADR §3.2）。

### 1.3 证书放在哪

| 材料 | 位置 | 权限 | 生命周期 |
| --- | --- | --- | --- |
| CA 私钥 `ca.key` | 仅 ECS `/srv/callwarden/pki/ca/` | 0600，daemon owner | 10 年，轮换走 `cw pki rotate-server`（外部 CA 模式见 ADR §9.36） |
| 服务端证书 `server.crt/key` | ECS `pki/server/` | 0600 | 1 年，`SERVER_CERT_RENEW_THRESHOLD_DAYS=30` 自动重签 + 热加载哨兵（ADR §7「证书自动续期」） |
| CA 证书 `ca.crt` | ECS `pki/ca/` + **manifest 的 `tls.ca_cert_pem`** + 沙箱 tmpfs | 公开 | 随 manifest 下发 |
| 客户端证书/私钥 | **仅沙箱 tmpfs**（`/run/cw-pki/<principal>/`），由 `cw pki enroll --cert-dir` 写入 | 0700 目录 / 0600 文件 | 12h（≤ 单次会话上限），**不续期**，过期即重新 enroll |
| bootstrap token | 平台 secret 一次性注入（env），消费即废 | — | ≤600s，单次 |

**红线**：客户端私钥不得进入镜像、仓库、日志、证据文件、对话上下文；`~/.callwarden/pki/identities/*` 只允许出现在 ECS 与运维机。

### 1.4 轮换与吊销

| 动作 | 路径 | 生效时延 | 证据 |
| --- | --- | --- | --- |
| 服务端证书轮换 | `cw pki rotate-server` → 写 `pki/tls_reload.request` 哨兵 → daemon watcher 1s 扫描 + 6h 周期 reload（`HotTls` 原子换入） | 新连接立即；在途连接不受影响 | ADR §7 / §14-3 |
| CA 轮换 | 双 CA 窗口期：manifest `tls.ca_cert_pem` 为「新+旧」bundle，`ca_fingerprint_sha256` 取首张 | 客户端按首张 pin | ADR §15.4、`daemon_autostart.py:1543-1560`（`_pem_sha256` 取首块） |
| 单张客户端证书吊销 | `cw pki revoke --serial <SERIAL> --reason key_compromise` → `pki_revocations` | 新连接立即；旧连接 ≤ `MAX_CONNECTION_AGE=300s` 强制断开 | `auth_principal.rs:49-55` |
| 整沙箱下线 | 不吊销证书，直接让 TTL 到期（12h） | ≤12h | 本方案新增约束 |
| 密钥泄漏应急 | 吊销 serial + 收紧 `workspace_principal_grants` + 审计事件回溯（`write_audit_events` / `pki_issuance`） | 立即 | ADR I6 |

### 1.5 不变量（机械保持，Review 逐条核对）

沿用 ADR I1–I7，并为本路线补 4 条：

- **X1 远端请求零本机路径**：remote profile 下任何 RPC 参数不得携带绝对路径（`dispatch.rs:3549-3596` 已实现，R3 需把 `git_main_root` 纳入）。
- **X2 沙箱不 spawn daemon**：客户端进程在 `bind_scope=remote` 时禁止 `spawn_http_daemon`（R1 落地）。
- **X3 私钥不落持久盘**：沙箱私钥只允许 tmpfs；证据与日志只允许出现 serial / fingerprint。
- **X4 授权主语唯一**：Bearer claims、`agent_instance_id`、`peer_uid` 均不得参与授权（延续 I3，R2 不得放开）。

---

## 2. 分阶段实施（按影响半径递增）

> 排期原则：R1 只动客户端发现 + `/health` 只增字段（最小半径）；R2 动网关与 CLI 暴露面；R3 动 daemon workspace 身份语义（最大半径，且牵动任务绑定）；R4 动图谱权威与部署物。
> 每阶段独立一卡，**严格串行**（沿用 ADR §10 的串行纪律）：共享文件 `server/daemon_client.py`、`server/daemon_autostart.py`、`rust_ext/src/daemon/workspace.rs` 由当期独占，前卡 adjudicate 闭环后才派发下一张。

### R1 · 跨机 manifest 下发与发现（影响半径：客户端发现层）

**目标**：让「无本机 daemon、无本机 manifest」的沙箱只凭一份下发的 manifest + 自己的证书，就能完成发现、握手、`/health` 交叉核对。

**函数级改动点**

| # | 文件:行 | 函数 | 改动 |
| --- | --- | --- | --- |
| 1.1 | `rust_ext/src/daemon/http_server.rs:1240-1254` | `health_handler` | 响应体新增 `manifest_id`、`bind_scope`、`authority_id`、`tls.server_cert_sha256`（只增不删；旧客户端忽略未知字段） |
| 1.2 | `server/daemon_autostart.py:1430-1540` | `validate_http_manifest` | 把 `:1517-1538` 的「pid 存活 + executable 比对」拆为两档：`local_manifest`（`manifest.authority_id == 本机 authority`）→ 保留原校验；`remote_manifest`（`bind_scope=="remote"` 且 authority 不同）→ **跳过 pid/exe**，新增 `validate_manifest_remote_identity()`：校验 `schema/manifest_hash/security_profile/authority_id/tls.ca_fingerprint_sha256/tls.server_cert_sha256` 完整且自洽，存活判定完全交给 1.5 |
| 1.3 | `server/daemon_autostart.py:1604-1656` | `resolve_http_endpoint_and_manifest` | (a) `:1655` 改为 `validate_http_endpoint_loopback(ep, allow_remote=(manifest.get("bind_scope")=="remote"))`；(b) 候选来源前插 `CW_DAEMON_MANIFEST_PATH` / `CW_DAEMON_MANIFEST_URL`（下发面），读取后强制 `manifest_hash` 校验 |
| 1.4 | `config.py:1764-1793` | `get_http_authority_id` / `get_http_manifest_path` | 新增显式覆盖 `CW_DAEMON_AUTHORITY_ID`（优先于本机 uid/SID 推导）、`CW_DAEMON_MANIFEST_PATH`；未显式给出时行为不变 |
| 1.5 | `server/daemon_client.py:1640-1666` | `_verify_health_once` | remote 模式下 `manifest_id` 缺失 → fail-closed（`E_HTTP_MANIFEST_STALE`）；新增 `/health.tls.server_cert_sha256` 与 manifest 比对 |
| 1.6 | `server/daemon_client.py:1785-1824` | `_ssl_context` | 新增叶证书指纹 pin（握手后 `getpeercert(binary_form=True)` sha256 比对 manifest `tls.server_cert_sha256`），**仅 remote 模式启用**（loopback 轮换期不误伤） |
| 1.7 | `server/daemon_autostart.py:1032-` / `server/mcp_server.py:62-140` | `spawn_http_daemon` / `_start_daemon_for_mcp_startup` | remote profile 下直接返回 None/跳过，并在 stderr 说明「远端权威不本机自愈」（X2） |

**验收标准（可执行）**

1. 干净容器（无 daemon、无 `~/.callwarden/pki`）：`CW_DAEMON_MANIFEST_PATH=<下发件> CW_CLIENT_CERT=... python cw.py daemon health` 返回 `ok`。
2. 篡改下发件里的 `endpoint` → `E_HTTP_MANIFEST_HASH_MISMATCH`；替换服务端证书 → pin 失败（`E_TLS_SAN_MISMATCH` 或新错误码 `E_TLS_SERVER_CERT_PIN_MISMATCH`）。
3. 远端 manifest + 非 loopback endpoint → **放行**；`bind_scope=loopback` + 非 loopback endpoint → `E_HTTP_MVP_LOOPBACK_ONLY`。
4. 回归：loopback 场景仍保留 stale-PID 保护（`tests/test_http_manifest_discovery.py` 全绿；`tests/test_cli_daemon_stop.py:317-321` 的 manifest_id 拒止语义不变）。
5. 复现确认 0.4 的断点并在本卡记录：`workspace.register {client_view_root:"."}` 对 `bind_scope=remote` daemon 的返回码（预期 `E_PATH_NOT_ABSOLUTE`，作为 R3 的输入证据）。

**不变量**：I1（无明文面）、I2（缺证书 fail-closed）、`E_HTTP_MANIFEST_STALE` 错误码语义不变、loopback stale 保护不退化。

**回滚**：改动集中在 4 个文件、6 个函数；`CW_DAEMON_REMOTE_DISCOVERY=off` 恢复「仅本机 manifest」旧行为（该开关在 R4 删除）；或整卡 revert（无 schema 变更、无数据迁移）。

---

### R2 · 身份：enroll 自动化 + 网关 CLI + agent.register MCP 化（半径：暴露面）

**目标**：纯 MCP 客户端（只有 URL/证书/一次性 token，没有 callwarden 源码）能完成 enroll → 注册身份 → 后续治理写不再 `E_IDENTITY_REQUIRED`。

**函数级改动点**

| # | 文件:行 | 函数 | 改动 |
| --- | --- | --- | --- |
| 2.1 | `pyproject.toml:54-58` | `[project.scripts]` | 新增 `cw-gateway = "callwarden.server.mcp_http_gateway:main"`；`dependencies` 显式声明 `uvicorn`（消除 0.1 的隐式依赖） |
| 2.2 | `server/mcp_http_gateway.py:678-729` | `main` | 增加 `--cert/--key/--ca`（网关→daemon 的上游 mTLS 材料），与 `CALLWARDEN_MCP_GATEWAY_SECRET` 解耦 |
| 2.3 | `server/mcp_http_gateway.py:160-186` | `issue_token` | 补生产调用方：`cw-gateway token issue --role --project --ttl`（否则 `:586-591` 的 claims 永远是死数据） |
| 2.4 | `server/mcp_http_gateway.py:586-591` | `BearerAuthMiddleware` | 把 `mcp_identity` 落到请求级 contextvar，供 `SessionBudgetTracker` 与审计使用；新增 `get_request_identity()`；**不得**用于授权（X4） |
| 2.5 | `server/tools/tools_identity.py`（新增）/ `server/tools/_categories.py:276-287` | 新工具 `register_agent` | 薄封装 `route_rpc("agent.register", ...)`，参数与 `rust_ext/src/daemon/task_collab.rs:3117-3177` 的扁平字段契约一致；登记进 identity 分类（分类总数校验 `tests/test_category_source.py` 需同步） |
| 2.6 | `cw-alm:kernel/cw-gates.md:36-37` | G2 文本 | 改为「优先 MCP 工具 `register_agent`；无 MCP 时回退 `sys.path + HttpDaemonRpcClient().call("agent.register")`」，并补一条「沙箱无源码」的通过路径 |
| 2.7 | `server/daemon_client.py:4136-` | `route_rpc` | remote 模式下把 bearer claims 的 `role/project` 作为**审计标签**随信封透传（只写审计，不参与 grant 判定） |

**验收标准**

1. 沙箱内无 callwarden 源码：`register_agent` → `task_next_step` 不再报 `E_IDENTITY_REQUIRED` / `E_IDENTITY_UNREGISTERED`。
2. 会话对齐：`agent_session_id` 与 `identity.session_id` 一致时通过；不一致 → `E_IDENTITY_SESSION_MISMATCH`（回归 `cw-gates.md:38`）。
3. `cw-gateway token issue` 生成的 token 能过 `verify_token`；过期/重放/改 role → 401 且 reason 可审计。
4. enroll 负例：token 二次使用 → `E_ENROLL_TOKEN_USED`；超 TTL → `E_ENROLL_TOKEN_EXPIRED`；CSR 非法 → `E_ENROLL_CSR_INVALID`。
5. 授权回归：伪造 bearer claims 无法扩大 workspace 范围（`E_PRINCIPAL_WORKSPACE_FORBIDDEN`）。
6. `cw-gateway --help` 可用；`pip install -e .` 后 `uvicorn` 为显式依赖（`pip show` 可见）。

**不变量**：I3 + X4（claims 不参与授权）、I6（签发/吊销/授权变更留审计）、网关不落私钥明文日志。

**回滚**：`cw-gateway` 入口与 `register_agent` 工具均可独立 revert（不影响既有 stdio 路径）；网关整体停用即回到「沙箱不可用」的现状，不产生数据迁移。

---

### R3 · workspace 跨机收敛（半径：daemon 身份语义 + 任务绑定）

**目标**：同一 git remote 的仓库，在 ECS 的 checkout 与沙箱的 clone 注册成**同一个** `workspace_instance_id`；无 origin remote 直接 fail-closed，不再串库。

**函数级改动点**

| # | 文件:行 | 函数 | 改动 |
| --- | --- | --- | --- |
| 3.1 | `rust_ext/src/daemon/workspace.rs:2390-2450` | `handle_workspace_register_preferred` | `client_view_root == "."` 且 `bind_scope()=="remote"` 时走新分支：不调用 `canonicalize_root`，改由 `normalize_remote_url(git_remote_url)`（`:476-510`）派生仓库身份锚；`host_real_root` 写空串（远端无本机路径），`client_view_root` 保留 `"."` 仅作展示 |
| 3.2 | 同上 | 新增 `identity_root_for_remote(remote_url)` | 返回 `remote:{normalized}` 形式的锚，供 `compute_workspace_instance_id`（`:230-245`）tier1 直接命中 |
| 3.3 | 同上 | 新增 fail-closed | remote 且 `normalize_remote_url(...)` 为 `None` → `E_REMOTE_WORKSPACE_IDENTITY_REQUIRED`（替换 `:871-877` 的 warn+fail-open） |
| 3.4 | `server/daemon_client.py:398-513` / `:1475-1525` | `_workspace_snapshot_metadata` / `_ensure_remote_snapshot` | remote 模式**不发送** `git_main_root`（新增 `remote=True` 裁剪），消除 0.4 第二处断点；daemon 侧豁免表（`dispatch.rs:3550-3556`）**不扩大** |
| 3.5 | `server/daemon_client.py:3663-3702` | `resolve_workspace_pair_from_daemon` | 匹配键改为「本地 `normalize_remote_url` → `workspace.list` 中同键 active 行 → instance id」；路径全等降级为「同机 quick path」；`matches != 1` 继续 fail-closed（`:3708-` 已有） |
| 3.6 | `cw-alm:kernel/cw-gates.md:25` | G1 文本 | 增补「跨机客户端按 git remote 收敛，不要求本地路径与已注册根一致；同机仍要求路径全等（含盘符大小写）」，并补一条「不同 remote 不得复用同一 instance」负例 |

**验收标准**

1. ECS 侧 `service` principal 注册 `/srv/repos/x`（remote=`git@host:x.git`）与沙箱注册 `/work/x`（同 remote）→ 两者 `workspace_instance_id` 相同、`snapshot_id` 收敛。
2. 无 origin remote 的仓库：返回 `E_REMOTE_WORKSPACE_IDENTITY_REQUIRED`，**且**不产生新 registry 行（`count_workspaces()` 不变，沿用 `workspace.rs:7051-7055` 的「拒绝登记不得改变任何表」口径）。
3. 两个不同 remote（如 `a/x` 与 `b/x`）→ instance id 不同；`task_workspace_bindings` 不跨 remote 复用。
4. 写法归一：`git@host:x.git` / `ssh://host/x` / `https://host/x` → 同 id（沿用 `:476-510`）；大小写与 `.git` 后缀差异同 id。
5. G1 端到端：沙箱 `cw task create` 成功且 `matches=1`；`E_WORKSPACE_PROJECT_MISMATCH` 不再出现。
6. 回归：loopback 注册路径、worktree 场景（`git_main_root`）行为不变（现有 `workspace.rs` 单测全绿）。

**不变量**：I4（daemon 不打开远端路径）、registry 单 active 不变式、`host_real_root` 为空时 `fs_handlers` 必须拒绝（新增断言）、历史 legacy 行仍可被 tier3 匹配（不迁移、不删行）。

**回滚**：改动集中在 1 个 Rust 函数 + 1 个 Python 解析函数 + 2 处参数裁剪 + 1 份文档；revert 后旧路径匹配仍可用（保留 tier3 分支），无需数据迁移。Rust 侧新增错误码需在 `docs/design/mtls-remote-plane.md §15.3` 追加（只追加）。

---

### R4 · 图谱权威、部署物与矩阵收口（半径：部署与运维）

**目标**：消除「图谱写在哪」的歧义，收敛双连接器，补齐部署物与文档，把「ECS daemon × 沙箱客户端」纳入矩阵门禁。

**函数级改动点**

| # | 文件:行 | 函数 | 改动 |
| --- | --- | --- | --- |
| 4.1 | `rust_ext/src/daemon/snapshot_state.rs`（`ingest_uploaded_snapshot`） | 新增 `mode=baseline|overlay` | `baseline`（ECS 自建）与 `overlay`（沙箱增量）分表/分键；`baseline` 不与 `overlay` 相互覆盖（X4 单一权威） |
| 4.2 | `server/daemon_client.py:2427-2455` | `upload_snapshot` | remote 默认不上传（D1=A）；仅当 `CW_REMOTE_OVERLAY=1` 时上传增量 |
| 4.3 | `cli/main.py:1697-1713` | `_mcp_callwarden_entry` | 增加 remote 形态（`url` + `headers`），`cw install-agent --remote <endpoint>` 写 gateway 条目；同一宿主**禁止**同时存在 stdio 与 http 两个 callwarden 条目（install 期互斥） |
| 4.4 | `cw.py:131` / `server/__main__.py:8` / `cicd/systemd_unit.py:7,73` / `docs/deployment.md:271` | — | 删除 `--transport sse` 全部表述；`cw server --transport sse` 改为显式失败 `E_TRANSPORT_REMOVED`（并给出 https/mtls 或 gateway 的正确指引） |
| 4.5 | 新增 `deploy/ecs/`（systemd unit + manifest 下发脚本 + 轮换 cron） | — | unit = `cw-daemon serve --bind 0.0.0.0:7633` + `CW_DAEMON_HTTP_ALLOW_REMOTE=1`；manifest 下发到 `/srv/callwarden/manifest/`；轮换走哨兵 |
| 4.6 | `scripts/check_e2e_matrix_closure.py` | — | 新增「ECS daemon × 沙箱客户端」矩阵行 + 证据路径（见风险 R4） |

**验收标准**

1. 单脚本端到端：enroll → register_agent → workspace 收敛 → `query/callers` → 治理写（`write.grant`/`write.commit`）全绿，且 daemon 侧审计链可回放。
2. ECS 断连：客户端 fail-closed，错误码稳定（`E_HTTP_DAEMON_UNAVAILABLE` / `E_TLS_HANDSHAKE_FAILED`），**不**回落本机 daemon、不回落 SQLite。
3. `grep -rn "--transport sse" docs/ cli/ cicd/` 无生产表述；`cw server --transport sse` 返回 `E_TRANSPORT_REMOVED`。
4. 双连接器检测：人为在宿主配置里同时写 stdio 与 http 两个 callwarden 条目 → install 阶段报错；运行期启动检测告警。
5. 矩阵脚本退出码 0；跨 OS 行（Windows 沙箱 / Linux 沙箱）各至少一条。

**不变量**：I1–I7 + X1–X4；图谱权威单一；不得引入新的明文面或第二传输。

**回滚**：4.1/4.2 保留 `snapshot.upload` 原路径（开关回退到「客户端上传为准」= 当前行为）；4.3/4.5 为新增文件，删除即回滚；4.4 属文档与死参数清理，revert 单文件即可。

---

## 3. 待决点与推荐

### D1 图谱以 ECS 的 checkout 为准，还是客户端 `snapshot.upload` 回传？

**推荐：A = ECS checkout 为权威基线，客户端只上传可选 overlay。**

| 维度 | A（ECS 基线，推荐） | B（客户端 upload 为准） |
| --- | --- | --- |
| 沙箱成本 | 低（不解析、不传库） | 每次沙箱构建 + 上传（内联 ≤32MiB / 分块 16MiB，硬上限 64MiB，`daemon_client.py:2427-2455`） |
| 写治理基线 | 与服务端同源（S4-06 D4 的根因正是两份基线不同源，见 ADR §17.7） | 需每次 upload 才能激活写治理 |
| 一致性 | 取决于 ECS checkout 是否与任务 commit 对齐（需在 R4 加 `git rev-parse HEAD` 校验与告警） | 客户端所见即索引，但不同沙箱可能索引不同 commit |
| 沙箱未提交改动 | 不可见（除非 overlay） | 可见 |
| 故障面 | ECS checkout 成为单点（需常驻 + 定期 `git fetch`） | 依赖客户端树构建能力（沙箱需 tree-sitter/`callwarden_core`，跨 OS 环境矩阵成本高） |

落地要点：`workspace` 身份仍由 git remote 决定（R3），snapshot 由 `remote + head + toolchain` 派生（`workspace.rs:265-285`），因此 **ECS checkout 切 commit 即换 snapshot**，天然与任务 commit 对齐；overlay 键 = `remote + commit + patch_sha256`，仅在 `CW_REMOTE_OVERLAY=1` 时启用。

### D2 客户端每次新建沙箱如何 enroll（引导凭据怎么下发、有效期多长）？

**推荐：控制面签发一次性 bootstrap token，经平台 secret 注入；沙箱内 enroll 到 tmpfs；证书 12h 不续期。**

```
控制面：cw pki token issue --principal sandbox-<run_id> --workspace <ws_id> --ttl 600
        → 平台把 token 作为一次性 secret 注入沙箱 env（CW_ENROLL_TOKEN）
沙箱：  cw pki enroll --token $CW_ENROLL_TOKEN --endpoint https://<ecs>:7633 \
            --cert-dir /run/cw-pki/<principal>
        → 私钥仅 tmpfs；导出 CW_CLIENT_CERT/CW_CLIENT_KEY/CW_CA_CERT
        → 立刻 unset CW_ENROLL_TOKEN
```

- token：单次、原子消费、TTL ≤600s、绑定 principal + workspace（ADR §3.1 已要求）。
- 证书：TTL 12h（覆盖单次任务上限），**不启用**自动续期（`daemon_client.py` 的 `_maybe_auto_renew` 在 remote 模式关闭），过期即重新 enroll → 吊销粒度天然是「沙箱级」。
- principal 命名：`sandbox-<run_id>`，与沙箱 id 一一对应，便于审计与批量吊销。
- 备选（R4 之后）：平台支持 OIDC/workload identity 时，`/v1/enroll` 增加断言分支，彻底免 token；不建议把长期证书打进镜像。

### D3 `agent.register` MCP 化，还是 token→principal 映射？

**推荐：MCP 化（保留原生 RPC）+ Bearer 仅作审计，不做授权映射。**

- Rust handler 已接受扁平字段（`task_collab.rs:3117-3177`），MCP 化只是暴露面，零 daemon 改造风险。
- token→principal 授权映射与 ADR §1 否决项冲突（Bearer 可被同机进程复制，`docs/design/mtls-remote-plane.md:34`），会破坏 I3。
- 因此：`register_agent` 走 MCP 工具；bearer `role/project` 只进审计与响应预算键（`SessionBudgetTracker`）。

### D4 网关的 Bearer 层保留还是删除？

**推荐：降格为兼容开关，默认关闭；生产形态 = MCP over mTLS（或 loopback 直连）。**

现状是「能验但无人签发、claims 无人消费」（0.2）。两种收口方式：
1. 补生产调用方（2.3）并保留——适合网关仍需对 loopback/受控网段开放 Bearer 的场景；
2. 直接删除 Bearer 中间件，网关只接受本机 loopback 或 mTLS 反代——更干净，但会删掉既有测试面（`tests/test_mcp_http_gateway.py`）。
**取 1 作为 R2 默认（低风险），把 2 作为 R4 的可选清理项并单独成卡**，避免一次卡内同时改暴露面与测试面。

---

## 4. 风险清单

| # | 风险 | 触发条件 | 影响 | 缓解 | 检测手段 |
| --- | --- | --- | --- | --- | --- |
| R1 | **双连接器歧义** | 宿主同时配置 stdio（`python cw.py server`，`cli/main.py:1707-1713`）与 http 网关条目 | 两套 workspace 绑定 / 身份 / 预算；工具面看似可用但写到不同 workspace | `cw install-agent --remote` 互斥写入；运行期检测同一 daemon 上同 principal 的双连接 | install 阶段唯一性断言；启动期打印实际 connector 形态；`/health` 里带 `connector_kind` |
| R2 | **跨项目串库** | 无 origin remote 的仓库 + remote 注册（`workspace.rs:871-877` 目前仅 warn） | 不同项目共享 `workspace_instance_id` → 图谱/任务/证据互相污染 | R3 改 fail-closed（`E_REMOTE_WORKSPACE_IDENTITY_REQUIRED`） | registry 巡检：同一 instance 对应多个 remote/路径即告警；`workspace.list` 审计 |
| R3 | **证书泄漏** | 私钥被写进镜像层、仓库、日志、`evidence/`、对话上下文 | 任何拿到 key 的进程可冒用 principal（ADR 明确不能防本机旁路，但跨机泄漏面应归零） | 私钥只写 tmpfs 0600；enroll 后立即 unset token；日志脱敏（只留 serial/fingerprint）；`.gitignore` + pre-commit 扫描 `BEGIN PRIVATE KEY` | 证据目录扫描脚本；CI 关键字门禁 |
| R4 | **证据目录污染** | 远端矩阵产物写进 tracked 目录（仓库现有 `evidence/`、`deliverables/`、`.trae-cn/evidence/` 三处并存） | `git status` 变脏 → 6 并发门禁与 close 卡证据哈希漂移 | 规定远端矩阵证据统一落 `.trae-cn/evidence/<task_id>/`（沿用 ADR §17.6 先例）；大文件（manifest/日志）走 shared disk 不落仓库 | `git status --porcelain` 为空作为关单前置；evidence 目录加 `.gitignore` 白名单校验 |
| R5 | ECS checkout 与任务 commit 漂移 | D1=A 下 ECS 不 `git fetch` / 任务跑在另一个 commit | 图谱与代码不一致，影响分析结论 | R4 注册/查询时比对 `git_head_commit_sha`，不一致返回结构化告警字段 | snapshot provenance 与任务 commit 对账；矩阵断言 |
| R6 | 兼容窗口内 `/health` 字段缺失 | 旧 daemon（无 `manifest_id`）遇到新客户端 | 若按 1.5 强制 fail-closed，会误伤旧 daemon | 仅在 `bind_scope=="remote"` 才强制；loopback 保持宽松；升级窗口期灰度 | 启动期版本/能力探测（`capability_registry_revision`） |
| R7 | 死参数误导运维 | `cicd/systemd_unit.py:73` 继续生成 `--transport sse` unit | 运维按文档启动得到假 MCP（stdio 挂起/无监听） | R4 清除并改显式报错 | `grep` 门禁 + unit 生成器单测 |

---

## 5. 交付物与建单建议

| 卡 | 建议任务卡标题 | allowed paths（白名单上限） | excluded |
| --- | --- | --- | --- |
| R1 | `[REMOTE-R1] 跨机 manifest 下发与发现（非 loopback manifest + manifest_id/server_cert_sha256 交叉核对）` | `server/daemon_autostart.py`、`server/daemon_client.py`、`config.py`、`rust_ext/src/daemon/http_server.rs`（仅 `/health` 响应体）、`tests/test_http_manifest_discovery.py`、`tests/test_http_daemon_client.py` | 明文面、任何降级开关默认开启、`workspace` 身份语义 |
| R2 | `[REMOTE-R2] 引导与身份：cw-gateway CLI + 一次性 token enroll + register_agent MCP 化` | `server/mcp_http_gateway.py`、`server/tools/tools_identity.py`、`server/tools/_categories.py`、`pyproject.toml`、`cw-alm:kernel/cw-gates.md`（G2 段） | Bearer 升格为授权主语、daemon `agent.register` handler 语义 |
| R3 | `[REMOTE-R3] workspace 跨机收敛（remote 注册锚 + 无 origin fail-closed + G1 解析改键）` | `rust_ext/src/daemon/workspace.rs`、`server/daemon_client.py`、`cw-alm:kernel/cw-gates.md`（G1 段）、`docs/design/mtls-remote-plane.md`（仅追加错误码） | 本地 SQLite 直写、`task_workspace_bindings` 迁移、路径豁免表扩大 |
| R4 | `[REMOTE-R4] 图谱权威与部署收口（ECS 基线 + overlay + 双连接器互斥 + 部署物/矩阵）` | `rust_ext/src/daemon/snapshot_state.rs`、`server/daemon_client.py`、`cli/main.py`、`cw.py`、`server/__main__.py`、`cicd/systemd_unit.py`、`docs/deployment.md`、`deploy/ecs/`、`scripts/check_e2e_matrix_closure.py` | 新明文面、第二传输、删除既有测试面（Bearer 清理另开卡，见 D4） |

治理纪律（沿用 AGENTS.md）：
- 每卡先 `cw task split/create` 建单并回读 binding，再动手；`3 个以上文件或 5 个以上步骤`必须先在卡内拆步骤并逐条核白名单。
- Review 以固定提交 + 证据哈希验收；关单前 `pending/blocked` 必须清零，失败步骤需有效 `step_resolved`。
- 跨仓改动（`cw-alm:kernel/cw-gates.md`）必须在 callwarden 卡内留证，并同步核 `role-protocol.md` 的转述（团队规则：G1–G6 唯一事实源在 cw-alm）。

---

## 6. 附录：复核命令

```bash
# 0.1 传输
rg -n "transport sse|--transport" cw.py server/__main__.py cicd/systemd_unit.py docs/deployment.md
rg -n "stateless_http|streamable_http_app|uvicorn.run" server/mcp_http_gateway.py
rg -n "uvicorn" pyproject.toml            # 期望：无输出

# 0.2 鉴权
rg -n "issue_token|verify_token|mcp_identity" --glob '!docs/**'
rg -n "HTTPS \+ Bearer" docs/design/mtls-remote-plane.md

# 0.3 发现
rg -n "_pid_alive|_pid_executable|validate_http_endpoint_loopback" server/daemon_autostart.py
rg -n "manifest_id" rust_ext/src/daemon/http_server.rs server/daemon_client.py

# 0.4 workspace
rg -n "client_view_root" server/daemon_client.py rust_ext/src/daemon/workspace.rs
rg -n "E_PATH_NOT_ABSOLUTE" rust_ext/src/daemon/identity/path_canon.rs rust_ext/src/daemon/workspace.rs

# 0.5 身份
rg -n "agent.register" rust_ext/src/daemon/{dispatch,task_collab}.rs
rg -n "identity" server/tools/_categories.py

# 0.6 文件面
rg -n "_is_remote_profile|exec_origin" server/tools/tools_workspace.py

# 跨仓 G1/G2
rg -n "resolve_workspace_pair|agent.register|sys.path" <cw-alm>/kernel/cw-gates.md
```

---

## 7. 一页结论

1. **ADR-002 的控制面已经存在且可用**（mTLS、PKI 全生命周期、principal grant、snapshot.upload、客户端本机文件面），缺的不是协议，而是**跨机三段胶水**：发现、身份、workspace 收敛。
2. **发现层的两处硬阻断**是 `server/daemon_autostart.py:1655`（manifest 分支强制 loopback）与 `:1517-1538`（pid/executable 本机校验）；`/health` 不返回 `manifest_id` 使既有交叉核对形同虚设（`http_server.rs:1244-1253`）。→ R1。
3. **workspace 跨机注册在 daemon 侧必然 fail-closed**：`client_view_root="."` 撞 `canonicalize_root` 的 R1 规则（`path_canon.rs:127-134`，单测 `workspace.rs:7039-7056`），`git_main_root` 绝对路径撞远端路径扫描（`dispatch.rs:3549-3596`）。→ R3，且必须先复现取证据再改。
4. **G1 的解析键是路径全等**（`server/daemon_client.py:3688-3702`），跨机必 `matches=0`；收敛必须改到 git remote 键，并与 cw-alm 门禁文本同步。
5. **G2 的 `sys.path` 路线在沙箱不可执行**（`cw-gates.md:36-37`），`agent.register` 未在 MCP 工具面（`_categories.py:276-287`）。→ R2。
6. **图谱权威建议放 ECS**（D1=A），沙箱只做文件面与可选 overlay：避免每沙箱重建+64MiB 上传，且让写治理基线与服务端同源（这正是 S4-06 D4 的教训，ADR §17.7）。
