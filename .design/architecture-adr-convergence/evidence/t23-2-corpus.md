# 23.2 基准语料与基准数据根证据（Req 14.2、11.7）

- 任务：`T-1796111007683-fe225e48`「[ADR-S5] 阶段 5：存储引擎评估」
- 步骤：`S-1796111007699-ff1e449c`（23.2 implement）
- 目标文件：`rust_ext/benches/corpus/manifest.json`（新增）、`rust_ext/benches/corpus/mod.rs`（新增）、
  `rust_ext/benches/harness/mod.rs`（挂载 `#[path = "../corpus/mod.rs"]`）
- Executor：`trae-executor` / `inst-1793414579172-exec` / `sess-1793414579172`
- 日期：2026-12-06
- 性质：语料清单 + 数据根隔离 + 合成固件生成；测试只用 `tempfile`，**不写生产数据根**

## 1. 固定语料（design §7.2）

`manifest.json` 记录 5 个 git 语料（commit 为 2026-12-06 本机实测 `git rev-parse HEAD`）：

| 语料 | commit | 状态 | 来源 |
| --- | --- | --- | --- |
| callwarden | `43deccd069f11a8cc5ee600f2e3acc08f50b6394` | pinned | 本仓 |
| hermes-agent | `31a161a6d2b9169dddf6633c096fe038e6925d0f` | pinned | `testcode/hermes-agent` |
| orca | `02a1251c2d721a29e3b69848bc793f1e3aa21ef0` | pinned | `testcode/orca` |
| GitNexus | `302969291748086e2825e8142f047a703d983dd9` | pinned | `testcode/GitNexus` |
| TokenSlim | — | **not_cloned** | design §7.2 列出，但本机未克隆 |

**披露**：TokenSlim 未纳入本轮评估，清单显式标记 `not_cloned`（`commit=null`）。校验规则要求
`not_cloned` 条目不得携带 commit，因此不存在「用分支名冒充固定 commit」的路径；本轮评估只用
4 个 pinned 语料 + 合成固件 project。

### 固定性校验（fail-closed）

- `schema_version` 必须为 1，`data_class` 必须为 `test`，`marker_file` 必须为 `data_root.json`；
- `pinned` 条目：commit 只能是 **40 位十六进制** 或 `synthetic:` 前缀标识；分支名、短 hash、
  缺失 commit 一律 `E_CORPUS_MANIFEST_INVALID`；
- `not_cloned` 条目：带 commit 即失败；
- 至少一个 `c_repos >= 2` 的合成 project，且必须有跨仓库头文件引用（`.h`、两端 repo 均在
  `repos` 内、不得自引用）。

## 2. 基准数据根隔离（Req 11.7 / design §5.5）

`BenchmarkDataRoot`：

| 行为 | 实现 |
| --- | --- |
| 解析 | `CW_ADR_BENCH_DATA_ROOT` 优先；默认 `%USERPROFILE%\.callwarden-bench`（Unix `~/.callwarden-bench`），与生产根 `%USERPROFILE%\.callwarden` **平级**而非其子目录 |
| 生产根拒绝 | 相同或位于生产根内 → `E_BENCH_ROOT_PRODUCTION`；生产根集合含 `~/.callwarden` 与 `C:\var\lib\callwarden`（Unix `/var/lib/callwarden`） |
| 标记文件 | `data_root.json`；缺失时按 `data_class=test` 创建；已存在且为 `production` → `E_BENCH_ROOT_NOT_TEST`，**不覆盖**原标记 |
| 路径比较 | 组件级、大小写不敏感，避免 `\.callwarden-bench` 被 `\.callwarden` 字符串前缀误伤 |
| 语料目录 | `<root>/corpus/<label>` |

## 3. 多 repo 固件合成项目

`materialize_synthetic_firmware()` 在基准数据根内生成两个 C repo：

```text
<bench>/corpus/multi-repo-firmware/fw-core/include/fw_core.h
<bench>/corpus/multi-repo-firmware/fw-core/src/core.c
<bench>/corpus/multi-repo-firmware/fw-app/include/app.h
<bench>/corpus/multi-repo-firmware/fw-app/src/main.c   # include "../../fw-core/include/fw_core.h"
```

`fw-app/src/main.c` 跨仓库引用 `fw-core` 的头文件，满足 design §7.2「通过头文件互相引用」；测试断言
产物路径必须 `starts_with(bench.path())`。

## 4. 验证

```text
cargo test --test adr_harness corpus -- --nocapture
running 8 tests
corpus::production_root_is_rejected_without_side_effects ... ok
corpus::manifest_is_valid_and_uses_fixed_commits ... ok
corpus::drifting_commit_is_rejected ... ok
corpus::synthetic_cross_include_must_point_to_other_repo_header ... ok
corpus::production_marker_is_rejected_without_overwrite ... ok
corpus::benchmark_root_initializes_test_marker ... ok
corpus::synthetic_firmware_has_cross_repo_include ... ok
workloads::tests::read_workloads_do_not_mutate_corpus ... ok   （过滤命中）
test result: ok. 8 passed; 0 failed; 0 ignored
```

关键断言：

- 4 个 pinned commit 均为 40 位十六进制；`main` / 短 hash / 缺失 commit 全部拒绝；
- 生产根与其子目录都返回 `E_BENCH_ROOT_PRODUCTION`，且拒绝时**不创建**任何目录/标记；
- `production` 标记不覆盖；
- 合成固件 main.c 含跨仓库头文件引用，且产物全部落在基准数据根内。

## 5. 已知限制

- manifest 的 `approx_files` 是设计文档量级，不参与判定；
- 本轮未把 4 个 git 语料真实索引成 graph.db（23.3 使用合成语料的可复现基准库，
  符合阶段 0 已归档基线口径）；真实语料索引属于后续性能回归门禁的扩展项，不在本步骤伪造。
