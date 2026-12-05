# Supersede 证据 manifest：T-1796181694505-0d118fe8 → T-1796184267022-0300b0fc

## 替代原因（reason_code: governance_supersede）

原任务 T-1796181694505-0d118fe8（baseline_backup verify_integrity FTS5 只读校验误判修复，
S0 检查点 F-1 整改）创建时以独立任务落库，未绑定 EPIC T-1796108999469-6b442af4。用户随后
明确要求将 S0 检查点 Planner 修订产出的两个修复任务绑定到该 EPIC。

daemon 无 reparent RPC（task.create 仅支持创建时绑定 parent），唯一合规路径为：
带 `--parent-id T-1796108999469-6b442af4` 重建任务（governed create，显式 workspace 配对
workspace_id=1 / workspace_instance_id=4baea3ff12c2ea5c + identity_policy=legacy_identity_v1 +
非空 role_contracts），再以 `task.supersede` 声明替代关系。

## 替代关系

| 项 | 旧任务（superseded） | 新任务（superseding） |
| --- | --- | --- |
| 任务 ID | T-1796181694505-0d118fe8 | T-1796184267022-0300b0fc |
| parent | 无（独立任务） | T-1796108999469-6b442af4（EPIC） |
| 标题 | baseline_backup verify_integrity FTS5 只读校验误判修复（S0 检查点 F-1 整改） | 同左 |
| steps | implement rust_ext/src/daemon/migration/baseline_backup.rs；test rust_ext/tests/baseline_backup.rs | 完全一致 |
| role_contracts | executor/reviewer/adjudicator（executor 白名单限 baseline_backup.rs 与其测试文件） | 完全一致 |
| 状态 | open（未领取、无任何实现/证据/verdict 写入） | open |

## 完整性声明

- 旧任务自创建（2026-12-02）后未被任何角色领取或写入，无丢失工作量。
- 新任务 desc/steps/role_contracts 与旧任务逐字一致，仅追加 parent 绑定与替代溯源说明。
- 执行身份：adjudicator-adr-s1 / adjudicator-adr-s1-inst1 / adjudicator-adr-s1-20261202 /
  DeepSeek-V4.1-Flash，role=adjudicator（task.supersede P0-H 唯一允许角色），持有旧任务
  reviewer 作用域租约。
