"""v62 人工关口 daemon round-trip（T-1795466678317-5f23dbcc step#2 S-e，设计 §7）。

全链路走隔离 daemon HTTP RPC（conftest.isolated_http_daemon，不触碰生产 daemon）：
- 创建含 manual_gate 步骤的任务 → claim（步骤 waiting_approval、任务 waiting、
  node_type/gate_prompt/expect 乐观锁期望值随行）
- gate_approve（带 expect）→ 步骤 done、任务 waiting→in_progress、
  gate_result JSON 落盘；后续步骤可继续领取
- expect 篡改 → E_GATE_STATE_MISMATCH（乐观锁并发拒绝）
- gate_reject 打回 → 关口回 pending、rework_count++/feedback、
  gate.rejected 事件留痕；再次 claim 重新进入 waiting_approval

打回到上游 implement 步骤的完整场景（report + snapshot authority 前置）
由单测覆盖（task_collab_tests_gate.rs / test_db_task_model.py）。
"""
from __future__ import annotations

import pytest

# A′ 标准三角色 legacy 合同（与 tests/acceptance/domains/governance/
# governance_harness.py:APRIME_ROLE_CONTRACTS 同源；daemon 不建默认模板，
# 缺合同任务无法 claim）。
ROLE_CONTRACTS = [
    {
        "role": "executor",
        "skill_id": "none",
        "skill_version": "",
        "prompt_template_id": "cw.aprime.executor.startup.v1",
        "prompt_hash": "59A459F7786097C671D48FBEEC6E361C12D7A95BDEC4E3722169D68D5D6A73F6",
        "allowed_paths": "task-card scoped paths only",
        "forbidden_paths": "task.apply; task.close; task.supersede; out-of-scope production/schema changes",
        "commands": "task.next_action; task.claim; task.report; task.handoff",
        "acceptance_checks": "one tool/CLI link; tests; evidence manifest/hash; executor_ready_for_review",
        "required_evidence": "implementation plan; test output; negative test; daemon round-trip evidence",
        "handoff_to": "reviewer",
        "independence": "required",
    },
    {
        "role": "reviewer",
        "skill_id": "none",
        "skill_version": "",
        "prompt_template_id": "cw.aprime.reviewer.startup.v1",
        "prompt_hash": "6415033D8F134392DE16FCA130BFB762CB6C70D9F466C770EC18A20FC4CE139E",
        "allowed_paths": "read-only review evidence and structured review handoff",
        "forbidden_paths": "production edits; task.apply; task.close; task.supersede",
        "commands": "task.next_action; task.contract.get; task.handoff",
        "acceptance_checks": "independent verification of scope, diff, tests, evidence, gate and matrix condition",
        "required_evidence": "review record; findings or reviewer_pass evidence manifest/hash",
        "handoff_to": "adjudicator",
        "independence": "required",
    },
    {
        "role": "adjudicator",
        "skill_id": "none",
        "skill_version": "",
        "prompt_template_id": "cw.aprime.adjudicator.startup.v1",
        "prompt_hash": "42A5F1DEFA81008B009058C1BAF5D1A14B3EF4521E291B7B55C19BB473A77C3E",
        "allowed_paths": "final review and protected task finalization within daemon authority",
        "forbidden_paths": "production edits; local SQLite fallback; status forgery",
        "commands": "task.next_action; task.apply; task.close; task.handoff; task.supersede when separately authorized",
        "acceptance_checks": "ACCEPT requires valid reviewer lease/fencing then apply, close and next_action=COMPLETE",
        "required_evidence": "final review; lease/fencing provenance; apply/close/COMPLETE verification",
        "handoff_to": "complete",
        "independence": "required",
    },
]

IDENT = {
    "agent_id": "gate-rt-agent",
    "session_id": "gate-rt-session",
    "model_id": "gate-rt-model",
    "role": "executor",
    "agent_instance_id": "gate-rt-inst",
}


def _register_executor(client) -> None:
    """claim 前置：未注册 agent 禁领（agent_id 走顶层扁平参数）。"""
    client.call("agent.register", {
        "agent_id": IDENT["agent_id"],
        "agent_name": IDENT["agent_id"],
        "capabilities": [],
        "identity": IDENT,
    })


def _contract_claim(client, task_id: str, role: str = "executor") -> dict:
    res = client.call("task.contract_get", {"task_id": task_id, "role": role})
    for c in (res.get("contracts") or []):
        if c.get("role") == role and c.get("skill_id"):
            return {
                "skill_id": c["skill_id"],
                "skill_version": c.get("skill_version", ""),
                "prompt_hash": c.get("prompt_hash", ""),
            }
    return {}


def _create_task(client, ws, task_id: str, steps: list) -> dict:
    return client.call("task.create", {
        "task_id": task_id,
        "title": "v62 gate roundtrip",
        "description": "",
        "steps": steps,
        "creator": "agent",
        "role_contracts": ROLE_CONTRACTS,
        "identity_policy": "legacy_identity_v1",
        "workspace_id": ws["workspace_id"],
        "workspace_instance_id": ws["workspace_instance_id"],
    })


def _claim(client, task_id: str) -> dict:
    return client.call("task.claim", {
        "task_id": task_id,
        "identity": IDENT,
        "agent_session_id": IDENT["session_id"],
        "contract_claim": _contract_claim(client, task_id),
    })


def test_gate_roundtrip_claim_approve_continue(isolated_http_daemon, qa_workspace):
    """claim 领取即暂停 → gate_approve 放行 → 后续步骤继续领取。"""
    client = isolated_http_daemon["client"]
    ws = qa_workspace
    _register_executor(client)

    task_id = "T-GATE-RT-APPROVE"
    _create_task(client, ws, task_id, [
        {"action": "human_approve", "node_type": "manual_gate",
         "gate_prompt": "确认发布范围", "max_reworks": 2},
        {"action": "implement", "target_file": "docs/after-gate.md"},
    ])

    # claim：manual_gate 领取即暂停（waiting_approval + 任务 waiting + expect）
    claim = _claim(client, task_id)
    assert claim["step_status"] == "waiting_approval", claim
    assert claim["node_type"] == "manual_gate"
    assert claim["gate_prompt"] == "确认发布范围"
    assert claim["status"] == "waiting"
    expect = claim["expect"]
    assert expect["status"] == "waiting_approval"
    assert expect["attempt"] == 0
    assert expect["rework_count"] == 0

    # 乐观锁：expect 篡改 → E_GATE_STATE_MISMATCH
    bad_expect = dict(expect)
    bad_expect["attempt"] = 5
    with pytest.raises(Exception) as ei:
        client.call("task.gate_approve", {
            "task_id": task_id, "step_id": claim["step_id"],
            "note": "should fail", "expect": bad_expect, "identity": IDENT,
        })
    assert "E_GATE_STATE_MISMATCH" in str(ei.value)

    # gate_approve：done + 任务回 in_progress + gate_result JSON
    ok = client.call("task.gate_approve", {
        "task_id": task_id, "step_id": claim["step_id"],
        "note": "approved in roundtrip", "expect": expect,
        "identity": IDENT, "snapshot_id": "snap-gate-rt-approve",
    })
    assert ok["step_status"] == "done", ok
    assert ok["task_status"] == "in_progress", ok
    assert ok["gate_result"]["decision"] == "approve"
    assert ok["gate_result"]["snapshot_id"] == "snap-gate-rt-approve"

    # 后续步骤可继续领取（普通路径零改动；普通 claim 响应不带 node_type 键）
    claim2 = _claim(client, task_id)
    assert claim2["step_status"] == "in_progress", claim2
    assert claim2.get("node_type") != "manual_gate"


def test_gate_roundtrip_reject_rework_and_relay(isolated_http_daemon, qa_workspace):
    """gate_reject 打回：关口回 pending、rework_count++/feedback、事件留痕，
    再次 claim 重新进入 waiting_approval。"""
    client = isolated_http_daemon["client"]
    ws = qa_workspace
    _register_executor(client)

    task_id = "T-GATE-RT-REJECT"
    _create_task(client, ws, task_id, [
        {"action": "human_approve", "node_type": "manual_gate",
         "gate_prompt": "确认", "max_reworks": 3},
        {"action": "implement", "target_file": "docs/after-gate.md"},
    ])

    claim = _claim(client, task_id)
    assert claim["step_status"] == "waiting_approval"
    gate_step_id = claim["step_id"]
    expect = claim["expect"]

    # 打回目标 = 关口自身（打回到上游 implement 的完整场景由单测覆盖）：
    # 关口回 pending、目标 rework_count++（响应键 target_rework_count，与
    # Python task_gate_reject 返回结构一致；feedback 落库由单测覆盖）
    rej = client.call("task.gate_reject", {
        "task_id": task_id, "step_id": gate_step_id,
        "target_step_id": gate_step_id,
        "reason": "evidence incomplete", "expect": expect,
        "identity": IDENT,
    })
    assert rej["step_status"] == "pending", rej
    assert rej["target_rework_count"] == 1, rej
    assert gate_step_id in (rej.get("reset_step_ids") or []), rej
    assert rej["task_status"] == "in_progress", rej

    # 重新 claim：关口再次进入 waiting_approval，expect.rework_count 递增
    claim2 = _claim(client, task_id)
    assert claim2["step_id"] == gate_step_id
    assert claim2["step_status"] == "waiting_approval"
    assert claim2["expect"]["rework_count"] == 1
    assert claim2["expect"]["attempt"] == 0

    # 打回留痕：gate.rejected 事件存在
    events = client.call("task.events", {"task_id": task_id})
    reasons = [e.get("reason_code") for e in (events.get("events") or [])] \
        if isinstance(events, dict) else []
    assert "gate.rejected" in reasons, reasons
