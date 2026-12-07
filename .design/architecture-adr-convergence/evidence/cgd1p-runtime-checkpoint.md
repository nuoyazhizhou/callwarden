# CG-D1P-RUNTIME checkpoint：环境级前置收口

- 任务：`T-1796686653832-0e661544`「[ADR-S3] CG-D1P-RUNTIME：任务库权威统一 + 部署含 C1/C2/D2 的 runtime」
- 步骤：`S-1796686653858-0fef0574`（audit，序号 3）
- Executor：`executor-adr-s3` / `executor-adr-s3-inst1` / `executor-adr-s3-20261203`
- 日期：2026-12-08
- 状态：**executor 交付完成，待 Reviewer 盲审 → Adjudicator 裁决**

## 1. 交付范围（仅环境面，零源码改动）

| 交付物 | 位置 | 说明 |
| --- | --- | --- |
| 任务库权威统一 | `~/.callwarden/daemon/daemon.json` | `task_db_path: governance.db → callwarden.db`，其余键不变；SHA-256 `54D4F534…2038` → `EE02040F…D22E` |
| 配置备份 | `~/.callwarden/daemon/daemon.json.bak-cgd1p-20261208_073905` | 与变更前逐字节一致（`54D4F534…2038`） |
| runtime 部署 | `~/.callwarden/runtime/current/cw-daemon.exe` | 旧 `E6744F6D…`(56,235,520 B, 12-06) → 新 `89CC0D8B…`(55,747,072 B, 12-08，含 C1/C2/D2) |
| runtime 备份 | `~/.callwarden/runtime/previous-20261208_073905/` | 旧 exe 原件，回滚用 |
| 证据 | `cgd1p-runtime-precheck.md` / `-deploy.md` / `-verify.md` / `-checkpoint.md` | 本目录 |
| 脚本 | `cgd1p_runtime_deploy.py` / `cgd1p_runtime_restart.py` / `cgd1p_runtime_smoke.py` | 可复跑 |

## 2. 验收对照

| 卡内验收 | 结果 |
| --- | --- |
| `daemon.json.task_db_path` 与真实任务权威一致 | **PASS**：C:\Users\wanpi\.callwarden\callwarden.db |
| 部署含 C1/C2/D2 的 runtime | **PASS**：exe SHA-256 `89CC0D8B…`，`cw status` 出现 `codegraph_source` |
| 重启不丢卡 | **PASS**：干净 env 连续 3 次重启（pid 17828→31368→24168），D1/D2/D3/本卡/FTS 卡全部可见 |
| workspace binding 有效 | **PASS**：D1 `next-action` 返回正常投影，无 `E_TASK_NOT_FOUND` / `E_TASK_WORKSPACE_UNBOUND` |
| C1 冒烟 | **PASS**：`workspace.file.symbol_content` 返回 2,190 字符正文 + `content_source` |
| C2 冒烟 | **PASS**：`sql_fallback_search_symbols` 命中 `search.rs:52` |
| 库文件不删除/不移动 | **PASS**：`graph.db` / `cas.db` hash 前后一致 |

## 3. 缺口处置

| 缺口 | 状态 |
| --- | --- |
| G-D2-ENV-1（`task_db_path` 与真实任务权威不一致） | **已修复**（本卡） |
| G-D2-ENV-2（新二进制上线需先解决任务库权威 + binding） | **已解除**（本卡 3 次重启验证） |
| G-D1-5（运行中 daemon 早于 C1/C2 提交） | **已修复**（本卡部署） |
| G-D2-ENV-3（A3 K 层计数对治理 schema/图库的隐式依赖） | **部分**：任务库已统一；`cw status files` 仍为 legacy 2301，因生产 `graph.db` 缺 FTS 导致只读 `ensure_graph_schema` 失败 → 转 `T-1796686658959-3ffdd30c` |
| G-D1-4（生产 graph.db 无 FTS5） | **未修**，归 `T-1796686658959-3ffdd30c` |
| `claim_current_step` / `matches_current_routing=null` 投影缺口 | **未修**（既有缺口，D1 precheck §8 注），不阻塞本卡 |

## 4. 残余风险与披露

1. **`toolchain_db_path` 与 `task_db_path` 现指向同一文件**（均为 `callwarden.db`）。这是历史默认口径
   （`default_authority_task_db_path()` 同样指向该库），非新增耦合；如需拆分应另立卡。
2. **C2 FTS 生产生效未验证**：默认 legacy 下 search 走 legacy `symbols_fts`；graph 模式 trigram 依赖 FTS 前置卡。
3. **默认 `CW_CODEGRAPH_SOURCE=legacy`** 未变更（灰度放量属 D2 决策 5 顺序，不在本卡）。
4. 本卡未改动任何源码，也未修改 `graph.db` / `cas.db` / `callwarden.db` 的 schema。

## 5. 回滚（30 秒级）

```powershell
taskkill /F /PID <当前 cw-daemon pid>
Copy-Item "$HOME\.callwarden\runtime\previous-20261208_073905\cw-daemon.exe" `
          "$HOME\.callwarden\runtime\current\cw-daemon.exe" -Force
Copy-Item "$HOME\.callwarden\daemon\daemon.json.bak-cgd1p-20261208_073905" `
          "$HOME\.callwarden\daemon\daemon.json" -Force
# 以显式任务库启动（D2 演练口径）
$env:CW_DAEMON_TASK_DB="$HOME\.callwarden\callwarden.db"; python cw.py daemon ping
```

回滚后 `daemon.json` 应恢复 `54D4F534…2038`，exe 恢复 `E6744F6D…E95B`。

## 6. 红线核对

- 未删除、未移动、未改名任何 `*.db`；
- 未触碰 EPIC `T-1796108999469-6b442af4`（保持 `in_progress`）；
- D1 `T-1796655786003-145dc7b4`、D3 `T-1796654835333-bc0f8c10` 未被 claim；
- 未修改源码、未重建库、未执行 FTS 构建。

## 7. 后续

1. 本卡：Reviewer 盲审 → Adjudicator apply/close；
2. `T-1796686658959-3ffdd30c`（FTS 前置）：备份 graph.db → 建 `blob_symbols_fts` + `graph_fts_state` →
   校验 → 观察 `cw status files` 切到 K 层计数；
3. 两项前置完成后，回到 D1 `T-1796655786003-145dc7b4` 重跑 precheck（B 组/C3/全量重索引仍为剩余缺口）。
