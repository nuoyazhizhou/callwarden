# 交付证据：daemon `where`/`which` 探针补齐 CREATE_NO_WINDOW

- 任务：T-1796381739919-c0e282b0
- 提交：d5c262d1c6b1efc2b951017268b36c829836968b
- 前序：T-1796381235247-402147d0（`1fa39ab`，git/semgrep/python 子系统统一）

## 问题

`daemon/query_compat_handlers.rs:4679` 的 MCP server 可用性探针用裸
`std::process::Command::new(which_cmd)`（Windows 为 `where`），且位于 `SERVERS`
循环内——daemon 无控制台时会连续派生 conhost 窗口。

## 修复

```diff
-        let found = std::process::Command::new(which_cmd)
+        let found = crate::daemon::subprocess::command(which_cmd)
```

参数、`output()` 捕获语义不变；索引用 `HEAD` + 精确替换重建，不含工作树漂移。

## 验证

```
cargo test --no-default-features --features sqlite-bundled --lib daemon::query_compat_handlers
→ 31 passed / 0 failed
```

daemon 生产路径现已无未加标志的子进程创建点；残留仅 `#[cfg(test)]` 夹具
（`workspace.rs`/`overlay.rs`/`snapshot_git.rs`/`view_api.rs`/`workspace_view.rs`/
`register_workspace.rs`/`single_instance.rs:372`）。

## 回滚

`git revert d5c262d`；单行构造方式变更，无状态迁移。
