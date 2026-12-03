# 任务 16.3 交付证据：图谱路径切换与回退

- 任务：T-1796110459899-73b1db28（[ADR-S3] 阶段 3：H 层迁移、重新索引与图谱切换）
- 步骤：S-1796110459926-75481808（16.3 实现图谱路径切换与回退）
- 提交：f234e21759f8f2161b57f49bedba3121572314a1
- 日期：2026-12-03
- 需求：Req 15.8、15.9；设计：design.md §8.1 阶段 3（图谱配置指回旧库（只读）；graph.db 可删除重建）

## 交付物

- `rust_ext/src/daemon/config.rs`（白名单内，追加 Stage 3 段 261 行：结构体 + 4 个方法 + 4 个测试）

## 实现内容

1. **切换（内存态）** `switch_stage3_graph_db(&mut self, graph_path)`：
   - 只把 `codegraph_db_path_template` 指向 `graph.db`；`task_db_path`
     （阶段 2 的 governance.db）、`toolchain_db_path` 与其余字段**不变**
     （Req 15.8「只改配置路径」）；
   - 不打开、不写任何数据库文件——旧 `callwarden.db` 字节不变（单测钉住）；
   - fail-closed：目标不存在 → `E_STAGE_SWITCH_TARGET_MISSING`（必须先完成
     重新索引）；已指向目标 → `E_STAGE_SWITCH_NOT_SWITCHED`（重复切换会覆盖
     回退依据）。
2. **回退（内存态）** `rollback_stage3_graph_db(record)`：校验当前图谱路径与记录
   一致后恢复原 `codegraph_db_path_template`（含「空模板 = 主机级单库」语义）；
   不依赖 `graph.db` 文件存在，删除后仍可回退（design 回滚方式）。
3. **配置文件持久化**：
   - `switch_stage3_config_file`：原配置字节级备份为 `<config>.stage3-backup`
     → 切换 → `save_to_file`；校验失败时清理本次备份，保持现场干净；
   - `rollback_stage3_config_file`：从 `<config>.stage3-backup` 字节级恢复，
     返回被移除的切换记录（`graph_db_path` / `original_*`）供迁移证据落档；
     无备份 → `E_STAGE_SWITCH_NOT_SWITCHED`。
4. **记录结构** `Stage3GraphSwitchRecord`（Serialize/Deserialize）：原模板、
   原解析路径（证据）、新图谱路径、切换时间；可落档为阶段 3 迁移证据。
5. 复用阶段 2 的稳定错误码常量，不新增错误码族。

## 行数门禁披露（docs/agent-lessons.md 规则 47，需 Planner/Adjudicator 裁决）

- `config.rs` 由 1427 行增至 **1688 行**，跨越 **1500 行硬阈值**（本 step 净增 261 行）。
- 原因：step 合同把目标文件固定为 `config.rs`，且阶段 2 切换（任务 8.5）已在此文件，
  阶段 3 与它同域、共享 `StageSwitchRecord` 错误码与备份机制。
- 可执行拆分方案（建议立独立技术债任务或并入任务 17 适配时执行）：
  新建 `rust_ext/src/daemon/stage_switch.rs`，把
  `StageSwitchRecord` / `Stage3GraphSwitchRecord` 与
  `switch_stage2_*` / `rollback_stage2_*` / `switch_stage3_*` / `rollback_stage3_*`
  整体迁出（impl DaemonConfig 跨模块合法），`config.rs` 只保留配置结构、resolve、
  环境覆盖与存储冲突校验；预计 `config.rs` 回落 ~1150 行、`stage_switch.rs` ~650 行。
  该拆分涉及阶段 2 已验收代码，超出 16.3 冻结白名单，不在本 step 实施。
- 请求 Adjudicator 显式豁免本次跨线，或将其退回 Planner 拆出独立任务后重做。

## 验收

- `cargo test -p callwarden-core --lib --no-default-features --features sqlite-bundled stage3`：
  4/4 passed；`daemon::config::` 全模块 38/38 passed（含阶段 2 既有用例无回归）；
- `rustfmt` 通过（config.rs）；
- 提交仅 1 个白名单文件（`git show --stat` 可核）。

## 测试覆盖（4 例）

只切图谱不动任务/toolchain 库 + 旧库字节不变 + 重复切换拒绝 + 回退还原、
目标缺失 fail-closed + `graph.db` 删除后仍可回退、配置文件字节级备份/切换/回退、
错记录回退拒绝。
