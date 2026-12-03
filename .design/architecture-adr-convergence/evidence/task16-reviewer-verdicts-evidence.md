# 任务 16 Reviewer 独立复审记录

- 任务：T-1796110459899-73b1db28（[ADR-S3] 阶段 3：H 层迁移、重新索引与图谱切换）
- Reviewer 身份：reviewer-adr-s3 / reviewer-adr-s3-inst1 / reviewer-adr-s3-20261203
- 日期：2026-12-03
- 复审方式：只读；复核提交内容 + 独立复跑测试（未修改任何实现/证据）

## 提交核查

| 提交 | 文件 | 变更 | 结论 |
| --- | --- | --- | --- |
| 7b26593 | migrate_h_layer.rs（新增）、migration/mod.rs | +880 / +2 | 白名单 + 已披露接线 |
| 2db1931 | reindex_compare.rs（新增）、migration/mod.rs | +939 / +2 | 白名单 + 已披露接线 |
| f234e21 | daemon/config.rs | +261 / -0 | 白名单 |

三次提交均纯新增、无删除；除 `migration/mod.rs` 的两行模块接线（已在 result 披露）外无越界文件。

## Verdict（blind_first_pass，overall=pass）

| step | verdict_id | findings |
| --- | --- | --- |
| S-1796110459926-7541de48（16.1） | V-bfc287419f3bcf16c06697fa | [] |
| S-1796110459926-75473514（16.2） | V-0191cbb129d537b436cdba60 | [] |
| S-1796110459926-75481808（16.3） | V-1a8b2b37dca60d1809ef714d | 1 条治理 warn（owner_route=planner，blocking=false） |

## 复审要点

- **16.1**：11 张 H 表与 `graph_store::schema::H_LAYER_TABLES` 同集合同顺序（含 Req 4.10
  的 `defect_patterns` / `defect_fixes`）；整行复制保留 `id`，`file_symbol_versions.file_version_id`
  → `file_versions.id` 引用成立；BLOB 原样；目标空表批量单事务、非空自然键 `IS` 幂等去重；
  旧库 `SQLITE_OPEN_READ_ONLY` 且迁移前后字节哈希一致；`counts_match` 满足 Req 15.5。
- **16.2**：生产 repo 映射取自 governance `repos.data_class` + `workspaces` 三列 root；
  旧库排除绝对路径（`/`、盘符 GLOB、UNC）与 `testcode/`；图库每 repo 最新 snapshot、
  每 blob 最新 `ok` parse，排除 `testcode/`；1% 阈值边界含等于；`NoLegacyBaseline` 不阻塞、
  有旧登记但 0 符号对图库正数判失败；`compare_h_layer_counts` 独立 `COUNT(*)` 复核并检出漂移；
  `compare_from_paths` 三库只读。
- **16.3**：`switch_stage3_graph_db` 只改 `codegraph_db_path_template`，任务/toolchain 路径不变，
  不打开不写库（单测验证旧库字节不变）；目标缺失/重复切换 fail-closed；回退校验记录并恢复
  原模板（含空模板语义），`graph.db` 删除后仍可回退；配置文件 `stage3-backup` 字节级备份/恢复。
- **独立复跑**：`cargo test -p callwarden-core --lib --no-default-features --features sqlite-bundled daemon::migration::`
  → 117/117 passed；`daemon::config::` → 38/38 passed；`stage3` → 4/4 passed。

## 治理 finding（不阻断）

- `config.rs` 由 1427 行增至 1688 行，跨越 1500 行硬阈值（规则 47）。根因：step 合同把目标文件
  固定为 `config.rs`，而阶段 2 切换代码已在该文件。证据文件已给出拆分方案（抽出
  `stage_switch.rs`）。`owner_route=planner`、`blocking=false`，请求 Adjudicator 裁决：
  显式豁免本次跨线，或拆独立技术债任务（拆分涉及阶段 2 已验收代码，超出 16.3 白名单）。
