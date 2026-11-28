# T10-01 Adjudication Governance Evidence — step#1 whitelist deviation (R3 backfill)

- task_id: T-1795847624350-48202e98
- step_id: S-1795847624369-494d519c (step#1, action=fix)
- recorded_by: callwarden-alm-adjudicator-t10fix / inst-adjud-t10fix-01 / sess-adjud-t10fix-01 / role=adjudicator / model=glm-5.3-flash
- recorded_at: 2026-11-29 (adjudication of verdict V-13b0bcca0027f93b455851be = PASS)

## Deviation statement (R3)

1. daemon step#1 冻结口径：`target_file=workspace.rs`、`target_symbol=validate_owned_path_any`
   （原 tester 诊断方向：tempdir 生命周期 × validate_owned_path_any / workspace.register 竞态）。
2. executor 复现实验否定原诊断后，经主理人批准将 scope 修订至
   `rust_ext/src/daemon/dispatch.rs` 的 `task_db_fingerprint_from_env`（1.6GB 整体读入改为流式哈希）。
   daemon step#1 的 `result` 字段仅记 "report submitted"，未内嵌偏差说明——本文件即该偏差的治理留痕补账。
3. 实际落地 commit：`a592e29`（分支 run/t10fix-s1-48202e98，基线 f676f0f，
   `fix(dispatch): task_db_fingerprint_from_env 改流式哈希消除 1.6GB 整体读入 (T-1795847624350-48202e98 step#1)`）。
4. 独立 Reviewer 提交 verdict V-13b0bcca0027f93b455851be（blind_first_pass，overall=pass）时
   已核实该白名单偏差并评估为不构成 BLOCKED（见 verdict findings，R1-R4 均为 advisory）。
5. 本补账由 Adjudicator 在 apply/close 前追加，完成偏差留痕闭环；
   偏差链可追溯：tester 定位报告（step#0）→ 对照实验 → 主理人 scope 批准 → commit a592e29
   → reviewer verdict → 本治理证据。

## 关联证据

- step#2 验证 manifest：docs/evidence/t10-step2-verification-manifest.md
  （sha256 58baed7fb6c2dec237232beff6558140929ae1c6d35cd11eb0bf58a5afbd6424）
- 权威 snapshot：20a422e1300666c8
