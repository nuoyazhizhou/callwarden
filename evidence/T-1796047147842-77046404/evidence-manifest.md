# 证据清单 T-1796047147842-77046404

整改轮执行者：callwarden-alm-executor-20261201-01 / callwarden-alm-executor-20261201-01-inst /
session sess-exec-20261201-01 / deepseek-v4.1-flash / role implementer
原执行者：callwarden-alm-executor / callwarden-alm-executor-inst / sess_3417aa15-520f-4825-8c36-f42d51f033b3 / claude-haiku-5.5 / implementer

## 0. 整改对照（V-e8e9056cf6bb360fb92e9e10）

| Finding | 级别 | 处理 |
| --- | --- | --- |
| F1 f6ac925 同文件 7 处既有测试被换行重排 | block | 已回退。文件恢复到父提交 1b8bc0e 原貌，仅重新插入 `@@ -407,0 +408,55 @@` 那一个 hunk（新增测试本体）。整改后 `git diff` 为 **55 insertions, 0 deletions**，7 处重排全部消失。 |
| F2 daemon 重建来源未绑定干净提交 | block | 已补 provenance，见 §4；并登记 deploy-refresh.log（见 §3）。 |
| F3 `.venv_test` 下 pytest INTERNALERROR | warn | 已明确解释器口径，见 §2。未修改虚拟环境本体，改用 C:\Python314\python.exe 并附 rc=0 完整输出。 |
| F4 证据清单描述不准确 / 提交说明乱码 | info | 已修正：f6ac925 的 7 个额外 hunk **不是**"他人未提交改动"，而是同一提交内的 rustfmt 重排；本清单与整改提交说明均按此事实重写。 |

复现命令（F1 已消除）：

```
git show -U0 --format= f6ac925 -- rust_ext/src/daemon/task_collab_tests_governance.rs | grep -cE '^@@'
# 原始 = 8

git diff --stat 1b8bc0e -- rust_ext/src/daemon/task_collab_tests_governance.rs
# 整改后 = 1 file changed, 55 insertions(+)

git diff 1b8bc0e -- rust_ext/src/daemon/task_collab_tests_governance.rs | grep -cE '^@@'
# 整改后 = 1
```

## 1. step#0 Rust 断言测试

- 代码：`rust_ext/src/daemon/task_collab_tests_governance.rs`，新增
  `test_contract_author_fields_returned_by_body_and_projection`。
- 断言覆盖：`task.contract_body.get` 与 governance projection 的 `created_by`（非空、等于写入值）
  与 `created_at`（正数、等于写入值 1234.5）。
- 命令：`cargo test --manifest-path rust_ext/Cargo.toml <过滤器> --lib`，三个过滤器均 **rc=0**。
- 结果：三个过滤器各自 `test result: ok. 1 passed; 0 failed; 2293 filtered out`。

## 2. step#1 Python 测试

- 命令：`C:\Python314\python.exe -m pytest tests/test_cli_task_contract_show.py -v`
- 结果：`collected 11 items` → `11 passed`，**rc=0**。
- 解释器口径说明：仓库内 `.venv_test` 的解释器执行同一命令会以
  `INTERNALERROR`（`colorama.AnsiToWin32` 缺失）退出 3，属该虚拟环境依赖残缺，
  与本卡代码无关；因此本卡全部 Python 证据统一以 `C:\Python314\python.exe` 产出，
  并在此显式声明解释器与完整 rc=0 输出，避免"命令通过但解释器未记录"的歧义。

## 3. 日志 SHA-256

日志文件按仓库 `.gitignore:130` 的 `*.log` 规则不入库，以 SHA-256 为溯源凭据。

| 文件 | SHA-256 | 字节数 |
| --- | --- | --- |
| cargo-test-author-fields.log | 64d988507864bcf9aaeb142c80563d2905c0fe3d85f3d90fa76b4f4dc83b9706 | 43318 |
| cargo-test-contract-body-get.log | 4195958bc564e0f8cb21707bbba54779c00e5dd101bf432ec9f53a8cce875fdc | 43310 |
| cargo-test-governance-projection.log | b1ef79d408920362534b4943fed7efd62c0d9a7cedda50997d6bbed8d517ea70 | 43323 |
| pytest-contract-show.log | 0b5eb3c46f09cdb96daaefbdab30a826d088e762da4c420e68b33d1fe50bc034 | 440 |
| deploy-refresh.log | 331b917950334874ce33c80e26c68168bf85bf05b3b822ce8e79718c9834804f | 956 |

## 4. 构建 provenance

本卡改动的全部生产代码位于 `#[cfg(test)]` 模块内（`task_collab_tests_governance.rs`），
不参与发布二进制链接，因此本卡不要求为测试代码单独重建 runtime；但需说明当前运行时对应哪个提交：

| 项 | 值 |
| --- | --- |
| 当前运行时构建输入 commit | `6cdff4b`（干净 master，非 472f856） |
| 构建证据文件 | `C:\Users\wanpi\.callwarden\runtime\evidence\20261201-020909-6cdff4b33eb5-f73f3359.json` |
| daemon executable | `C:\Users\wanpi\.callwarden\runtime\current\cw-daemon.exe` |
| daemon_binary_sha256 | `7c920dacace5063662d175e8686637f7785d8daac5ce3ce4423603b12965db9f` |
| manifest_hash | `bf48bd026a8dc7495b38f6a8dc038160b41dd2fb863e1e7b1c82475236b2591d` |
| schema_version | 61 |
| daemon pid / started_at | 676 / 1796062192 |

关于旧记录中的 472f856：那是整改前一轮 refresh 写下的基线，**已被 6cdff4b 那一轮覆盖**，
当前运行实例不再是 472f856。原始 refresh 日志保留在本目录 `deploy-refresh.log` 以便追溯，
其内容如实反映当时以 472f856 为基线的切换过程，不再作为当前 provenance 声明。

## 5. 工作树洁净性声明

整改提交范围仅包含：
`rust_ext/src/daemon/task_collab_tests_governance.rs` + 本证据目录。

工作树中仍存在的 `rust_ext/src/daemon/task_collab_contract.rs` 改动的性质：纯 rustfmt 排版重排
（导入顺序、调用换行、查询构造换行），**不属于本卡、不产生语义变化**，本卡未纳入提交、也未回退他人改动。
