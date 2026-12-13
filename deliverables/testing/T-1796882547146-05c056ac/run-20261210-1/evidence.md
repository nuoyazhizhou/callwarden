# 任务 T-1796882547146-05c056ac 步骤 #3 验收证据

- 日期：2026-12-10
- 执行身份：cw-alm-executor / sess-20261210-alm-fix / executor
- 提交：`11fe701b9c0c6d4d4c0741692e0a486303b3ce31`（tree `04cf1e52`，mid-merge 下 plumbing 路径限定提交，merge 状态原样保留）

## 验收结果

| 命令 | 结果 |
|---|---|
| `validate_skip.py --self-check` | **27 pass / 0 fail / 0 warn，RESULT: PASS**（详见 self-check.txt） |
| `validate_skip.py --verify-reviews` | **10 pass / 0 fail / 1 warn，RESULT: PASS**（详见 verify-reviews.txt） |

原 4 项 FAIL 全部消除：

1. 账本 468 站点 vs SKIP_SITES 320 → 重算后 320/320（count_total_320）
2. `source_baseline.json` skip_sites_hash_baseline 过期 → pin 至当前 SKIP_SITES.json sha256 `29c052c4…`
3. generator_hash_baseline 过期 → pin 至当前 gen_test_cases.py sha256 `2fba4f88…`
4. file_sha256 磁盘不符 → 重算后 320/320 匹配（file_sha256_disk_match）

唯一 WARN：`human_review_not_started`（human_confirmed_count=0）——TP-03 设计内状态，本卡不宣称审查完成。

## gen_test_cases --check 说明

共享工作树当前处于相邻任务发起的 merge（MERGE_HEAD=40fd0410）中，`docs/testing/STATIC_AUDIT.json`、`docs/testing/TEST_CASES.md`、`docs/testing/manifests/mcp/mcp_tools.json` 含 UU 冲突标记，`--check` 严格 JSON 解析失败——红完全由相邻 merge 造成，非本任务改动。

已用 `git archive HEAD`（11fe701b）干净导出运行 `--check`：**Static planning inventories match; tests NOT_RUN，exit 0（PASS）**。本任务 5 个白名单文件均非 gen_test_cases.py 产出物，不影响其输入 hash。

## 提交内容（恰 5 个白名单文件）

- `docs/testing/planning/skip/site_reviews.json`（重算账本：320 站点/106 文件，27 条承接 + 293 条重判 + 148 条删除）
- `docs/testing/planning/skip/AUDIT_CONTRACT.md`（§3/§4/§5/§5.1/§7 口径同步 + 新增 §11 重算记录）
- `docs/testing/planning/skip/runtime_mapping.schema.json`（position_kind 八类计数等）
- `docs/testing/planning/skip/validate_skip.py`（计数断言对齐 320/308/12/106）
- `docs/testing/registration/source_baseline.json`（两 pin 更新）
