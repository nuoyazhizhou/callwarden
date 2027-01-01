"""E04-TX (AC-E04-TX.1): fail-closed R26-R29 tests for the merged E04-G guard.

Standalone acceptance module.  It carries the four FIX-only parametrised
negatives -- ``test_r26_independence_required_fields_fail_closed``,
``test_r27_waiting_required_fields_fail_closed``,
``test_r28_self_holder_and_token_hash_required``,
``test_r29_fencing_always_checked`` -- with their complete parameter lists,
fixtures and positive controls, so ``tests/test_task_entry_run.py`` (70 nodes)
and ``tests/test_role_prompt_skill.py`` (20 nodes) stay untouched and this
module never depends on the E04-FIX worktree
(``ea6f5992466bca5e34e48673b7a5b0ed924c6b19``).  Node count: 55
(R26 6 + R27 34 + R28 8 + R29 7).

Source of every function/parameter: E04-FIX ``ea6f5992``
``tests/test_task_entry_run.py`` lines 485-672 (append-only block "E04-FIX
required-field fail-closed negative cases").  The fixtures below are the
minimal verbatim subset those four functions depend on
(``_applied_projection`` / ``_close_events`` are unused by R26-R29 and are
therefore not duplicated here).

Target guard: E04-G merged ``scripts/task_entry_run_guard.py``
(sha256 ``6ee56b2982235f60c66eff16e05bce7366c061d011e0b95ba2702a31db8a2bcb``,
candidate baseline ``ee5a8e44434340e34c4c79de141973bb11365692``).

Frozen error-code compatibility (.design/parallel-closeout-20261230/
test-plan.md §3):
  - a missing ``projection.source_event_watermark`` keeps E04-I's dedicated
    ``E_EVENT_WATERMARK_MISSING`` and still reports
    ``missing_fields == ["projection.source_event_watermark"]``;
  - every other required field uses E04-FIX's ``E_REQUIRED_FIELD_MISSING``
    with the exact missing path and ``recheck_required=True``.
Both versions must reject the illegal action; no assertion below accepts a
broad "any error code" set.  The one-to-one old -> new parameter, assertion
and result mapping is registered in
``evidence/E04-TX/20261230-r1/13_reconciliation.json``.

Pure-function guard tests with deterministic, isolated fixtures.  No
production task, daemon state, database, subprocess or governance write is
touched and the module does not import ``task_entry_policy`` (no E01
dependency).  Every negative case asserts a rejection, never an exception.
"""
from __future__ import annotations

import copy
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))

import task_entry_run_guard as guard  # noqa: E402

NOW = 1_800_000_000.0
TASK_ID = "T-1798445324920-93d6c0dc"
WS_INSTANCE = "4baea3ff12c2ea5c"
TC_HASH = "sha256:task-contract-e04"
RC_HASH = "sha256:role-contract-e04"
STEP_ID = "S-e04-0001"
WATERMARK = 42

EXECUTOR = {
    "agent_id": "wb-exec-e04",
    "agent_instance_id": "inst-exec-e04",
    "session_id": "sess-exec-e04",
    "model_id": "tencent-hunyuan-hy",
    "role": "executor",
}
REVIEWER = {
    "agent_id": "wb-rev-e04",
    "agent_instance_id": "inst-rev-e04",
    "session_id": "sess-rev-e04",
    "model_id": "tencent-hunyuan-hy",
    "role": "reviewer",
}
ADJUDICATOR = {
    "agent_id": "wb-adj-e04",
    "agent_instance_id": "inst-adj-e04",
    "session_id": "sess-adj-e04",
    "model_id": "tencent-hunyuan-hy",
    "role": "adjudicator",
}


def _identity(role: str, agent_id: str, instance: str, session: str) -> dict:
    return {
        "agent_id": agent_id,
        "agent_instance_id": instance,
        "session_id": session,
        "model_id": "tencent-hunyuan-hy",
        "role": role,
        "status": "active",
    }


def _priors() -> dict:
    return {
        "executor": EXECUTOR,
        "reviewer": REVIEWER,
        "team_lead": {
            "agent_id": "team-lead",
            "agent_instance_id": "inst-team-lead",
            "session_id": "sess-team-lead",
        },
        "dispatch_id": "D-E04-001",
        "attempts": 1,
        "max_redispatch": 2,
        "failed_dispatch_ids": [],
        "error_codes": [],
        "completed_actions": ["task.report"],
    }


def _receipt(identity: dict | None = None, **overrides) -> dict:
    ident = identity or ADJUDICATOR
    receipt = {
        "host_session_type": "native-subagent",
        "host_session_handle": "host-handle-" + ident["session_id"],
        "new_session": True,
        "cross_task_isolated": True,
        "dispatch_id": "D-E04-001",
        "created_at": NOW - 10,
        "status": "spawned",
        "child_agent_handle": "child-" + ident["agent_instance_id"],
        "session_id": ident["session_id"],
        "registered_identity": {k: ident[k] for k in guard.REQUIRED_IDENTITY_FIELDS},
    }
    receipt.update(overrides)
    return receipt


def _independence_projection(**overrides) -> dict:
    proj = {
        "task_id": TASK_ID,
        "decision": "READY",
        "action": "ADJUDICATE",
        "next_role": "adjudicator",
        "authorization": {
            "acting_role": "adjudicator",
            "lease_role": "adjudicator",
            "fencing_required": True,
            "different_agent_instance_from": [EXECUTOR["agent_instance_id"], REVIEWER["agent_instance_id"]],
            "different_session_from": [EXECUTOR["session_id"], REVIEWER["session_id"]],
        },
        "next_session": {"must_be_new_session": True},
    }
    proj.update(overrides)
    return proj


def _waiting_projection(lifecycle="review", workflow="adjudication_pending", **overrides) -> dict:
    proj = {
        "task_id": TASK_ID,
        "decision": "WAITING",
        "action": "WAIT",
        "next_action": "wait_for_current_lease",
        "lifecycle_status": lifecycle,
        "workflow_status": workflow,
        "workspace_instance_id": WS_INSTANCE,
        "step_id": STEP_ID,
        "source_event_watermark": WATERMARK,
        "task_contract": {"hash": TC_HASH},
        "role_contract": {"hash": RC_HASH},
        "blocking_reasons": [],
        "blocking_conditions": [],
        "fencing_counter": 7,
        "authorization": {
            "acting_role": "adjudicator",
            "lease_role": "adjudicator",
            "lease_required": True,
            "fencing_required": True,
            "different_agent_instance_from": [EXECUTOR["agent_instance_id"], REVIEWER["agent_instance_id"]],
            "different_session_from": [EXECUTOR["session_id"], REVIEWER["session_id"]],
        },
    }
    proj.update(overrides)
    return proj


def _lease(identity: dict | None = None, scope: str = "adjudicator", **overrides) -> dict:
    ident = identity or ADJUDICATOR
    lease = {
        "lease_id": "L-e04-0007",
        "task_id": TASK_ID,
        "role": scope,
        "agent_id": ident["agent_id"],
        "agent_instance_id": ident["agent_instance_id"],
        "session_id": ident["session_id"],
        "model_id": ident["model_id"],
        "fencing_counter": 7,
        "expires_at": NOW + 1800,
        "status": "active",
        "token_hash": "sha256-token-adj-7",
        "held_token_hash": "sha256-token-adj-7",
        "workspace_instance_id": WS_INSTANCE,
        "step_id": STEP_ID,
        "task_contract_hash": TC_HASH,
        "role_contract_hash": RC_HASH,
    }
    lease.update(overrides)
    return lease


def _adjudication_events() -> list[dict]:
    return [
        {"event_id": 39, "monotonic_seq": 39, "event_type": "verdict", "verdict_decision": "PASS"},
        {"event_id": 40, "monotonic_seq": 40, "event_type": "handoff", "reason_code": "reviewer_pass"},
        {"event_id": 42, "monotonic_seq": 42, "event_type": "report", "reason_code": "evidence_pinned"},
    ]


# ---------------------------------------------------------------------------
# R26-R29 fail-closed negative cases (55 parameters, provenance: E04-FIX
# ea6f5992 tests/test_task_entry_run.py lines 477-672).  Every negative case
# asserts a rejection, never an exception: an implementation that raises fails
# these tests on purpose.
# ---------------------------------------------------------------------------


def _delete_path(case: dict, path: str) -> dict:
    """Deep-copy ``case`` and delete the dotted ``path`` (fail-closed probe helper).

    ``events.watermark`` drops every ``monotonic_seq`` so no integer watermark
    can be resolved; every other path walks the nested dict and removes one key.
    """
    clone = copy.deepcopy(case)
    parts = path.split(".")
    if parts[0] == "events":
        for item in clone["events"]:
            item.pop("monotonic_seq", None)
        return clone
    node = clone[parts[0]]
    for part in parts[1:-1]:
        node = node[part]
    node.pop(parts[-1], None)
    return clone


def _waiting_case() -> dict:
    """Valid WAITING case bundle (projection / lease / identity / events)."""
    return {
        "projection": _waiting_projection(),
        "lease": _lease(scope="adjudicator"),
        "identity": copy.deepcopy(ADJUDICATOR),
        "events": _adjudication_events(),
    }


@pytest.mark.parametrize("delete_path,expected_missing", [
    ("projection.authorization.lease_role", "authorization.lease_role"),
    ("projection.authorization.fencing_required", "authorization.fencing_required"),
    ("projection.authorization.acting_role", "authorization.acting_role"),
    ("projection.authorization.different_agent_instance_from", "authorization.different_agent_instance_from"),
    ("projection.authorization.different_session_from", "authorization.different_session_from"),
    ("projection.next_session.must_be_new_session", "next_session.must_be_new_session"),
])
def test_r26_independence_required_fields_fail_closed(delete_path, expected_missing):
    """R26 (6 params, FIX original unchanged): verify 必查字段缺失即 fail-closed。

    ``_independence_projection`` 逐项删除 authorization / next_session 必查字段，
    必须得到 allowed=False、E_REQUIRED_FIELD_MISSING、missing_sources 只枚举四源、
    retryable=False 与带 stop_writes / missing_fields 的 capability_gap。
    正控（未删除字段）必须 allowed=True / reason_code=ok，证明拒绝由删除导致。
    E04-G 合并守卫对 6 个参数的错误码与 E04-FIX 完全一致，无映射冲突。
    """
    control = guard.verify_role_independence(
        _receipt(), ADJUDICATOR, _independence_projection(), _priors(),
    )
    assert control["allowed"] is True and control["reason_code"] == "ok"

    case = _delete_path({"projection": _independence_projection()}, delete_path)
    result = guard.verify_role_independence(_receipt(), ADJUDICATOR, case["projection"], _priors())
    assert result["allowed"] is False
    assert result["reason_code"] == "E_REQUIRED_FIELD_MISSING"
    assert result["missing_sources"] == ["role_independence"]
    assert result["retryable"] is False
    gap = result["capability_gap"]
    assert gap is not None and gap["stop_writes"] is True
    assert gap["missing_fields"] == [expected_missing]


@pytest.mark.parametrize("delete_path,expected_reason,expected_missing", [
    ("projection.task_id", "E_REQUIRED_FIELD_MISSING", "projection.task_id"),
    ("projection.workspace_instance_id", "E_REQUIRED_FIELD_MISSING", "projection.workspace_instance_id"),
    ("projection.step_id", "E_REQUIRED_FIELD_MISSING", "projection.step_id"),
    ("projection.lifecycle_status", "E_REQUIRED_FIELD_MISSING", "projection.lifecycle_status"),
    ("projection.workflow_status", "E_REQUIRED_FIELD_MISSING", "projection.workflow_status"),
    # test-plan.md §3: E04-I's dedicated watermark error is preserved and now
    # carries the exact missing path; the other 33 fields use FIX's code.
    ("projection.source_event_watermark", "E_EVENT_WATERMARK_MISSING", "projection.source_event_watermark"),
    ("projection.task_contract.hash", "E_REQUIRED_FIELD_MISSING", "projection.task_contract.hash"),
    ("projection.role_contract.hash", "E_REQUIRED_FIELD_MISSING", "projection.role_contract.hash"),
    ("projection.blocking_reasons", "E_REQUIRED_FIELD_MISSING", "projection.blocking_reasons"),
    ("projection.authorization.acting_role", "E_REQUIRED_FIELD_MISSING", "authorization.acting_role"),
    ("projection.authorization.lease_role", "E_REQUIRED_FIELD_MISSING", "authorization.lease_role"),
    ("projection.authorization.lease_required", "E_REQUIRED_FIELD_MISSING", "authorization.lease_required"),
    ("projection.authorization.fencing_required", "E_REQUIRED_FIELD_MISSING", "authorization.fencing_required"),
    ("lease.lease_id", "E_REQUIRED_FIELD_MISSING", "lease.lease_id"),
    ("lease.task_id", "E_REQUIRED_FIELD_MISSING", "lease.task_id"),
    ("lease.role", "E_REQUIRED_FIELD_MISSING", "lease.role"),
    ("lease.agent_id", "E_REQUIRED_FIELD_MISSING", "lease.agent_id"),
    ("lease.agent_instance_id", "E_REQUIRED_FIELD_MISSING", "lease.agent_instance_id"),
    ("lease.session_id", "E_REQUIRED_FIELD_MISSING", "lease.session_id"),
    ("lease.status", "E_REQUIRED_FIELD_MISSING", "lease.status"),
    ("lease.token_hash", "E_REQUIRED_FIELD_MISSING", "lease.token_hash"),
    ("lease.held_token_hash", "E_REQUIRED_FIELD_MISSING", "lease.held_token_hash"),
    ("lease.workspace_instance_id", "E_REQUIRED_FIELD_MISSING", "lease.workspace_instance_id"),
    ("lease.step_id", "E_REQUIRED_FIELD_MISSING", "lease.step_id"),
    ("lease.task_contract_hash", "E_REQUIRED_FIELD_MISSING", "lease.task_contract_hash"),
    ("lease.role_contract_hash", "E_REQUIRED_FIELD_MISSING", "lease.role_contract_hash"),
    ("lease.fencing_counter", "E_REQUIRED_FIELD_MISSING", "lease.fencing_counter"),
    ("lease.expires_at", "E_REQUIRED_FIELD_MISSING", "lease.expires_at"),
    ("identity.agent_id", "E_REQUIRED_FIELD_MISSING", "identity.agent_id"),
    ("identity.agent_instance_id", "E_REQUIRED_FIELD_MISSING", "identity.agent_instance_id"),
    ("identity.session_id", "E_REQUIRED_FIELD_MISSING", "identity.session_id"),
    ("identity.model_id", "E_REQUIRED_FIELD_MISSING", "identity.model_id"),
    ("identity.role", "E_REQUIRED_FIELD_MISSING", "identity.role"),
    ("events.watermark", "E_REQUIRED_FIELD_MISSING", "events.watermark"),
])
def test_r27_waiting_required_fields_fail_closed(delete_path, expected_reason, expected_missing):
    """R27 (34 params): classify 必查字段逐项删除均 fail-closed，缺字段清单精确。

    覆盖 projection / authorization / lease_record / identity / events 水位全部
    必查字段；未删除任何字段的正控必须仍为 self_authorized（证明拒绝由删除导致）。
    E04-G 合并守卫按 test-plan.md §3 映射：仅 projection.source_event_watermark
    保留 E_EVENT_WATERMARK_MISSING（并补 missing_fields），其余 33 个参数为
    E_REQUIRED_FIELD_MISSING；两者都要求 kind=mismatch、allowed_actions=[]、
    recheck_required=True 与精确 missing_fields。
    """
    control = _waiting_case()
    ctrl = guard.classify_waiting_authority(
        control["projection"], control["lease"], control["identity"], control["events"], NOW,
    )
    assert ctrl["kind"] == "self_authorized"
    assert ctrl["allowed_actions"] == [guard.ALLOWED_HANDOFF_ACTION]
    assert ctrl["missing_fields"] == []

    case = _delete_path(_waiting_case(), delete_path)
    result = guard.classify_waiting_authority(
        case["projection"], case["lease"], case["identity"], case["events"], NOW,
    )
    assert result["kind"] == "mismatch"
    assert result["allowed_actions"] == []
    assert result["recheck_required"] is True
    assert result["reason_code"] == expected_reason
    assert result["missing_fields"] == [expected_missing]


@pytest.mark.parametrize("case_name,delete_path,expected_reason,expected_missing", [
    ("identity_role_missing", "identity.role", "E_REQUIRED_FIELD_MISSING", ["identity.role"]),
    ("identity_model_id_missing", "identity.model_id", "E_REQUIRED_FIELD_MISSING", ["identity.model_id"]),
    ("token_hash_missing", "lease.token_hash", "E_REQUIRED_FIELD_MISSING", ["lease.token_hash"]),
    ("held_token_hash_missing", "lease.held_token_hash", "E_REQUIRED_FIELD_MISSING", ["lease.held_token_hash"]),
    ("lease_agent_id_missing", "lease.agent_id", "E_REQUIRED_FIELD_MISSING", ["lease.agent_id"]),
    ("lease_agent_instance_id_missing", "lease.agent_instance_id", "E_REQUIRED_FIELD_MISSING", ["lease.agent_instance_id"]),
    ("lease_session_id_missing", "lease.session_id", "E_REQUIRED_FIELD_MISSING", ["lease.session_id"]),
    ("token_hash_unequal", "", "E_TOKEN_HASH_MISMATCH", []),
])
def test_r28_self_holder_and_token_hash_required(case_name, delete_path, expected_reason, expected_missing):
    """R28 (8 params, FIX: identity + lease 必查行)：self_holder 五字段与双向 token hash。

    identity 缺 role/model_id 或租约缺 holder 字段时不得退化成 other_holder，
    更不得 self_authorized；token_hash 与 held_token_hash 必须双方存在且相等。
    正控（未删除、哈希一致的完整 WAITING 用例）保持 self_authorized，证明拒绝
    由缺失或错配导致。E04-G 合并守卫对这 8 个参数的错误码与 E04-FIX 完全一致。
    """
    control = _waiting_case()
    ctrl = guard.classify_waiting_authority(
        control["projection"], control["lease"], control["identity"], control["events"], NOW,
    )
    assert ctrl["kind"] == "self_authorized"
    assert ctrl["allowed_actions"] == [guard.ALLOWED_HANDOFF_ACTION]
    assert ctrl["missing_fields"] == []

    case = _waiting_case()
    if delete_path:
        case = _delete_path(case, delete_path)
    else:
        case["lease"]["held_token_hash"] = "sha256-token-stale"
    result = guard.classify_waiting_authority(
        case["projection"], case["lease"], case["identity"], case["events"], NOW,
    )
    assert result["kind"] == "mismatch"
    assert result["allowed_actions"] == []
    assert result["recheck_required"] is True
    assert result["reason_code"] == expected_reason
    assert result["missing_fields"] == expected_missing


@pytest.mark.parametrize("case_name,fencing_required,fencing_counter,expected_kind,expected_reason", [
    ("fencing_required_missing", None, 7, "mismatch", "E_REQUIRED_FIELD_MISSING"),
    ("fencing_counter_zero_flag_false", False, 0, "mismatch", "E_REQUIRED_FIELD_MISSING"),
    ("fencing_counter_negative_flag_false", False, -1, "mismatch", "E_REQUIRED_FIELD_MISSING"),
    ("fencing_counter_bool_flag_false", False, True, "mismatch", "E_REQUIRED_FIELD_MISSING"),
    ("fencing_counter_missing_flag_false", False, "MISSING", "mismatch", "E_REQUIRED_FIELD_MISSING"),
    ("fencing_stale_flag_false", False, 5, "mismatch", "E_FENCING_STALE"),
    ("fencing_consistent_flag_false", False, 7, "self_authorized", "E_WAITING_SELF_AUTHORIZED_HANDOFF"),
])
def test_r29_fencing_always_checked(case_name, fencing_required, fencing_counter, expected_kind, expected_reason):
    """R29 (7 params, FIX original unchanged)：fencing 去条件化，标志为 False 也不放宽。

    删除 fencing_required → 必查门拒绝；非正 / 缺失 / bool / 落后 → mismatch；
    仅当 fencing 合法且与 projection.fencing_counter 一致时才走原分支判定
    （self_authorized 正控，allowed_actions 收敛于唯一 handoff 动作）。
    E04-G 合并守卫对这 7 个参数的错误码与 E04-FIX 完全一致。
    """
    proj = _waiting_projection()
    lease = _lease(scope="adjudicator")
    if fencing_required is None:
        proj["authorization"].pop("fencing_required", None)
    else:
        proj["authorization"]["fencing_required"] = fencing_required
    if fencing_counter == "MISSING":
        lease.pop("fencing_counter", None)
    else:
        lease["fencing_counter"] = fencing_counter

    result = guard.classify_waiting_authority(proj, lease, ADJUDICATOR, _adjudication_events(), NOW)
    assert result["kind"] == expected_kind
    assert result["reason_code"] == expected_reason
    assert result["recheck_required"] is True
    if expected_kind == "self_authorized":
        assert result["allowed_actions"] == [guard.ALLOWED_HANDOFF_ACTION]
        assert result["missing_fields"] == []
    else:
        assert result["allowed_actions"] == []
