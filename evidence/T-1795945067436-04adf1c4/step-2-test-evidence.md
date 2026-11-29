# step#2 test 证据 — last_gasp.rs #[cfg(test)] 单测（C4）

- task: T-1795945067436-04adf1c4
- step: #2 (test), Step ID S-1795945067445-05321c24
- executor: executor-lastgasp-01 (inst-lastgasp-20261129-01)
- 基线 HEAD: 86c8d66（step#1 提交后）
- 日期: 2026-11-29

## 改动

`rust_ext/src/daemon/last_gasp.rs` 末尾追加 `#[cfg(test)] mod tests`（约 145 行），
4 个用例 + ENV_LOCK 串行化锁（Mutex，触 env 用例互斥，中毒后 into_inner 继续）：

1. `record_exit_writes_schema_complete_jsonl`（C4-①）：env → 临时路径，
   record_exit("exit", ...) → 读回断言单行 JSON、ts（±300s 内 unix 秒）、
   pid == 当前进程、reason/message 精确匹配、version/exe_sha256 非空、
   可选字段 location/thread 缺省不出现。
2. `env_override_isolates_path_and_does_not_pollute_default`（C4-②）：
   env 指向 tmp → 断言落盘随 env；真实 `~/.callwarden/runtime/last-gasp.jsonl`
   前后快照一致（不污染）。
3. `best_effort_missing_and_blocked_dirs_do_not_panic`（C4-③，异常矩阵 #2/#7/#9）：
   场景 A 父目录缺失可建 → 自动创建父目录落盘；场景 B 父路径被普通文件占据
   （create_dir_all 必败，模拟只读/不可建目录）→ 不 panic、不落盘。
4. `panic_hook_end_to_end_writes_panic_record`（C4-④）：env → 临时文件 →
   install_panic_hook（调用两次验证幂等）→ catch_unwind(panic!("test marker")) →
   断言文件出现 reason="panic"、message 含 "test marker"、location 含 .rs 与冒号、
   pid 匹配；末尾 take_hook 恢复默认 hook + remove_var 清理 env，防并发互扰。

## 验证

```
$ cd rust_ext && cargo test --lib last_gasp
running 4 tests
test daemon::last_gasp::tests::best_effort_missing_and_blocked_dirs_do_not_panic ... ok
test daemon::last_gasp::tests::env_override_isolates_path_and_does_not_pollute_default ... ok
test daemon::last_gasp::tests::panic_hook_end_to_end_writes_panic_record ... ok
test daemon::last_gasp::tests::record_exit_writes_schema_complete_jsonl ... ok

test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 2260 filtered out; finished in 1.51s
```

AC-2-1 满足：`cargo test last_gasp` 全绿（4 passed / 0 failed）。

## 风险

- 场景 B 用「父路径被普通文件占据」模拟只读/不可建目录——Windows 下目录只读属性
  不阻止内部建文件，文件占据法跨平台确定性等价（create_dir_all 必败）。
- hook 用例运行期其他并发测试若 panic，会经链式 hook 写入 env 临时路径（无害，
  断言为 substring 匹配不受多余行影响）；用例结束即恢复默认 hook。
