# step#0 fix 证据 — last_gasp 模块（C1）

- task: T-1795945067436-04adf1c4
- step: #0 (fix), Step ID S-1795945067445-05307e78
- executor: executor-lastgasp-01 (inst-lastgasp-20261129-01)
- 基线 HEAD: 26f419f
- 日期: 2026-11-29

## 改动

1. **新建 `rust_ext/src/daemon/last_gasp.rs`**（约 190 行，daemon::last_gasp 模块，C1）：
   - `pub fn install_panic_hook()`：幂等（`HOOK_INSTALLED: AtomicBool` swap 守卫）；
     `take_hook()` 取先前 hook → `set_hook` 安装新 hook：组装记录（reason="panic"，
     message = payload downcast String/&str 兜底 "unknown panic"，location = file:line:col，
     thread = 线程名）→ `append_record` 落盘 → **链式调用先前 hook**；
     hook 内零 unwrap、全 best-effort；安装时预热 version 缓存。
   - `pub fn record_exit(reason: &str, message: &str)`：写一行 reason ∈ {exit, signal}
     记录（原样记录不校验），供 serve 断点埋点。
   - `pub fn last_gasp_path() -> PathBuf`：`CW_DAEMON_LAST_GASP_PATH` env 优先
     （非空才生效），否则 `http_manifest_dir()/runtime/last-gasp.jsonl`（E3 reuse）。
   - 内部 `append_record`：`WRITE_LOCK: Mutex<()>` 串行（中毒时 into_inner 继续）+
     append/create + 父目录 create_dir_all；写失败仅 eprintln，不 panic 不阻断。
   - version：`VERSION_CACHE: OnceLock` 缓存 `current_git_commit()`（E4 reuse）；
     exe_sha256：`EXE_SHA256_CACHE: OnceLock` 惰性缓存 `compute_binary_sha256()`（E5 reuse）。
   - 记录 schema：必填 ts（unix 秒）/pid/reason/message/version/exe_sha256；
     可选 location/thread（缺省不出现键）。
2. **`rust_ext/src/daemon/mod.rs`**：+5 行（含空行），`pub mod last_gasp;` + doc 注释。

## 验证

```
$ cd rust_ext && cargo check --lib
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 27.31s
```

- 编译通过；`cargo check --lib 2>&1 | grep -i last_gasp` 零命中（无本模块相关告警）。
- 189 warnings 均为既有告警（与本次改动无关）。
- `git status --short -- rust_ext/` 仅白名单两文件：
  `M rust_ext/src/daemon/mod.rs`、`?? rust_ext/src/daemon/last_gasp.rs`。

## 风险

- 单测在 step#2 落地（同文件串行，本步只交付模块本体）。
- serde_json::Value 序列化理论不失败，仍以 `unwrap_or_else` 兜底保持零 unwrap。
