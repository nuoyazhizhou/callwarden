# 部署指南

本文档介绍 Call Warden 的本地部署、Docker 部署、MCP Server 配置、环境变量、数据库备份恢复和升级流程。

## 本地部署（开发环境）

### 1. 一键安装依赖（推荐）

Call Warden 提供级联安装脚本，自动安装核心依赖 + 全部已支持语言 grammar + 可选依赖：

```bash
cd /path/to/callwarden

# 默认安装：核心依赖 + 9 种已支持语言 + C# / Ruby 扩展语言
cw install

# 包含可选依赖（semgrep / 向量搜索等）
cw install --all

# 仅检查依赖状态
cw install --check

# 仅安装指定语言的 grammar
cw install --lang csharp ruby
```

详见 [快速开始 - 安装](quickstart.md#1-安装)。

#### 手动安装（不使用一键脚本）

如需手动安装，最小依赖为：

```bash
pip install tree-sitter tree-sitter-languages fastmcp
```

各语言 grammar 按需安装：

```bash
# 已支持语言（9 种）
pip install tree-sitter-rust tree-sitter-typescript tree-sitter-python \
            tree-sitter-kotlin tree-sitter-go tree-sitter-java \
            tree-sitter-c tree-sitter-cpp tree-sitter-javascript

# P0 扩展语言（C# / Ruby）
pip install tree-sitter-c-sharp tree-sitter-ruby

# P1 扩展语言（PHP / Swift）
pip install tree-sitter-php tree-sitter-swift

# P2 扩展语言（Scala / Terraform/HCL）
pip install tree-sitter-scala tree-sitter-hcl

# P3 扩展语言（Elixir）
pip install tree-sitter-elixir

# 可选依赖
pip install semgrep                  # 多语言静态安全扫描
pip install sentence-transformers    # 向量嵌入（语义搜索；当前实现为 BLOB + Rust/numpy 余弦相似度，sqlite-vec/vec0 虚拟表待落地）
```

> 未安装某语言 grammar 时，扫描该语言文件会跳过并打印警告，不会崩溃。
> `sqlite-vec` 当前未在生产代码中加载，安装不会带来额外收益；语义搜索使用 sentence-transformers + BLOB 存储 + Rust/numpy 余弦相似度（D1 状态）。

### 2. 获取代码

```bash
git clone https://github.com/nuoyazhizhou/callwarden.git
cd callwarden
```

Call Warden 通过 `cw.py` 入口脚本运行，使用 `cw` 命令调用所有功能。

### 3. 验证安装

```bash
# 验证 CLI
cw --help

# 验证 MCP Server（应能启动并等待 stdio 输入）
cw server --help

# 验证依赖状态（全部应为 [OK]）
cw install --check
```

### 4. 设置别名（可选）

`cw` 命令通过 `cw.py` 入口脚本运行。建议设置别名以便全局使用：

```bash
# Linux（写入 ~/.bashrc；macOS 已于 2026-10-23 收口，见「Daemon 跨平台部署」）
alias cw="python /path/to/callwarden/cw.py"

# Windows PowerShell（写入 $PROFILE）
Set-Alias -Name cw -Value "python C:\path\to\callwarden\cw.py"
```

### 5. 构建代码图谱

```bash
cd /path/to/your/project
cw refresh --all
```

数据库将创建在 `$HOME/.callwarden/callwarden.db`（用户级单库，多 workspace 通过 `workspace_id` 逻辑隔离）。

### 6. （可选）编译 Rust 扩展

如需 PyO3 性能加速：

```bash
cd rust_ext
pip install maturin
maturin develop --release
```

未编译时自动回退到 Python 实现，功能不受影响。

## Docker 部署

### 1. 构建镜像

Dockerfile 见 [Dockerfile](Dockerfile)。

```bash
cd callwarden
docker build -t call-warden:latest -f docs/Dockerfile .
```

### 2. 运行容器（CLI 模式）

```bash
# 挂载项目目录和 $HOME/.callwarden（数据库持久化）
docker run --rm \
  -v /path/to/your/project:/workspace \
  -v $HOME/.callwarden:/root/.callwarden \
  -w /workspace \
  call-warden:latest --refresh-all
```

### 3. 运行容器（MCP Server 模式）

```bash
docker run --rm \
  -v /path/to/your/project:/workspace \
  -v $HOME/.callwarden:/root/.callwarden \
  -w /workspace \
  -e CALLWARDEN_WORKSPACE=/workspace \
  call-warden:latest server
```

### 4. 多容器共享部署

Call Warden 支持多容器共享同一个数据库：

```bash
# 宿主机安装一次（或用容器）
# 数据库放在 $HOME/.callwarden/（所有容器共享挂载）
# 每个容器配置 MCP client 指向同一个数据库路径

# 容器 A：构建图谱
docker run --rm \
  -v /path/to/project-a:/workspace \
  -v $HOME/.callwarden:/root/.callwarden \
  call-warden:latest --refresh-all

# 容器 B：查询（共享数据库）
docker run --rm \
  -v /path/to/project-a:/workspace \
  -v $HOME/.callwarden:/root/.callwarden \
  call-warden:latest --search "login"
```

> SQLite WAL 模式支持多读者单写者，写入自动排队，多进程安全。

## MCP Server 配置

### stdio 模式（默认，推荐）

适用于 MCP client 直接启动并管理 Server 进程。

#### 自动安装（推荐）

使用 `cw install-agent` 自动生成 MCP 配置 + rules/skill + hooks：

```bash
# 项目级（生成到 .callwarden/agent-integrations/，可入库共享）
cw install-agent all

# 全局写入（安全合并到用户配置，开箱即用）
cw install-agent claude-code --global
cw install-agent cursor --global
```

支持 18 种 AI Agent（覆盖用户清单的 16 个 + claude-desktop + kiro）：

- **T1（6）**：claude-code、cursor、trae、qoder、antigravity、gemini-cli
- **T2（8）**：windsurf（= Devin Desktop）、opencode、jetbrains-junie、cline、kimi-code、codebuddy-cli、deep-code、kiro
- **T3（3）**：codex（TOML 格式）、zed（context_servers 格式）、pearai（兼容 Cursor 格式）
- **额外**：claude-desktop（桌面应用）

另有 3 个**市场发布类**（不可脚本写入）：Comate AI IDE（百度 MCP World）、CodeBuddy IDE（IDE 设置面板）、华为云码道（IDE 配置，公测中）。

**自动检测**：`cw install --detect-agents` 通过三层策略（CLI 命令 → `~/` 配置目录 → Windows `%APPDATA%`/`%LOCALAPPDATA%` 路径）发现本机已安装 Agent，配合 `cw install --agent` 自动写入对应 MCP 配置。

详见 [CLI 参考 → install-agent](cli_reference.md#install-agent生成-ai-agent-集成包)。

#### 手动配置

如果需要手动配置，以下各 Agent 的配置文件路径供参考：

**Claude Desktop**（`~/Library/Application Support/Claude/claude_desktop_config.json`）：

```json
{
  "mcpServers": {
    "callwarden": {
      "command": "python",
      "args": ["-m", "callwarden.server"],
      "env": {
        "CALLWARDEN_WORKSPACE": "/path/to/your/project"
      }
    }
  }
}
```

**Trae IDE**（`.trae/mcp.json` 或项目设置）：

```json
{
  "mcpServers": {
    "callwarden": {
      "command": "python",
      "args": ["-m", "callwarden.server"],
      "cwd": "/path/to/callwarden",
      "env": {
        "CALLWARDEN_WORKSPACE": "/path/to/your/project"
      }
    }
  }
}
```

**使用 Docker 容器作为 Server**：

```json
{
  "mcpServers": {
    "callwarden": {
      "command": "docker",
      "args": [
        "run", "--rm",
        "-v", "/path/to/your/project:/workspace",
        "-v", "/path/to/.callwarden:/root/.callwarden",
        "-w", "/workspace",
        "call-warden:latest", "server"
      ]
    }
  }
}
```

### SSE 模式

适用于远程访问或多客户端共享。

```bash
# 启动 SSE Server
cw server --transport sse
```

Client 配置指向 `http://<host>:<port>/sse`。

### 工作区切换

MCP Server 启动后，可通过工具切换工作区：

```python
# 通过 MCP 工具切换
mcp.call_tool("set_active_workspace", {"workspace_id_or_name": "my_project"})
```

或启动时通过环境变量 `CALLWARDEN_WORKSPACE` 指定默认工作区。

## 环境变量

| 变量 | 说明 | 默认值 |
|------|------|--------|
| `CALLWARDEN_WORKSPACE` | 默认工作区根路径 | 自动检测当前目录 |
| `CALLWARDEN_DB_PATH` | 自定义数据库路径 | `$HOME/.callwarden/callwarden.db` |
| `HOME` | 用户主目录（决定 `.callwarden` 位置） | 系统默认 |

## 数据库备份与恢复

### 备份

SQLite 数据库是单文件，备份简单：

```bash
# 方法 1：直接复制（确保没有写入操作进行中）
cp $HOME/.callwarden/callwarden.db backup_$(date +%Y%m%d).db

# 方法 2：使用 .backup 命令（在线备份，推荐）
sqlite3 $HOME/.callwarden/callwarden.db ".backup backup_$(date +%Y%m%d).db"

# 方法 3：备份整个 .callwarden 目录
tar -czf callwarden_backup_$(date +%Y%m%d).tar.gz -C $HOME .callwarden/
```

### 恢复

```bash
# 停止所有 Call Warden 进程
# 恢复数据库
cp backup_20260101.db $HOME/.callwarden/callwarden.db
```

### 自动备份（可选）

```bash
# 添加到 crontab，每天凌晨 3 点备份
# 注：用户级单库架构（AGENTS.md 规则），路径为 ~/.callwarden/callwarden.db（不再使用 hash 子目录）
0 3 * * * sqlite3 $HOME/.callwarden/callwarden.db ".backup '/backups/cw_$(date +\%Y\%m\%d).db'"
```

## 升级指南

### Schema 迁移自动执行

Call Warden 的 Schema 迁移在启动时自动执行：

```bash
# 升级代码后，首次运行会自动检测版本并迁移
git pull
cw status    # 自动迁移并显示状态
```

迁移逻辑在 `db_base.py` 中：
1. 读取当前 Schema 版本（从 `schema_version` 表）
2. 对比 `SCHEMA_VERSION` 常量
3. 逐版本执行 `ALTER TABLE` / `CREATE TABLE`
4. 更新版本号

> 迁移是增量且幂等的，可安全重复执行。建议升级前备份。

### 升级步骤

```bash
# 1. 备份数据库
sqlite3 $HOME/.callwarden/callwarden.db ".backup '/tmp/cw_backup.db'"

# 2. 拉取新代码
cd callwarden
git pull

# 3. 更新依赖（重新运行一键安装脚本）
cw install

# 4. （可选）重新编译 Rust 扩展
cd rust_ext && maturin develop --release && cd -

# 5. 触发 Schema 迁移
cw status

# 6. （可选）增量更新图谱
cw refresh --all
```

### Docker 升级

```bash
# 1. 备份（用户级单库，无 hash 子目录）
docker run --rm \
  -v $HOME/.callwarden:/root/.callwarden \
  call-warden:latest \
  sh -c "sqlite3 /root/.callwarden/callwarden.db '.backup /root/.callwarden/backup.db'"

# 2. 拉取新镜像
docker pull call-warden:latest

# 3. 运行（自动迁移）
docker run --rm \
  -v /path/to/project:/workspace \
  -v $HOME/.callwarden:/root/.callwarden \
  call-warden:latest --status
```

## Daemon 跨平台部署

> **阶段状态**：D0（daemon 化）已交付跨平台传输、Peer_Credential、串行化点、
> Authoritative_Clock、Attestation、Stage_Toggle、稳定错误码、自动唤起与互斥、
> Degraded_Mode 分流。P1–P4 仍标记 **planned/unavailable**，不得声明 P1 门禁可用
> （Requirement 13.1）。以下描述的是 D0 已交付能力。

### 平台支持矩阵

| 平台 | 端点类型 | 传输协议 | Peer_Credential 来源 | 自动唤起方式 |
|------|----------|----------|----------------------|-------------|
| Linux | Unix 域套接字 | UDS (SO_PEERCRED) | UID + GID + PID | systemd user service |
| macOS（已收口） | Unix 域套接字 | UDS (LOCAL_PEERCRED) | UID + GID（无 PID） | launchd user agent |
| Windows | 命名管道 | `\\.\pipe\callwarden-<user-sid>` | 对端 SID (GetNamedPipeClientProcessId) | detached process |

> **macOS 已收口（2026-10-23）**：macOS 行描述的是**源码保留**的运行时能力
> （`LOCAL_PEERCRED` / file lock / launchd 代码未删，与缺陷无因果关系），
> 但 macOS 已不再是受支持平台——bundled SQLite 双实例共享 -wal/-shm 导致
> malformed 撕裂面（CI run 39923719831 实证，无可用修法）。发布物、CI
> 门禁与构建链均已收口，裁决与证据：
> docs/testing/ci_malformed_bisect_evidence.md 十三/十四节。

**端点排除决策**（Requirement 14.20–14.21）：
- **不使用监听 TCP 端口**：操作系统对 TCP 连接不提供 Peer_Credential，无法满足 Requirement 14.5（Peer_Identity 仅从 OS 凭据派生）。
- **不使用本机 HTTPS 端点**：同理，TLS 不提供 OS 级 Peer_Credential。
- **Windows 不使用 AF_UNIX**：Windows AF_UNIX 实现不提供 Peer_Credential，无法满足 Requirement 14.5。

### Windows 命名管道端点

**管道命名**（Requirement 14.18）：管道名从 owner 用户 SID 派生，格式为 `\\.\pipe\callwarden-<user-sid>`，确保每用户唯一端点。

**安全描述符（SDDL）**（Requirement 14.18）：仅授权 owner SID 的 connect + read/write 权限，可选授权 local administrators 组，不授权任何其他 SID——等价于 Unix 域套接字的 owner + mode 0660 语义（Requirement 14.3）。

**多实例保活**（Requirement 14.19）：daemon 维持至少两个命名管道实例；每接受一个连接后立即创建替换实例，确保两次 accept 之间的连接请求不返回 pipe-busy 或 endpoint-absent 错误。

### macOS launchd 部署

> **已收口（2026-10-23）**：macOS 不再是受支持平台，以下命令仅描述源码保留
> 的能力，不再作为受支持部署路径。理由与证据见上「平台支持矩阵」注记。

```bash
# 安装 launchd user agent（Requirement 14.25）
cw daemon install --platform macos
# 生成的 plist 位于 ~/Library/LaunchAgents/com.callwarden.daemon.plist
# launchd 负责按需激活（on-demand activation）
```

### Windows 服务托管

```powershell
# daemon 自动唤起为 detached process（Requirement 14.24）
# 不需要手动安装服务；客户端连接失败时自动拉起
# detached process 存活到客户端进程退出之后
```

### daemon 配置文件与阶段 3 配置切换生效（stage3-checkpoint-G6）

daemon 启动链路**统一携带 `--config`**：

| 启动入口 | 实际命令 |
| --- | --- |
| `cw daemon start` / 自动唤起 | `cw-daemon --http-bind <host:port> --config <data_root>/daemon.json` |
| `scripts/refresh_shared_runtime.ps1` | 同上（`Get-DaemonConfigPath` 解析路径） |

配置文件路径：`CW_DAEMON_CONFIG` 可显式覆盖；否则为
`<home_root>/.callwarden/daemon/daemon.json`（Windows），非 Windows 默认
`/var/lib/callwarden/daemon.json`（设置 `CALLWARDEN_HOME` 时改用
`<CALLWARDEN_HOME>/.callwarden/daemon/daemon.json`）。
`home_root` 解析顺序为 `CALLWARDEN_HOME > USERPROFILE > HOME`，与 daemon 侧
`default_callwarden_dir()` 及 `scripts/refresh_shared_runtime.ps1` 的
`Get-DaemonConfigPath` 一致（CG-D1G）。裸启动 daemon（不带 `--config`）时
同样按该顺序推导默认配置根，但显式 `CW_DAEMON_DATA_ROOT` 优先（CG-D1H）。

**首次启动自举**：文件不存在时 daemon 以 `DaemonConfig::default()` 生成并落盘
（`load_or_init_daemon_config`），因此 `--config` 不会因文件缺失而启动失败。
文件存在但 JSON 解析失败时 **fail-closed**——daemon 拒绝启动且不改写原文件。

**阶段 3 图谱切换（Req 15.8 / 15.9）**：

```bash
# 仅写配置（不重启，供外部编排）
cw graph-model migration switch --config <daemon.json> --graph <graph.db>

# 受控切换：写配置 → 重启 daemon → 校验生效；失败自动回退并再次重启
cw graph-model migration switch --config <daemon.json> --graph <graph.db> --restart
```

`--restart` 编排顺序：

1. `graph_model.migration.switch`（备份原配置为 `<config>.stage3-backup`）；
2. `cw daemon stop` → `cw daemon start --wait <restart-timeout>`；
3. 校验配置内 `codegraph_db_path_template` 与目标 `graph.db` 等价；
4. 任一步失败 → `graph_model.migration.rollback`（字节级恢复备份）→ 再次重启；
5. 输出 `ok`、`verified`、`rolled_back`、`rollback_errors` 供证据引用。

> 未加 `--restart` 时仍只写配置：适用于调用方自行控制重启（例如停机维护窗口）。
> 回退失败不会被静默忽略，`rolled_back=false` 且 `rollback_errors` 列出具体失败码。

### Linux systemd 部署

```bash
# 安装 systemd user service（Requirement 14.26）
cw daemon install --platform linux
# 生成的 unit 位于 ~/.config/systemd/user/callwarden-daemon.service
# systemd 负责按需激活
```

### Daemon 不可用时的行为

**自动唤起**（Requirement 14.22）：客户端无法连接端点时，尝试启动 daemon，在有界等待窗口内以指数退避重试。窗口默认 **10 秒**（客户端时钟测量），可通过配置调整。窗口内重试成功则在已建立的连接上继续原请求。

**单实例互斥**（Requirement 14.23）：多个会话并发触发自动唤起时，通过跨进程互斥原语确保每用户端点至多一个运行中的 daemon 进程——Windows 使用 named mutex，Linux 使用 file lock（macOS 的 file lock 代码保留但平台已收口）。不创建第二个 Protected_Mutation 串行化点（Requirement 14.6）。

**Degraded_Mode 分流**（Requirements 14.27–14.30）：有界等待窗口耗尽后，按操作类型分级处理：

| 操作类型 | Degraded_Mode 行为 | 理由 |
|----------|-------------------|------|
| Read_Only 查询 | 直连只读 SQLite 连接执行并返回结果 | 只读不改变状态，安全降级 |
| Index_Write | 直连 SQLite 执行 | 派生事实不含授权语义，可从当前 workspace 重算 |
| Governance_Write | **fail closed**，返回 Structured_Reason + 可执行恢复指引 | 授权/门禁决策必须经 daemon 串行化点 |

**Governance_Write 恢复指引**包含该平台的具体 daemon 拉起命令与端点位置，不是泛化的"数据库正忙"。

**降级产物审计**（Requirements 14.31, 14.33）：
- Degraded_Mode 产出的记录标记降级原因，审计可区分 daemon 路径与降级路径的记录。
- 降级路径直连 SQLite 写入的记录因缺有效 daemon 签发 Attestation，被 Evidence_Gate 判为 **invalid**，不满足任何 Blocking_Clause——因此系统**不设物理写屏障**，通过 Attestation 有效性规则保证降级产物不能过门禁。

### P4 Lease 边界（Requirements 14.32, 11.13）

> **阶段状态**：P4 未启用，以下为正向陈述的目标边界。

- Lease 保证的是 **daemon 在线期间的并发正确性**：同一 task + role 的 Protected_Mutation 经 daemon 串行化点排序，fencing counter 防止旧持有者在新租约生效后继续写入。
- **防篡改归属 Attestation 与追加式 Evidence_Ledger**，而非归属 Lease 本身。
- **不得描述为能防止离线直接改库**：离线直接修改 SQLite 不经 daemon，但产出的记录缺有效 Attestation，被 Evidence_Gate 判为 invalid，不满足任何 Blocking_Clause（Requirement 14.31）。

### 环境变量

| 变量 | 说明 | 默认值 |
|------|------|--------|
| `CALLWARDEN_DAEMON_MODE` | daemon 模式：`local` / `auto` / `enterprise` | `auto` |
| `CALLWARDEN_DAEMON_TIMEOUT` | 自动唤起有界等待窗口（秒） | `10` |
| `CALLWARDEN_DAEMON_ENDPOINT` | 自定义 daemon 端点路径 | 平台默认派生 |

## 故障排查

### 数据库锁定

```bash
# 查看锁状态
sqlite3 $HOME/.callwarden/callwarden.db "PRAGMA journal_mode;"

# WAL 模式下不应有锁定问题，如遇到：
# 1. 确保没有多个写入进程
# 2. 停止所有 cw 进程（含 MCP Server / watcher / daemon）后等待 5 秒，让 WAL 自动 checkpoint
# 3. 显式触发 checkpoint（不会丢数据）：
sqlite3 $HOME/.callwarden/callwarden.db "PRAGMA wal_checkpoint(PASSIVE);"
#
# ⚠ 禁止：rm callwarden.db-wal / callwarden.db-shm
#   - WAL 文件中的事务可能尚未合并到主库，删除会丢数据
#   - -shm 文件是 WAL 索引，删除会触发重建但不会解决锁
#   - 参见 AGENTS.md §数据库路径：禁止删除主数据库或 WAL/SHM 文件
```

### 数据库损坏

```bash
# ⚠ 禁止直接删除 ~/.callwarden/callwarden.db 重置数据库
#   会丢失：任务编排数据 / 符号图谱 / 调用链 / 注释恢复历史 / Semgrep 找出
#   参见 AGENTS.md §数据库路径

# 1. 先备份当前数据库（即使损坏也保留 -wal/-shm，可能还能 recover）
cp $HOME/.callwarden/callwarden.db ~/callwarden-backup-$(date +%Y%m%d).db
cp $HOME/.callwarden/callwarden.db-wal ~/callwarden-backup-$(date +%Y%m%d).db-wal 2>/dev/null || true

# 2. 尝试 .recover 恢复（不修改原库）
sqlite3 $HOME/.callwarden/callwarden.db ".recover" > recovered.sql
sqlite3 new.db < recovered.sql

# 3. 确认 new.db 可用后再替换
cw refresh --all  # 在临时目录验证 new.db
mv new.db $HOME/.callwarden/callwarden.db
```

### Semgrep 不可用

PyInstaller 自包含包不会嵌入 Semgrep 的 Python/OCaml 运行时。Call Warden
通过 `PATH` 查找 `semgrep` 可执行文件，因此需要安全扫描能力时仍需单独安装。

```bash
# 检查安装
semgrep --version

# 如未安装
pip install semgrep
```

未安装时，Semgrep 相关命令会自动降级并提示。

### LSP 服务器不可用

```bash
# 通过 MCP 工具检查
mcp.call_tool("lsp_check_available", {"language": "python"})

# 安装对应 LSP 服务器
pip install pyright              # Python
npm install -g typescript        # TypeScript
go install golang.org/x/tools/gopls@latest  # Go
rustup component add rust-analyzer  # Rust
```

### 向量嵌入不可用

```bash
# 检查依赖（仅 sentence-transformers；sqlite-vec 当前未接入生产代码）
pip install sentence-transformers

# 重新生成嵌入
cw embed --force
```

向量服务不可用时，语义搜索自动回退到关键词匹配。

## CI/CD 集成

### Bootstrap Gate（自举门禁检查）

Call Warden 提供自举门禁脚本 `cicd/bootstrap_check.py`，在 CI 流程中检查自举闭环健康度，决定是否阻断合并。

**检查项**（任一失败即阻断，退出码 1）：
1. `db_stale=True`：数据库滞后于当前 HEAD（需先 `cw refresh --all`）
2. `blocking_findings_count > 0`：有阻塞级质量发现（需先修复）
3. `audit_verify.broken_count > 0`：审计链有损坏记录（需先修复）

**使用方式**：

```bash
# 直接运行
python -m callwarden.cicd.bootstrap_check

# 退出码：0=通过，1=失败
echo $?
```

**GitHub Actions 集成**：

参考 `.github/workflows/callwarden.yml`，在 PR 检查流程中添加 bootstrap-gate job：

```yaml
jobs:
  bootstrap-gate:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
        with:
          fetch-depth: 0
      - name: Set up Python
        uses: actions/setup-python@v5
        with:
          python-version: '3.11'
      - name: Install Call Warden
        run: pip install -e ".[core]"
      - name: Refresh code graph
        run: cw refresh --all
      - name: Run bootstrap gate
        run: python -m callwarden.cicd.bootstrap_check
```

门禁失败时 PR 显示红色 X，输出失败原因和推荐修复动作。

### Git Hooks（task_capture_diff 闭环）

Call Warden 提供 `cw install-hook post-commit` 一键安装 post-commit hook，让 Agent 在 commit 后自动把文件变更捕获到 task/audit 闭环。

**前置条件**：
- 已安装 Call Warden 并注册当前工作区（`cw refresh --all` 至少跑过一次）
- 至少有一个 `in_progress` 状态的任务（否则自动跳过）

**安装**：

```bash
# 方式 1：从环境变量 CALLWARDEN_TASK_ID 读取 task_id（推荐，可动态切换任务）
cw install-hook post-commit

# 方式 2：硬编码 task_id（适合长任务周期固定一个任务）
cw install-hook post-commit --task-id T-1783349079762-8246
```

**触发流程**：
1. Agent 完成编辑后执行 `git commit -m "..."`
2. post-commit hook 自动触发 `cw task capture-diff --auto`
3. 自动检测当前 `in_progress` 任务，取 `HEAD~1` 作为 base
4. 调用 `db.task_capture_diff(task_id, base=HEAD~1, dry_run=False)` 写入 change_audit / audit_chain / scan_run
5. 触发 `run_task_completion_review` 质量审查，输出 decision / findings / next_action

**fail-soft 设计**：
- 没有进行中的任务：输出 "No in_progress task found"，正常退出（不影响 commit）
- 数据库锁或异常：捕获异常并打印提示，`|| true` 兜底退出码 0
- 双层 fail-soft：DB 层 + CLI 层都包 try/except，确保不影响 git commit

**手动调用**：

```bash
# 直接调用 --auto 模式（无需通过 hook）
cw task capture-diff --auto

# 传统手动模式（必须指定 task_id）
cw task capture-diff T-1783349079762-8246 --base HEAD~1
```

**卸载**：

```bash
cw install-hook post-commit --uninstall
```

**环境变量传递 task_id**（推荐方式）：

```bash
# 设置当前任务 ID（hook 会自动读取）
export CALLWARDEN_TASK_ID=T-1783349079762-8246
git commit -m "feat: implement xxx"
unset CALLWARDEN_TASK_ID
```

> 未设置 `CALLWARDEN_TASK_ID` 且未硬编码 task_id 时，hook 静默跳过，不影响 commit。

## 下一步

- [快速开始](quickstart.md)：从零开始使用
- [CLI 命令参考](cli_reference.md)：全部命令
- [架构设计](architecture.md)：理解 Schema 和 Mixin
- [Dockerfile](Dockerfile)：Docker 镜像构建文件
