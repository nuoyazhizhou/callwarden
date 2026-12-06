# 任务 20.3 证据：向量/影响/演化/克隆调用点替换

- 任务：`T-1796110768178-3a8e23cc`（PyO3 替代与 Python 薄客户端收敛）
- Step：`S-1796110768207-3c3ced4`（20.3）
- 日期：2026-12-06
- 执行身份：trae-executor（租约 L-0d6bed618864e473，fencing 1）

## 1. 范围与依据

- tasks.md 20.3：替换 db/db_vector.py、db/schema.py、db/db_impact.py、
  db/db_evolution.py、db/db_clone_detection.py、db/db_audit_chain.py 调用点。
- 20.1 登记（pyo3-callsite-inventory.md §7）：db_vector 2 exists、db_impact 1 exists、
  db_evolution 1 exists、db_clone_detection 1 exists 本步替换；db_audit_chain 2 missing
  （audit_compute_signature / audit_canonical_json，随 20.6 删除）按登记保留；
  db/schema.py 无 callwarden_core 调用（仅文本提及）。
- RPC 语义对齐（清单 §5，daemon RPC 均已存在）：生产路径已由
  semantic_search / find_similar_functions / cross_layer_impact /
  defect_correlation / detect_clones RPC 承载，本步只断开本地 callwarden_core
  引用，不改变 RPC 行为。

## 2. 代码变更

### db/db_vector.py（2 exists → Python/numpy 路径）

| 位置 | 变更 |
| ---- | ---- |
| 模块级 `import callwarden_core as _rust_core` try/except | 删除（原 36-40 行） |
| `_batch_cosine` | 删除 Rust 批量余弦分支（含 numpy 矩阵重建），保留 numpy 向量化路径与纯 Python 降级路径 |
| `_vector_topk_via_rust` | 整个方法删除（原 434-489 行） |
| `semantic_search` / `find_similar_functions` | 删除 `is_feature_rolled_back("rust_vector_topk")` 分支与 Rust 短路调用，直接走 `_batch_cosine` + 排序截断 |
| 模块 docstring / 方法 docstring | 更新为 20.3 语义（本地 callwarden_core 移除，生产走 RPC） |

### db/db_impact.py（1 exists → Python 路径）

| 位置 | 变更 |
| ---- | ---- |
| `cross_layer_impact` | 删除 `is_feature_rolled_back("rust_cross_layer_impact")` 分支与 `_cross_layer_impact_via_rust` 调用；db/api/config 三层正则提取统一走 Python 路径 |
| `_cross_layer_impact_via_rust` | 整个方法删除（原 726-777 行） |
| `_blast_radius_via_rust` / `rust_blast_radius` 检查 | 未改动：无 callwarden_core 引用；20.2 起 `_get_graph_store()` 恒定 None 使其自动走 SQL（死路径保留待 20.6 随 db/ 删除） |

### db/db_evolution.py（1 exists → Python 路径）

| 位置 | 变更 |
| ---- | ---- |
| `defect_correlation` | 删除 `is_feature_rolled_back("rust_defect_correlation")` 分支与 `_defect_correlation_via_rust` 调用，窗口切片/匹配/聚合走 Python 全路径 |
| `_defect_correlation_via_rust` | 整个方法删除（原 452-591 行，140 行） |

### db/db_clone_detection.py（1 exists + 2 个 Rust 专用辅助方法 → Python 路径）

| 位置 | 变更 |
| ---- | ---- |
| `_detect_clone_groups_via_rust` | 整个方法删除（原 298-350 行） |
| `_detect_clone_groups_core` | 删除 Rust 短路分支，MinHash/LSH/Jaccard/分组走 Python 全路径 |
| `_detect_clone_pairs_via_rust` | 整个方法删除（原 634-689 行，仅 Rust 路径使用） |
| `_persist_clone_pairs_result` | 整个方法删除（原 691-739 行，仅 Rust 路径使用） |
| `detect_clones` | 删除 Rust 短路分支（`_detect_clone_pairs_via_rust` + `_persist_clone_pairs_result` 调用） |
| 类 docstring | 更新为 20.3 语义 |
| 未使用导入检查 | `Tuple`/`Set`/`Optional`/`CLONE_TYPE_1..3`/`hashlib`/`time` 均仍被其余代码使用，无导入清理 |

### tests/test_clone_detection.py

- 删除 `test_detect_clones_uses_rust_groups_for_pair_contract`（原 179-207 行）：
  该测试仅通过 monkeypatch 已删除的 `_detect_clone_groups_via_rust` 验证 Rust
  pair 契约，目标方法已随 20.3 删除，保留将永久失败。
- 其余 11 项 Type-1/2/3/list/stats 测试全部通过（Python 路径语义不变）。

## 3. 验证

1. 编译：四个 db 文件 + 测试文件 `py_compile` 全部通过。
2. 残留引用检查：四个文件中 `import callwarden_core` / `from callwarden_core` /
   `callwarden_core.` 实际调用为 **0**（残余匹配仅为 docstring/注释中的 20.3 说明）。
3. 测试（`t203_pytest.txt`）：test_clone_detection + test_phase7_vector_embed +
   test_phase7_clone_groups + test_phase6_3_vector_topk_diff +
   test_phase6_2_detect_clones_core_diff + test_phase6_1_cross_layer_impact_diff +
   test_phase6_1_defect_correlation_diff + test_phase6_1_blast_radius_diff
   —— **135 passed, 1 failed**；唯一失败为
   `test_detect_clones_uses_rust_groups_for_pair_contract`（monkeypatch 已删除方法），
   已随本步删除该测试；删除后 test_clone_detection.py 单独重跑 **11 passed**。
   各 `*_diff` 双读对拍测试全部通过（Rust 路径缺失时按既有 skip 语义跳过）。

## 4. 边界与未决

- db_audit_chain.py 的 2 处 missing 调用点（audit_compute_signature @156、
  audit_canonical_json @208）按 20.1 登记保留，随 20.6 删除；
  20.6 验收时确认 audit_log.append / audit_verify_chain 链路完整。
- rollback_config 中 rust_vector_topk / rust_cross_layer_impact /
  rust_defect_correlation / rust_clone_detection 四个 feature 的 flag 从此对
  对应 db 文件不再产生分支效果（调用点已删除）；flag 本身存于 callwarden.db，本步未写。
- db_build.py 的 12 处 missing 调用点仍按 20.1 登记保留（D-INV-01/02/03 RPC 就位后另行处理）。
