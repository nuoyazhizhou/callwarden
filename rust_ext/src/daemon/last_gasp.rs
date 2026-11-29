//! daemon last-gasp 退出记录（C1，卡 T-1795945067436-04adf1c4）。
//!
//! daemon 进程退出前向 `<runtime>/last-gasp.jsonl` 追加单行 JSON 结构化记录，
//! 让「daemon 为什么死」可观测（承接 daemon-liveness 终审 F-1，AC-01-2 last-gasp 半边）：
//!
//! - **panic**：任意线程 panic 时由 [`install_panic_hook`] 安装的 hook 记录
//!   （reason="panic"，含 message/location/thread），随后**链式调用先前 hook**，
//!   保留默认 stderr panic 输出（被 C1 的 daemon-stderr.log 捕获，两层互补）。
//! - **exit / signal**：优雅退出断点埋点（[`record_exit`]）——
//!   daemon.shutdown RPC → reason="exit"；控制台 Ctrl / SIGTERM/SIGINT → reason="signal"。
//!
//! 能力边界（如实声明）：taskkill /F / TerminateProcess 强杀时 hook 不执行、
//! 无记录——由 registry 死亡口径（daemon-liveness C4 已落地）+ daemon-stderr.log 兜底。
//!
//! 纪律（contracts.md C1）：
//! - hook 内**零 unwrap、全 best-effort**——hook 自身 panic 会 abort，属红线；
//! - `append_record`：`Mutex` 串行化（多线程同时 panic 不丢行）+ best-effort
//!   （写失败仅 `eprintln!`，不 panic、不阻断调用方退出流程）；
//! - `CW_DAEMON_LAST_GASP_PATH` env 优先（测试/实验隔离缝，生产不设置），
//!   否则 `http_manifest_dir()/runtime/last-gasp.jsonl`（与 degrade-events.jsonl /
//!   daemon-stderr.log / host-process-registry.json 同根）；
//! - version = `current_git_commit()` 一次性缓存（`OnceLock`）；
//!   exe_sha256 = `compute_binary_sha256()` 惰性缓存（首次写记录才读 exe）。

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use serde_json::json;

/// 防重复安装守卫：`install_panic_hook` 幂等（重复调用只装一次）。
static HOOK_INSTALLED: AtomicBool = AtomicBool::new(false);

/// JSONL 追加串行化锁（多线程同时 panic / 多处退出埋点不交错丢行）。
/// `Mutex::lock` 中毒（持锁线程 panic）时取内层守卫继续——best-effort，不 panic。
static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// git commit 缓存：启动（首次写记录）一次性 `git rev-parse` 子进程开销。
static VERSION_CACHE: OnceLock<String> = OnceLock::new();

/// exe SHA-256 惰性缓存：首次写记录才读当前 exe 全量字节（正常启动零开销）。
static EXE_SHA256_CACHE: OnceLock<String> = OnceLock::new();

/// 安装 panic hook（幂等；进程启动时在 `fn main` 首行调用，先于任何线程创建）。
///
/// hook 行为：① 组装记录（reason="panic"，message 取 panic payload 的
/// String/&str，兜底 "unknown panic"；location = file:line:col；thread = 线程名）
/// → ② [`append_record`] 落盘 → ③ **链式调用先前 hook**（保留默认 stderr panic
/// 输出，进 C1 的 daemon-stderr.log）。
pub fn install_panic_hook() {
    if HOOK_INSTALLED.swap(true, Ordering::SeqCst) {
        return; // 幂等：已装过，跳过
    }
    // 预热 version 缓存（启动一次性 git 子进程开销，约 10-30ms）
    let _ = version_commit();
    // take_hook 取出先前 hook（无自定义 hook 时为默认 hook），供链式调用
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // ① 组装记录——零 unwrap，全 best-effort
        let message = payload_message(info.payload());
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()));
        let thread = std::thread::current().name().map(|s| s.to_string());
        let record = build_record("panic", &message, location.as_deref(), thread.as_deref());
        // ② 落盘（内部 best-effort：失败仅 eprintln，绝不 panic）
        append_record(&record);
        // ③ 链式调用先前 hook：保留默认 stderr panic 输出（→ daemon-stderr.log）
        previous(info);
    }));
}

/// 优雅退出埋点：写一行 reason ∈ {exit, signal} 记录（reason 原样记录，不做枚举校验）。
///
/// 在 serve 主循环断点处调用、graceful shutdown 完成前落盘；
/// 内部 best-effort，写失败不影响退出流程。
pub fn record_exit(reason: &str, message: &str) {
    let record = build_record(reason, message, None, None);
    append_record(&record);
}

/// last-gasp 记录落盘路径：`CW_DAEMON_LAST_GASP_PATH` env 优先（测试/实验隔离缝，
/// 生产不设置）；否则 `http_manifest_dir()/runtime/last-gasp.jsonl`
/// （USERPROFILE/HOME → `~/.callwarden/runtime/last-gasp.jsonl`）。
pub fn last_gasp_path() -> PathBuf {
    if let Ok(p) = std::env::var("CW_DAEMON_LAST_GASP_PATH") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    super::http_server::http_manifest_dir()
        .join("runtime")
        .join("last-gasp.jsonl")
}

/// 追加单行 JSON + `\n`（append + create，父目录自动创建）。
/// 写失败仅 `eprintln!`——**不 panic、不阻断调用方**（best-effort 契约）。
fn append_record(record: &serde_json::Value) {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    if let Err(e) = append_record_locked(record) {
        eprintln!("[last_gasp] write failed (best-effort): {}", e);
    }
}

/// 持锁执行的实际落盘（调用方须已持 [`WRITE_LOCK`]）。
fn append_record_locked(record: &serde_json::Value) -> std::io::Result<()> {
    let path = last_gasp_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(&path)?;
    // serde_json::Value 序列化实际不会失败；兜底 "{}" 保持零 unwrap
    let mut line = serde_json::to_string(record).unwrap_or_else(|_| "{}".to_string());
    line.push('\n');
    f.write_all(line.as_bytes())
}

/// 组装记录对象：必填 ts/pid/reason/message/version（+exe_sha256），
/// 可选 location/thread（缺省不出现该键）。
fn build_record(
    reason: &str,
    message: &str,
    location: Option<&str>,
    thread: Option<&str>,
) -> serde_json::Value {
    let mut obj = serde_json::Map::new();
    obj.insert("ts".to_string(), json!(now_unix()));
    obj.insert("pid".to_string(), json!(std::process::id()));
    obj.insert("reason".to_string(), json!(reason));
    obj.insert("message".to_string(), json!(message));
    obj.insert("version".to_string(), json!(version_commit()));
    obj.insert("exe_sha256".to_string(), json!(exe_sha256_lazy()));
    if let Some(loc) = location {
        obj.insert("location".to_string(), json!(loc));
    }
    if let Some(t) = thread {
        obj.insert("thread".to_string(), json!(t));
    }
    serde_json::Value::Object(obj)
}

/// panic payload → message：String / &str downcast，兜底 "unknown panic"。
fn payload_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else {
        "unknown panic".to_string()
    }
}

/// version 字段：`current_git_commit()`（E4 reuse）一次性缓存；
/// git 不可得（非 repo CWD / broker 启动链）退化为 "unknown"，记录照写。
fn version_commit() -> &'static str {
    VERSION_CACHE
        .get_or_init(super::http_server::current_git_commit)
        .as_str()
}

/// exe_sha256 可选字段：`compute_binary_sha256()`（E5 reuse）惰性缓存；
/// 读 exe 失败退化为 "unknown"。
fn exe_sha256_lazy() -> &'static str {
    EXE_SHA256_CACHE
        .get_or_init(super::http_server::compute_binary_sha256)
        .as_str()
}

/// 当前 unix 秒（系统时钟早于 epoch 时退化为 0，不 panic）。
fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 串行化锁：所有触 env（CW_DAEMON_LAST_GASP_PATH）的用例互斥执行，
    /// 防并发测试互扰（C4 契约）。中毒后 into_inner 继续，不阻塞其余用例。
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    /// C4-①：record_exit 写临时路径 → 单行 JSON、必填字段齐备、
    /// ts 为合理 unix 秒、pid 为当前进程；可选字段缺省不出现。
    #[test]
    fn record_exit_writes_schema_complete_jsonl() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let tmp = tempfile::tempdir().expect("tempdir");
        let target = tmp.path().join("rt").join("last-gasp.jsonl");
        std::env::set_var("CW_DAEMON_LAST_GASP_PATH", &target);

        record_exit("exit", "schema probe");

        let content = std::fs::read_to_string(&target).expect("文件应被创建");
        let lines: Vec<&str> = content.lines().collect();
        assert_eq!(lines.len(), 1, "应为单行 JSONL，实际 {} 行", lines.len());
        let v: serde_json::Value = serde_json::from_str(lines[0]).expect("合法 JSON");
        // 必填字段 ts/pid/reason/message/version（+exe_sha256）
        let ts = v["ts"].as_u64().expect("ts 为 unix 秒整数");
        assert!(
            ts.abs_diff(now_unix()) <= 300,
            "ts={} 应接近当前时间 {}",
            ts,
            now_unix()
        );
        assert_eq!(v["pid"], json!(std::process::id()), "pid 为当前进程");
        assert_eq!(v["reason"], "exit");
        assert_eq!(v["message"], "schema probe");
        assert!(v["version"].as_str().is_some_and(|s| !s.is_empty()), "version 非空");
        assert!(
            v["exe_sha256"].as_str().is_some_and(|s| !s.is_empty()),
            "exe_sha256 非空"
        );
        // 可选字段缺省不出现（record_exit 无 location/thread）
        assert!(v.get("location").is_none());
        assert!(v.get("thread").is_none());

        std::env::remove_var("CW_DAEMON_LAST_GASP_PATH");
    }

    /// C4-②：CW_DAEMON_LAST_GASP_PATH 指向 tmp_path → 落盘位置随 env、
    /// 不污染真实 `~/.callwarden/runtime/last-gasp.jsonl`（前后内容一致）。
    #[test]
    fn env_override_isolates_path_and_does_not_pollute_default() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let tmp = tempfile::tempdir().expect("tempdir");
        let target = tmp.path().join("isolated").join("last-gasp.jsonl");
        std::env::set_var("CW_DAEMON_LAST_GASP_PATH", &target);

        let real_path = crate::daemon::http_server::http_manifest_dir()
            .join("runtime")
            .join("last-gasp.jsonl");
        let before = std::fs::read_to_string(&real_path).ok();

        record_exit("exit", "env isolation probe");

        assert!(target.exists(), "记录应落在 env 指定路径");
        let content = std::fs::read_to_string(&target).expect("env 路径可读");
        assert!(content.contains("env isolation probe"));
        let after = std::fs::read_to_string(&real_path).ok();
        assert_eq!(
            before, after,
            "真实 ~/.callwarden/runtime/last-gasp.jsonl 不应被改写"
        );

        std::env::remove_var("CW_DAEMON_LAST_GASP_PATH");
    }

    /// C4-③：目录缺失可建 → 自动创建父目录落盘（异常矩阵 #7）；
    /// 父路径被文件占据（模拟只读/不可建目录）→ best-effort 不 panic、不落盘
    ///（异常矩阵 #2/#9：写失败仅 eprintln，不阻断调用方）。
    #[test]
    fn best_effort_missing_and_blocked_dirs_do_not_panic() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let tmp = tempfile::tempdir().expect("tempdir");

        // 场景 A：父目录不存在但可创建
        let a = tmp.path().join("deep").join("new").join("last-gasp.jsonl");
        std::env::set_var("CW_DAEMON_LAST_GASP_PATH", &a);
        record_exit("exit", "create-parent-dirs");
        assert!(a.exists(), "应自动创建父目录并落盘");

        // 场景 B：父路径被普通文件占据 → create_dir_all 必败
        let blocker = tmp.path().join("blocker.txt");
        std::fs::write(&blocker, "x").expect("write blocker");
        let b = blocker.join("nested").join("last-gasp.jsonl");
        std::env::set_var("CW_DAEMON_LAST_GASP_PATH", &b);
        record_exit("exit", "blocked-parent"); // 不得 panic
        assert!(!b.exists(), "不可建目录下不应落盘");

        std::env::remove_var("CW_DAEMON_LAST_GASP_PATH");
    }

    /// C4-④：hook 端到端——env 指向临时文件 → install → catch_unwind 注入 panic
    /// → 断言文件出现 reason="panic"、message 含标记、location 非空、pid 匹配；
    /// 并验证幂等（重复 install 跳过）。用例末尾恢复默认 hook + 清理 env，
    /// 防并发测试互扰与真实 runtime 污染。
    #[test]
    fn panic_hook_end_to_end_writes_panic_record() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let tmp = tempfile::tempdir().expect("tempdir");
        let target = tmp.path().join("hook").join("last-gasp.jsonl");
        std::env::set_var("CW_DAEMON_LAST_GASP_PATH", &target);

        install_panic_hook();
        // 幂等：重复安装只装一次（不替换、不 panic）
        install_panic_hook();

        let result = std::panic::catch_unwind(|| panic!("test marker"));
        assert!(result.is_err(), "catch_unwind 应捕获到注入的 panic");

        let content = std::fs::read_to_string(&target).expect("hook 应已落盘");
        let matched = content
            .lines()
            .find(|l| l.contains("test marker"))
            .expect("应存在含 test marker 的记录行");
        let v: serde_json::Value = serde_json::from_str(matched).expect("合法 JSON");
        assert_eq!(v["reason"], "panic");
        let msg = v["message"].as_str().unwrap_or_default();
        assert!(msg.contains("test marker"), "message={}", msg);
        let loc = v["location"].as_str().unwrap_or_default();
        assert!(loc.contains(".rs") && loc.contains(':'), "location={}", loc);
        assert_eq!(v["pid"], json!(std::process::id()));

        // 恢复默认 hook（take_hook 复位）+ 清理 env
        let _ = std::panic::take_hook();
        std::env::remove_var("CW_DAEMON_LAST_GASP_PATH");
    }
}
