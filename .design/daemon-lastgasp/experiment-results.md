# daemon last-gasp 退出记录 — E2 实验结果与回归结论（R0）

- **feature**: daemon-lastgasp
- **卡**: `T-1795945067436-04adf1c4`（step#3/#4，C5）
- **执行**: executor-lastgasp-01（inst-lastgasp-20261129-01）
- **执行时间**: 2026-11-29 20:56 +0800（E2 实测）；回归取证 2026-11-29 21:2x +0800
- **被测二进制**: `rust_ext/target/debug/cw-daemon.exe`（**debug 构建**，含本卡全部 Rust 改动）
  - sha256: `cad3714ee695b7e1cac5e59f7e2bae5aaca519f621ad64a3f0aea15f428f78d9`
  - 产物核验：`lastgasp-panic-selftest` / `last-gasp.jsonl` / `CW_DAEMON_LAST_GASP_PATH` / `daemon.shutdown RPC` / `console ctrl event` 字符串全部命中
- **原始 JSON**: `payloads/e2-lastgasp-results.json`（未跟踪证据，全文见下）

---

## 1. E2 三场景结果（实测）

隔离三件套：`USERPROFILE`+`HOME`=<tmp>、`CW_DAEMON_TASK_DB=<tmp>\task.db`、
独立 endpoint（127.0.0.1:6399）。仅杀实验 pid，实验后删 <tmp>。
共享 daemon（pid 14316 / 127.0.0.1:6374）health 前后各一次，字段一致，全程只读未扰。

| 场景 | daemon_pid | 关键观测 | 判定 |
|---|---|---|---|
| (a) 优雅停（cw daemon stop → daemon.shutdown RPC） | 41936 | stop 回执 `mechanism=rpc_graceful`；records 0→1；记录 `reason=exit`、`message=daemon.shutdown RPC`、`pid=41936`、`version=dc33318…`（当时真实 HEAD）、`exe_sha256=cad3714e…`（与二进制一致） | **PASS** |
| (b) panic 注入（lastgasp-panic-selftest） | 14800 | selftest pid=21448、退出码 **101**；records 0→1；记录 `reason=panic`、`message=lastgasp selftest: intentional panic`、`location=src\bin\cw_daemon.rs:3547:17`、`thread=main`；stderr 尾部可见链式默认 hook 输出（panic 信息保留给 daemon-stderr.log） | **PASS** |
| (c) taskkill /F 强杀（负对照） | 9284 | taskkill rc=0（「成功: 已终止 PID 为 9284 的进程。」）；进程退出；records 0→**0**（无新记录——能力边界成立） | **PASS** |

summary：`{"pass_count": 3, "na_count": 0, "fail_count": 0, "all_pass_or_na": true}`

### 原始 JSON（payloads/e2-lastgasp-results.json 全文）

```json
{
  "task": "T-1795945067436-04adf1c4",
  "feature": "daemon-lastgasp",
  "generated_at": "2026-11-29T20:56:41+08:00",
  "daemon_bin": "C:\\git_work\\callwarden\\rust_ext\\target\\debug\\cw-daemon.exe",
  "build_profile": "debug",
  "binary_sha256": "cad3714ee695b7e1cac5e59f7e2bae5aaca519f621ad64a3f0aea15f428f78d9",
  "isolation": "USERPROFILE+HOME=<tmp>, CW_DAEMON_TASK_DB=<tmp>/task.db, 独立 endpoint；仅杀实验 pid；实验后删 <tmp>",
  "shared_daemon_health_before": {
    "rc": 0,
    "body": {
      "security_profile": "https_mtls_v1",
      "endpoint": "https://127.0.0.1:6374",
      "pid": 14316,
      "git_commit": "26f419f47f42b3d074aab4a95ca0dd40ca03fb47",
      "schema_version": 61,
      "worker_status": "disabled_no_compat_routes",
      "capability_registry_revision": "http-mvp-cap-registry-v1",
      "cert_expires_in_days": 354
    }
  },
  "scenarios": [
    {
      "scenario": "a-exit-record",
      "endpoint": "https://127.0.0.1:6399",
      "daemon_pid": 41936,
      "manifest_endpoint": "https://127.0.0.1:6399",
      "records_before": 0,
      "stop_output": {
        "ok": true,
        "action": "stop",
        "status": "stopped",
        "pid": 41936,
        "mechanism": "rpc_graceful"
      },
      "process_exited": true,
      "records_after": 1,
      "matched_record": {
        "ts": 1795957010,
        "pid": 41936,
        "reason": "exit",
        "message": "daemon.shutdown RPC",
        "version": "dc333182c4d1e478f522d4904037b41caef23843",
        "exe_sha256": "cad3714ee695b7e1cac5e59f7e2bae5aaca519f621ad64a3f0aea15f428f78d9"
      },
      "pass": true
    },
    {
      "scenario": "b-panic-record",
      "endpoint": "https://127.0.0.1:6399",
      "daemon_pid": 14800,
      "records_before": 0,
      "selftest_pid": 21448,
      "selftest_returncode": 101,
      "selftest_stderr_tail": "\nthread 'main' (13996) panicked at src\\bin\\cw_daemon.rs:3547:17:\nlastgasp selftest: intentional panic\nnote: run with `RUST_BACKTRACE=1` environment variable to display a backtrace\n",
      "records_after": 1,
      "matched_record": {
        "ts": 1795957019,
        "pid": 21448,
        "reason": "panic",
        "message": "lastgasp selftest: intentional panic",
        "version": "dc333182c4d1e478f522d4904037b41caef23843",
        "exe_sha256": "cad3714ee695b7e1cac5e59f7e2bae5aaca519f621ad64a3f0aea15f428f78d9",
        "location": "src\\bin\\cw_daemon.rs:3547:17",
        "thread": "main"
      },
      "pass": true
    },
    {
      "scenario": "c-taskkill-control",
      "endpoint": "https://127.0.0.1:6399",
      "daemon_pid": 9284,
      "records_before": 0,
      "taskkill_rc": 0,
      "taskkill_output": "成功: 已终止 PID 为 9284 的进程。",
      "process_exited": true,
      "records_after": 0,
      "matched_record": null,
      "pass": true
    }
  ],
  "shared_daemon_health_after": {
    "rc": 0,
    "body": {
      "security_profile": "https_mtls_v1",
      "endpoint": "https://127.0.0.1:6374",
      "pid": 14316,
      "git_commit": "26f419f47f42b3d074aab4a95ca0dd40ca03fb47",
      "schema_version": 61,
      "worker_status": "disabled_no_compat_routes",
      "capability_registry_revision": "http-mvp-cap-registry-v1",
      "cert_expires_in_days": 354
    }
  },
  "summary": {
    "pass_count": 3,
    "na_count": 0,
    "fail_count": 0,
    "all_pass_or_na": true
  }
}
```

### 结论（对应 AC）

- **AC-2-2 (a)**：daemon.shutdown RPC 优雅停止后出现 `reason="exit"` 记录，message
  标明 RPC 来源，pid/version/exe_sha256 齐备——**优雅退出可观测，PASS**。
- **AC-2-2 (b)**：hidden selftest 注入 panic（exit 101）后出现 `reason="panic"` 记录，
  message 含固定标记、location 为 file:line:col、thread=main——**panic 可观测，PASS**；
  同时 AC-2-3（hide=true、不进 serve 路径、固定标记）由本场景与源码断言共同承载。
- **AC-2-2 (c)**：taskkill /F 强杀后**无新记录**——能力边界负对照成立，**PASS**
  （本沙箱 taskkill 可执行，无需 N/A；死亡记录由 registry 死亡口径兜底，两层互补）。
- **AC-3-2**：三重隔离实测有效（manifest/PKI/last-gasp 全落 <tmp>）；共享 daemon
  health 前后一致（pid 14316 未变）；无任何共享实例写操作——**PASS**。

---

## 2. cargo check / 测试回归结论（AC-3-1）

### 2.1 cargo check（全量 lib + bins）

```
$ cd rust_ext && cargo check
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 16.77s
```

通过；告警均为既有（未用 import 等，与 last-gasp 无关——`grep last_gasp` 零命中）。

### 2.2 cargo test — last_gasp 模块（AC-2-1）

```
$ cargo test --lib last_gasp
running 4 tests
test daemon::last_gasp::tests::best_effort_missing_and_blocked_dirs_do_not_panic ... ok
test daemon::last_gasp::tests::env_override_isolates_path_and_does_not_pollute_default ... ok
test daemon::last_gasp::tests::panic_hook_end_to_end_writes_panic_record ... ok
test daemon::last_gasp::tests::record_exit_writes_schema_complete_jsonl ... ok

test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 2260 filtered out; finished in 1.51s
```

### 2.3 cargo test — daemon 相关套件（排除已知慢模块）

```
$ cargo test --lib daemon:: -- --skip daemon::workspace --skip daemon::snapshot_state
test result: ok. 1517 passed; 0 failed; 1 ignored; 0 measured; 746 filtered out; finished in 65.19s
```

**全绿，无新红。**

### 2.4 全量基线引用（含本卡 Rust 改动的树）

`daemon::workspace` / `daemon::snapshot_state` 存在**既有**慢测试（单测 ≥60s，
CPU 密集型夹具全量 DB 哈希，非死锁）——由并行卡
`T-1795956932379-8a5cda68`（daemon-workspace-test-hang，HEAD e0c1ff3 立项）专门承载，
与本卡无关。该卡实测全量基线（**依据 HEAD e0c1ff3，即已包含本卡 step#0/#1/#2 全部
Rust 改动**）：

```
test result: ok. 2252 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 2690.79s
```

即：**包含本卡改动的全量套件 0 failed**。本卡此后唯一 Rust 改动为 6c58f2d
（selftest 子命令更名，枚举变体重命名，无行为变化），且 E2 已用更名后二进制实测通过。

### 2.5 AC-3-1 判定

- `cargo check` 通过（2.1）；
- last_gasp 单测全绿（2.2）；
- daemon 相关套件排除已知慢模块后全绿（2.3）；
- 含本卡改动的全量套件基线 0 failed（2.4，并行卡实测）；
- 生产 serve 路径除 hook 安装与断点埋点外无行为变化（diff 范围核对：仅白名单
  last_gasp.rs / mod.rs / cw_daemon.rs 三文件）。

**AC-3-1 PASS。**

---

## 3. 遗留与边界（如实声明）

1. 强杀（TerminateProcess/taskkill /F）场景 hook 不执行、无记录——**设计能力边界**，
   由 daemon-liveness C4 的 registry 死亡口径 + daemon-stderr.log 兜底（两层互补）。
2. 启动期早期失败（配置/bind/schema `return 1`）不写 last-gasp——边界由 C1 的
   daemon-stderr.log 承载（requirements-brief §2 明确不做）。
3. E2 用 debug 构建二进制（sha256 cad3714e…）；生产部署由主理人统一走
   refresh_shared_runtime 流程（本卡不 push、不部署）。
4. `version` 字段实测取 daemon CWD 的真实 git hash（E2 实测 dc33318…=当时 HEAD）；
   git 不可得时退化为 "unknown"（单测覆盖字段非空，E2 实测真实值）。
5. unix 侧接线为对称设计（cfg(unix) 隔离），本机 Windows 实测覆盖 windows 侧；
   unix 侧语法由条件编译保证，未在 linux 实机验证。
