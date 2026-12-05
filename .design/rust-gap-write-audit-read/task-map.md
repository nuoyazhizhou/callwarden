# task-map.md — GAP#3-rust 追溯与建单回执

- feature: rust-gap-write-audit-read
- R 阶段: R4
- 生成时间: 2026-12-02（蓝图远）
- 建单依据 HEAD: 0dbcd7e6ae5c906c3e195ec71209df27ec78e0a8

## 追溯链（唯一权威映射，他处只引用）

REQ-RUST-GAP3（本单登记，上游：主理人裁决 GAP#3-rust，缺陷登记 726d977，归属第三方 T-1795584884815-7777ebbc 域）
→ contract-r1-envelope.json（TC-T-1796201799946-e2c41a07，profile=code_change）
→ 卡片 C-1/C-2（contracts.md）
→ AC-1..4（ac-map.md）
→ task T-1796201799946-e2c41a07

## 建单回执（已回填，daemon 实测）

- task_id: T-1796201799946-e2c41a07（status=open / lifecycle=open / workflow=queued / next_action=claim_current_step）
- contract_id: TC-T-1796201799946-e2c41a07，revision 1
- contract hash: sha256:b1ebe0c911e36b9fa470fad101c5987aeb3a416d629c85ccb4047cd5503e27d4（envelope 原样入库，验收无改写）
- identity_policy: legacy_identity_v1
- workspace/instance: workspace_id=1，workspace_instance_id=4baea3ff12c2ea5c（daemon authority capture wc-4baea3ff12c2ea5c-4169369744）
- assignment_id: A-9b33f4608daa12f6a7ce6cab；binding tb-T-1796201799946-e2c41a07-4baea3ff12c2ea5c
- steps: 3（fix + test + test，全 pending，0/3）
- 建单时间: 2026-12-02 16:59:34

## steps 与批次（串行 S0→S1→S2，无并行放行）

| step | action | target_file | 目标 | 前提 |
|---|---|---|---|---|
| S0 | fix | rust_ext/src/daemon/query_compat_handlers.rs | 读臂 fail-soft（缺表→空集）+ 负向单测 | 无（open-01 实测定判别实现） |
| S1 | test | rust_ext/src/daemon/query_compat_handlers.rs | cargo 相关单测面全绿（新增+既有零回归+fs_handlers 治理表组） | S0 完成 |
| S2 | test | .design/rust-gap-write-audit-read/evidence/closure-evidence.md | 收口：daemon 重建+重启（运维前置，主理人放行）→ T2 全绿 + diff 触面对账 + 双 HEAD | S0、S1 完成 + daemon 部署窗口开启 |

- 文件所有权: S0/S1 均独占 query_compat_handlers.rs（串行，无相交）；S2 只写证据目录。
- blocked-by 仅为文本约定，批次强制依上表由派工方把控。

## 防重复核查

建单前 `task list --status open` 22 单，无涉及 query_write_audit_events / write_audit_events / query_compat_handlers 的在途单；`git status` 显示 query_compat_handlers.rs 无未提交改动，近期 log 无并行在途归属。
