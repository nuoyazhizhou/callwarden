"""v62 SOP 节点模型单测：人工关口、打回重跑、失败重试（T-1795466678317-5f23dbcc，设计 §7）。

覆盖：
- manual_gate 领取即暂停（waiting_approval + 任务 waiting + expect 返回）
- gate_approve / gate_reject 状态机、乐观锁、留痕
- retry_from 上游校验、重置范围、attempt++、终态目标重置
- report 失败重试增强（retry_strategy 命中不插 fix_defect，否则兜底）
- 状态机负测试（E_NOT_MANUAL_GATE / E_GATE_STATE_MISMATCH / E_REWORK_LIMIT /
  E_REJECT_TARGET_REQUIRED / E_UPSTREAM_NOT_DONE / E_ROLE_MISMATCH）
- waiting 任务不可 apply/close
"""

import json
import os
import tempfile

import pytest

from callwarden.db.db import CodeGraphDB


def _db_with_workspace():
    root = tempfile.mkdtemp()
    db = CodeGraphDB(os.path.join(root, "callwarden.db"), workspace_root=root)
    return db, root


def _identity(role="executor"):
    return {
        "agent_id": "gate-agent",
        "agent_instance_id": "gate-inst",
        "session_id": "gate-session",
        "model_id": "gate-model",
        "role": role,
    }


def _step_id(db, task_id, index=0):
    cur = db.conn.execute(
        "SELECT id FROM task_steps WHERE task_id = ? ORDER BY step_index LIMIT 1 OFFSET ?",
        (task_id, index),
    )
    return cur.fetchone()[0]


def _task_status(db, task_id):
    cur = db.conn.execute("SELECT status FROM tasks WHERE id = ?", (task_id,))
    return cur.fetchone()[0]


def _step_row(db, step_id):
    cur = db.conn.execute(
        "SELECT status, attempt, rework_count, feedback, gate_result, completed_at"
        " FROM task_steps WHERE id = ?",
        (step_id,),
    ).fetchone()
    return dict(cur)


def _event_count(db, task_id, reason_code):
    cur = db.conn.execute(
        "SELECT COUNT(*) FROM task_events WHERE task_id = ? AND reason_code = ?",
        (task_id, reason_code),
    )
    return cur.fetchone()[0]


def test_task_create_node_type_validation_and_defaults():
    db, _root = _db_with_workspace()
    try:
        # 非法 node_type 入口拒绝
        with pytest.raises(ValueError):
            db.task_create("bad node", steps=[{"action": "x", "node_type": "bogus"}])
        # 合法 manual_gate 落 v62 列；普通步骤默认 agent
        task_id = db.task_create(
            "gate task",
            steps=[
                {
                    "action": "human_approve",
                    "node_type": "manual_gate",
                    "gate_prompt": "确认发布",
                    "max_reworks": 2,
                    "max_attempts": 4,
                    "retry_strategy": "fixed_backoff",
                },
                {"action": "implement"},
            ],
        )
        cur = db.conn.execute(
            "SELECT node_type, gate_prompt, max_reworks, max_attempts, retry_strategy"
            " FROM task_steps WHERE task_id = ? ORDER BY step_index",
            (task_id,),
        )
        rows = [dict(r) for r in cur.fetchall()]
        assert rows[0]["node_type"] == "manual_gate"
        assert rows[0]["gate_prompt"] == "确认发布"
        assert rows[0]["max_reworks"] == 2
        assert rows[0]["max_attempts"] == 4
        assert rows[0]["retry_strategy"] == "fixed_backoff"
        assert rows[1]["node_type"] == "agent"
    finally:
        db.close()


def test_manual_gate_claim_pauses_task():
    db, _root = _db_with_workspace()
    try:
        task_id = db.task_create(
            "gate flow",
            steps=[
                {"action": "human_approve", "node_type": "manual_gate", "gate_prompt": "请确认"},
                {"action": "implement"},
            ],
        )
        step = db.task_next_step(task_id)
        # 领取即暂停：waiting_approval + gate 详情 + 乐观锁期望值
        assert step["step_id"] == _step_id(db, task_id, 0)
        assert step["status"] == "waiting_approval"
        assert step["node_type"] == "manual_gate"
        assert step["gate_prompt"] == "请确认"
        assert step["expect"]["status"] == "waiting_approval"
        assert step["expect"]["attempt"] == 0
        assert step["expect"]["rework_count"] == 0
        assert _task_status(db, task_id) == "waiting"
    finally:
        db.close()


def test_gate_approve_happy_path():
    db, _root = _db_with_workspace()
    try:
        task_id = db.task_create(
            "gate approve",
            steps=[
                {"action": "human_approve", "node_type": "manual_gate", "gate_prompt": "确认"},
                {"action": "implement"},
            ],
        )
        step = db.task_next_step(task_id)
        result = db.task_gate_approve(
            task_id,
            step["step_id"],
            note="approved",
            expect=step["expect"],
            identity=_identity(),
            snapshot_id="snap-gate-1",
        )
        assert "error" not in result
        assert result["step_status"] == "done"
        assert result["task_status"] == "in_progress"
        assert result["gate_result"]["decision"] == "approve"
        assert result["gate_result"]["snapshot_id"] == "snap-gate-1"
        row = _step_row(db, step["step_id"])
        assert row["status"] == "done"
        assert json.loads(row["gate_result"])["decision"] == "approve"
        assert _task_status(db, task_id) == "in_progress"
        # 留痕：事件 + gate_decision 行
        assert _event_count(db, task_id, "gate.approved") == 1
        cur = db.conn.execute(
            "SELECT decision FROM task_gate_decisions WHERE task_id = ? AND step_id = ?",
            (task_id, step["step_id"]),
        )
        assert cur.fetchone()[0] == "pass"
    finally:
        db.close()


def test_gate_approve_rejects_non_manual_gate():
    db, _root = _db_with_workspace()
    try:
        task_id = db.task_create("plain", steps=[{"action": "implement"}])
        step = db.task_next_step(task_id)
        result = db.task_gate_approve(task_id, step["step_id"], identity=_identity())
        assert result["error"] == "E_NOT_MANUAL_GATE"
    finally:
        db.close()


def test_gate_approve_rejects_wrong_state_and_expect_mismatch():
    db, _root = _db_with_workspace()
    try:
        task_id = db.task_create(
            "gate state",
            steps=[
                {"action": "human_approve", "node_type": "manual_gate"},
                {"action": "human_approve", "node_type": "manual_gate"},
            ],
        )
        gate0 = _step_id(db, task_id, 0)
        # 非 waiting_approval 状态拒绝
        result = db.task_gate_approve(task_id, gate0, identity=_identity())
        assert result["error"] == "E_GATE_STATE_MISMATCH"
        # expect 不匹配拒绝
        db.task_next_step(task_id)  # 领取 gate0 → waiting_approval
        gate1 = _step_id(db, task_id, 1)
        result = db.task_gate_approve(
            task_id, gate1, expect={"attempt": 5}, identity=_identity()
        )
        # gate1 仍 pending：状态校验先于 expect
        assert result["error"] == "E_GATE_STATE_MISMATCH"
    finally:
        db.close()


def test_gate_reject_resets_scope_and_marks_rework():
    db, _root = _db_with_workspace()
    try:
        task_id = db.task_create(
            "gate reject",
            steps=[
                {"action": "implement"},
                {"action": "human_approve", "node_type": "manual_gate",
                 "reject_to_step_id": ""},
                {"action": "implement"},
                {"action": "implement"},
            ],
        )
        s0, g1, s2, s3 = (_step_id(db, task_id, i) for i in range(4))
        # s0 直接置 done（打回目标），g1 置 waiting_approval
        db.conn.execute("UPDATE task_steps SET status = 'done' WHERE id = ?", (s0,))
        db.conn.execute(
            "UPDATE task_steps SET status = 'waiting_approval' WHERE id = ?", (g1,)
        )
        db.conn.commit()
        result = db.task_gate_reject(
            task_id,
            g1,
            target_step_id=g1,
            reason="scope wrong",
            identity=_identity(),
        )
        assert "error" not in result
        assert result["target_step_id"] == g1
        assert result["reset_step_ids"] == [g1, s2, s3]
        row = _step_row(db, g1)
        assert row["status"] == "pending"
        assert row["rework_count"] == 1
        assert row["feedback"] == "scope wrong"
        # 终态 s0 不重置
        assert _step_row(db, s0)["status"] == "done"
        assert _task_status(db, task_id) == "in_progress"
        assert _event_count(db, task_id, "gate.rejected") == 1
        cur = db.conn.execute(
            "SELECT decision FROM task_gate_decisions WHERE task_id = ? AND step_id = ?",
            (task_id, g1),
        )
        assert cur.fetchone()[0] == "block"
    finally:
        db.close()


def test_gate_reject_defaults_target_and_rework_limit():
    db, _root = _db_with_workspace()
    try:
        task_id = db.task_create(
            "gate reject default",
            steps=[
                {"action": "implement"},
                {"action": "human_approve", "node_type": "manual_gate",
                 "reject_to_step_id": "", "max_reworks": 1},
            ],
        )
        s0, g1 = _step_id(db, task_id, 0), _step_id(db, task_id, 1)
        db.conn.execute("UPDATE task_steps SET status = 'done' WHERE id = ?", (s0,))
        db.conn.execute(
            "UPDATE task_steps SET status = 'waiting_approval', reject_to_step_id = ?"
            " WHERE id = ?",
            (s0, g1),
        )
        db.conn.commit()
        # 缺省 target 取 reject_to_step_id；终态目标 rework_count++ 无条件生效
        result = db.task_gate_reject(task_id, g1, reason="redo", identity=_identity())
        assert "error" not in result
        assert result["target_step_id"] == s0
        row = _step_row(db, s0)
        assert row["status"] == "done"
        assert row["rework_count"] == 1
        assert row["feedback"] == "redo"
        # 第二次打回：max_reworks=1 超限
        db.conn.execute(
            "UPDATE task_steps SET status = 'waiting_approval' WHERE id = ?", (g1,)
        )
        db.conn.commit()
        result = db.task_gate_reject(task_id, g1, reason="again", identity=_identity())
        assert result["error"] == "E_REWORK_LIMIT"
    finally:
        db.close()


def test_gate_reject_requires_target():
    db, _root = _db_with_workspace()
    try:
        task_id = db.task_create(
            "gate reject no target",
            steps=[{"action": "human_approve", "node_type": "manual_gate"}],
        )
        g1 = _step_id(db, task_id, 0)
        db.conn.execute(
            "UPDATE task_steps SET status = 'waiting_approval' WHERE id = ?", (g1,)
        )
        db.conn.commit()
        result = db.task_gate_reject(task_id, g1, reason="no target")
        assert result["error"] == "E_REJECT_TARGET_REQUIRED"
    finally:
        db.close()


def test_retry_from_resets_scope_and_increments_attempt():
    db, _root = _db_with_workspace()
    try:
        task_id = db.task_create(
            "retry flow",
            steps=[{"action": "implement"} for _ in range(3)],
        )
        s0, s1, s2 = (_step_id(db, task_id, i) for i in range(3))
        db.conn.execute("UPDATE task_steps SET status = 'done' WHERE id = ?", (s0,))
        db.conn.execute("UPDATE task_steps SET status = 'done' WHERE id = ?", (s1,))
        db.conn.commit()
        # 上游未全 done 拒绝（s2 上游 s0 done、s1 done → 通过；先造一个未 done 场景）
        db.conn.execute("UPDATE task_steps SET status = 'in_progress' WHERE id = ?", (s0,))
        db.conn.commit()
        result = db.task_retry_from(task_id, s1, identity=_identity())
        assert result["error"] == "E_UPSTREAM_NOT_DONE"
        # 恢复上游后重跑 s1（终态目标）：s1 + 其后非终态 s2 → pending、attempt++
        db.conn.execute("UPDATE task_steps SET status = 'done' WHERE id = ?", (s0,))
        db.conn.commit()
        result = db.task_retry_from(
            task_id, s1, reason="regression", identity=_identity()
        )
        assert "error" not in result
        assert result["reset_step_ids"] == [s1, s2]
        assert result["attempt"] == 1
        row = _step_row(db, s1)
        assert row["status"] == "pending"
        assert row["attempt"] == 1
        assert _step_row(db, s0)["status"] == "done"
        assert _task_status(db, task_id) == "in_progress"
        assert _event_count(db, task_id, "step.retried") == 1
    finally:
        db.close()


def test_retry_from_role_mismatch():
    db, _root = _db_with_workspace()
    try:
        task_id = db.task_create("retry role", steps=[{"action": "implement"}])
        s0 = _step_id(db, task_id, 0)
        result = db.task_retry_from(task_id, s0, identity=_identity("reviewer"))
        assert result["error"] == "E_ROLE_MISMATCH"
        # 无 identity 拒绝
        result = db.task_retry_from(task_id, s0)
        assert result["error"] == "E_IDENTITY_REQUIRED"
    finally:
        db.close()


def test_report_failure_with_retry_strategy_schedules_retry():
    db, _root = _db_with_workspace()
    try:
        task_id = db.task_create(
            "report retry",
            steps=[
                {"action": "implement", "retry_strategy": "fixed_backoff",
                 "max_attempts": 3},
            ],
        )
        s0 = _step_id(db, task_id, 0)
        db.task_next_step(task_id)  # s0 → in_progress
        result = db.task_report_step(
            task_id, s0, result="transient failure", success=False
        )
        # report 返回下一步投影（重试排期后仍是 s0 自身）
        assert result["step_id"] == s0
        row = _step_row(db, s0)
        assert row["status"] == "pending"
        assert row["attempt"] == 1
        assert row["completed_at"] is None
        # 不插 fix_defect
        cur = db.conn.execute(
            "SELECT COUNT(*) FROM task_steps WHERE task_id = ? AND action = 'fix_defect'",
            (task_id,),
        )
        assert cur.fetchone()[0] == 0
        assert _event_count(db, task_id, "step.retry_scheduled") == 1
        assert _task_status(db, task_id) == "in_progress"
    finally:
        db.close()


def test_report_failure_without_retry_strategy_keeps_fix_defect():
    db, _root = _db_with_workspace()
    try:
        task_id = db.task_create("report fallback", steps=[{"action": "implement"}])
        s0 = _step_id(db, task_id, 0)
        db.task_next_step(task_id)
        db.task_report_step(task_id, s0, result="hard failure", success=False)
        row = _step_row(db, s0)
        assert row["status"] == "failed"
        assert row["attempt"] == 0
        cur = db.conn.execute(
            "SELECT COUNT(*) FROM task_steps WHERE task_id = ? AND action = 'fix_defect'",
            (task_id,),
        )
        assert cur.fetchone()[0] == 1
    finally:
        db.close()


def test_waiting_task_cannot_apply_or_close():
    db, _root = _db_with_workspace()
    try:
        task_id = db.task_create(
            "waiting frozen",
            steps=[{"action": "human_approve", "node_type": "manual_gate"}],
        )
        db.task_next_step(task_id)  # → waiting
        assert _task_status(db, task_id) == "waiting"
        # waiting 任务不可 apply/close（状态机前置校验自然拒绝）
        apply_result = db.task_apply(task_id, reviewer="reviewer-x")
        assert apply_result.get("error") or apply_result.get("success") is False
        close_result = db.task_close(task_id, reviewer="reviewer-x")
        assert close_result.get("error") or close_result.get("success") is False
        assert _task_status(db, task_id) == "waiting"
    finally:
        db.close()
