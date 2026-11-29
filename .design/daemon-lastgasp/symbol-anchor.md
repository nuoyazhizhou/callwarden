# daemon last-gasp 退出记录 — 符号锚定（R0）

- **feature**: daemon-lastgasp
- **阶段**: R0（初版锚定；基于对 rust_ext 既有 panic/log 基建的实读）
- **生成时间**: 2026-11-29 17:35 +0800
- **依据 HEAD**: `fb212dc`
- **判定口径**: `reuse`（原样复用既有符号）/ `extend`（在既有符号上扩分支）/ `new`（新建符号）

---

## 1. 锚定表

| # | 设计元素 | 判定 | 锚定符号 | 证据 | 文件:行（阅读辅助，不用于 title） |
|---|---|---|---|---|---|
| E1 | panic hook 安装点（平台中立，两平台同时覆盖） | **extend** | `cw_daemon.rs::main` | 源码核对：main 按 cfg 分发到 unix::main/windows::main 之前是唯一平台中立位置；现无任何 hook 安装 | `rust_ext/src/bin/cw_daemon.rs:26-45` |
| E2 | 优雅退出埋点（两平台 serve 主循环断点） | **extend** | `windows::serve` / `unix::serve` | 源码核对：windows 断点 = `STOP_FLAG`（console ctrl，3854）与 `http_stop`（shutdown RPC，3860），断点后 graceful shutdown（3921-3930）；unix 对称断点在 1730-1738 | `rust_ext/src/bin/cw_daemon.rs:3849-3931`、`rust_ext/src/bin/cw_daemon.rs:1729-1738` |
| E3 | last-gasp 路径 home 解析（USERPROFILE/HOME → `~/.callwarden`） | **reuse** | `http_server::http_manifest_dir` | 源码核对：读 USERPROFILE/HOME，home 不可用回退默认 data_root；E2 实验的 USERPROFILE 重定向即随此隔离 | `rust_ext/src/daemon/http_server.rs:2288-2295` |
| E4 | version 字段（git hash）来源 | **reuse** | `http_server::current_git_commit` | 源码核对：`git rev-parse HEAD`，失败返回 "unknown"；health 端点生产实证返回真实 hash（daemon CWD 继承自 spawner 的 repo 根） | `rust_ext/src/daemon/http_server.rs:2300-2314` |
| E5 | exe_sha256 可选字段来源 | **reuse** | `http_server::compute_binary_sha256` + `sha2` crate 依赖 | 源码核对：读 current_exe 全量 sha256；Cargo.toml 已依赖 sha2 0.10 | `rust_ext/src/daemon/http_server.rs:2317`、`rust_ext/Cargo.toml:91` |
| E6 | last-gasp 模块（本卡主体） | **new** | 拟新增 `daemon::last_gasp`：`install_panic_hook` / `record_exit` / `last_gasp_path` / 内部 `append_record` | 反证：全仓 grep 无 `set_hook`、无 last-gasp 符号；`daemon/mod.rs` 无对应模块声明 | 待建（`rust_ext/src/daemon/last_gasp.rs` + `mod.rs` 声明） |
| E7 | 注入 panic 的实验入口（E2(b) 用） | **new** | 拟新增 `cw_daemon` hidden 子命令 `LastgaspSelftest`（clap `hide = true`，安装 hook 后 panic 固定标记消息） | 反证：现无任何可触发的 panic 注入路径；serve 启动失败均为 `return 1` 非 panic | 待建（`rust_ext/src/bin/cw_daemon.rs` windows/unix 两份 Cli） |
| E8 | E2 隔离实验脚本 | **new** | `payloads/e2_lastgasp.py` | 无既有脚本可复用（daemon-liveness 的 e2 观察存活、不停止 daemon，本卡需优雅停/注入 panic/强杀三场景） | 待建（`.design/daemon-lastgasp/payloads/`） |
| E9 | E2(a) 优雅停止手段 | **reuse** | `cw daemon stop` 的 daemon.shutdown RPC 优先路径（`cli/daemon_commands.py:540-545`，`HttpDaemonRpcClient`） | 源码核对：RPC 失败才回退 taskkill /F；USERPROFILE 重定向下 health/manifest 解析指向隔离实例 | `cli/daemon_commands.py:472-581` |

## 2. 影响面与不改清单

```
改动面（step#1/#2）：
  rust_ext/src/daemon/last_gasp.rs   new：last-gasp 模块（E6）
  rust_ext/src/daemon/mod.rs         extend：+1 行 `pub mod last_gasp;`
  rust_ext/src/bin/cw_daemon.rs      extend：main 首行装 hook（E1）+ 两平台 serve 断点埋点（E2）
                                     + hidden selftest 子命令（E7）
  .design/daemon-lastgasp/payloads/e2_lastgasp.py   new：E2 三场景实验壳（E8）
  .design/daemon-lastgasp/experiment-results.md    new：E2 JSON 结果与结论

明确不动：
  server/daemon_autostart.py         C1 stderr 重定向已落地，本卡不重复（Rust 自派生路径，无需传 env）
  server/host_process_registry.py    C4 registry 死亡口径已落地，强杀场景由其兜底
  rust_ext/src/daemon/task_collab*   治理面
  daemon_mutex / judgment 既有防线   不碰
  scripts/refresh_shared_runtime.ps1 C5 已接线 $LogPath，不重复
  共享 daemon（pid 3120 / 12690）    只读 health，不重启不杀
```

## 3. 调用图留痕

```
cw_daemon::main (cw_daemon.rs:26)                       # ★ E1：首行 install_panic_hook（平台中立）
  └─> windows::main / unix::main
        └─> serve
              ├─ [运行期任意线程 panic]
              │     └─> last_gasp::install_panic_hook 的 hook（E6，new）
              │           ├─> append_record(reason="panic", message, location, thread)
              │           └─> 先前 hook（默认 stderr → C1 daemon-stderr.log）
              ├─ [主循环断点 STOP_FLAG]      ─> record_exit("signal", "console ctrl")   # ★ E2
              ├─ [主循环断点 http_stop]     ─> record_exit("exit", "daemon.shutdown RPC") # ★ E2
              └─> graceful shutdown → return 0

last_gasp_path (E6)
  ├─ CW_DAEMON_LAST_GASP_PATH env 优先（测试/实验缝）
  └─ http_manifest_dir(E3, reuse)/runtime/last-gasp.jsonl
version 字段 = current_git_commit(E4, reuse)；exe_sha256 = compute_binary_sha256(E5, reuse，惰性)

E2 实验（payloads/e2_lastgasp.py，E8）：
  (a) cw daemon stop（E9，reuse，RPC 优雅）→ 断言 exit 记录
  (b) cw-daemon lastgasp-panic-selftest（E7，new）→ 断言 panic 记录
  (c) taskkill /F → 断言无新记录（负对照）
```

行号口径：`fb212dc` 实测。锚定一律用符号名。
