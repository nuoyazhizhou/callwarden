# step#3 test 证据 — E2 三场景实验壳（C5）

- task: T-1795945067436-04adf1c4
- step: #3 (test), Step ID S-1795945067445-05324c30
- executor: executor-lastgasp-01 (inst-lastgasp-20261129-01)
- 基线 HEAD: e0c1ff3（step#2 提交后；运行时 HEAD 已被并行线推进至 dc33318，version 字段实测取到该值）
- 日期: 2026-11-29

## 改动

**新建 `.design/daemon-lastgasp/payloads/e2_lastgasp.py`**（约 330 行，E8）：

- 三重隔离（沿用 daemon-liveness E2 先例）：`USERPROFILE`+`HOME`=<tmp> →
  manifest/单实例锁/PKI/last-gasp.jsonl 全落 `<tmp>/.callwarden`；
  `CW_DAEMON_TASK_DB=<tmp>\task.db`；`--http-bind 127.0.0.1:<自动选空闲端口>`。
  仅杀实验 pid（TerminateProcess），实验后删 <tmp>；**不含任何共享实例写操作**。
- `bootstrap_pki`：启动前离线 `cw pki init --bind <同端口>`（幂等本地 CA），
  在 `<tmp>/.callwarden/pki` 创建 pr_owner 客户端身份——解决隔离实例 mTLS 客户端
  证书缺失（daemon 只 ensure CA/server cert，不签 owner 身份）。
- 场景 (a) exit-record：直启隔离 daemon → 等 manifest + `cw daemon health` 就绪 →
  `cw daemon stop --wait 30`（同 USERPROFILE 重定向，E9 reuse）→ 等进程退出 →
  断言 reason="exit"、message 含 "shutdown RPC"、pid 匹配。
- 场景 (b) panic-record：直启隔离 daemon → 同二进制 `lastgasp-panic-selftest`
  （同 USERPROFILE）→ 断言 exit code 101、新增 reason="panic"、message 含
  "lastgasp selftest:"、location 非空、pid 匹配、记录数 +1。
- 场景 (c) taskkill-control：直启隔离 daemon → 记行数 → `taskkill /F` →
  断言行数不变（负对照；不可执行则记 N/A 留证）。
- 共享实例只读留痕：`cw daemon health` 前后各一次（AC-3-2）。
- 输出：`payloads/e2-lastgasp-results.json`（binary_sha256 / 每场景
  {scenario, daemon_pid, records_before, records_after, matched_record, pass} /
  summary）。

**附带修正（step#1 交付物，commit 6c58f2d）**：E2(b) 首跑发现 clap 派生子命令名
为 `lastgasp-selftest`，与契约 C3/任务卡要求的 `lastgasp-panic-selftest` 不符——
两平台枚举变体 `LastgaspSelftest` → `LastgaspPanicSelftest`（kebab 派生即
`lastgasp-panic-selftest`），重建二进制后 E2(b) 通过。

## 验证（实测，debug 构建）

二进制：`rust_ext/target/debug/cw-daemon.exe`，
sha256 = `cad3714ee695b7e1cac5e59f7e2bae5aaca519f621ad64a3f0aea15f428f78d9`
（产物核验：`lastgasp-panic-selftest`/`last-gasp.jsonl`/`CW_DAEMON_LAST_GASP_PATH`/
`daemon.shutdown RPC`/`console ctrl event` 字符串全部命中）。

完整三场景运行（e2-lastgasp-results.json，generated_at 2026-11-29T20:56:41+08:00）：

| 场景 | daemon_pid | 结果 |
|---|---|---|
| (a) exit-record | 41936 | stop mechanism=**rpc_graceful**，records 0→1，matched：reason=exit / message="daemon.shutdown RPC" / pid=41936 / version=dc333182…（并行线推进后的真实 HEAD） / exe_sha256= cad3714e…（与二进制一致）→ **PASS** |
| (b) panic-record | 14800 | selftest pid=21448 rc=**101**，records 0→1，matched：reason=panic / message="lastgasp selftest: intentional panic" / location="src\bin\cw_daemon.rs:3547:17" / thread=main / pid=21448 → **PASS**；stderr 尾部同时可见链式默认 hook 输出（panic 信息进 daemon-stderr.log 的能力保留） |
| (c) taskkill-control | 9284 | taskkill rc=0（"成功: 已终止 PID 为 9284 的进程。"），进程退出，records 0→**0**（无新记录，能力边界负对照成立）→ **PASS** |

summary：`{"pass_count": 3, "na_count": 0, "fail_count": 0, "all_pass_or_na": true}`

共享 daemon（pid 14316 / 127.0.0.1:6374）health 前后均 rc=0 且字段一致
（git_commit=26f419f… 为其启动时缓存值）——全程只读未扰（AC-3-2）。

## 风险

- taskkill /F 在本沙箱可执行（与 daemon-liveness E1 的嵌套进程限制不同——
  直接 Popen + taskkill 子进程均放行），负对照实测成立，无需 N/A。
- E2 结果 JSON 按 daemon-liveness 先例留在 payloads/ 作未跟踪证据；
  结论与 JSON 全文将嵌入 step#4 的 experiment-results.md（白名单内）提交。
- 场景 (c) 若在更严格沙箱下被拦，脚本已内置 N/A 留证路径（pass=null）。
