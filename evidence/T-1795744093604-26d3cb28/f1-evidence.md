# F1 整改证据（T-1795744093604-26d3cb28）

- 关联卡：T-1795744093604-26d3cb28（parent=T-1795507699058-41d9fcbc Step 3 / commit 0d6fa32）
- finding：F1 🔴 BLOCKER `server/daemon_mutex.py:304-315` `acquire_host_daemon_mutex()` 引用未定义局部变量
- executor：executor-roofix-alm01 / sess-executor-roofix-alm01-20261125
- 修复提交：f0d9c73（当前 HEAD 1104fcc 的祖先，改动经核对仍在主线）

## 修复内容

`acquire_host_daemon_mutex()` 无参数、模块级无 `authority_id` 定义，但原第 312 行
`if not authority_id:` 读未绑定局部变量 → 每次调用必抛 `UnboundLocalError`。
按 reviewer 指定修法补 `authority_id = ""` 一行，再走既有 `get_http_authority_id()`
判空逻辑。

## 实证

1. 不 mock 直调 `acquire_host_daemon_mutex()` → 返回真实 `DaemonMutex` 实例，
   lock_id=e05641b908a6f8b9（host 级 authority+task_db 派生），无异常。
2. `test_spawn_alive_false_full_path_with_real_mutex`（不 mock 真实 host 锁）：
   - 消 TOCTOU 的 :553-567 临界区 host 锁真实获取；
   - 显式 bind :569-589 段可达（cmd 含 `--http-bind 127.0.0.1:4523`）；
   - 注册表 upsert :621-636 段可达（role=daemon, pid=42424）；
   - health 等待 :638-652 段可达（resolve + health 执行，返回 endpoint）。
3. pytest 结果：新增 3 passed；全量（5 个测试文件）54 passed / 9 skipped。

## check items

- 函数内先定义 authority_id='' 再判空：满足。
- 不 mock 直接调用不再抛 UnboundLocalError：满足。
- host 级锁按 authority+task_db 派生、同机所有 endpoint 共享：满足。
