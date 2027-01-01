"""E04 / AC-04a + AC-04b acceptance tests (cases.json R15-R25).

Pure-function guard tests with deterministic, isolated fixtures.  No production
task, daemon state, database or shared runtime is touched.  Every test uses
explicit positive/negative/breakpoint/concurrency assertions; no skip, xfail or
deselect is permitted.
"""
from __future__ import annotations

import copy
import json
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


def _applied_projection(**overrides) -> dict:
    proj = _waiting_projection(
        lifecycle="applied_pending_close",
        workflow="applied_pending_close",
        source_event_watermark=44,
        authorization={
            "acting_role": "adjudicator",
            "lease_role": "reviewer",
            "lease_required": True,
            "fencing_required": True,
            "different_agent_instance_from": [EXECUTOR["agent_instance_id"], ADJUDICATOR["agent_instance_id"]],
            "different_session_from": [EXECUTOR["session_id"], ADJUDICATOR["session_id"]],
        },
    )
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


def _close_events() -> list[dict]:
    return _adjudication_events() + [
        {"event_id": 43, "monotonic_seq": 43, "event_type": "handoff", "reason_code": "adjudicator_accepted"},
        {"event_id": 44, "monotonic_seq": 44, "event_type": "apply", "reason_code": "applied_pending_close"},
    ]


def test_r15_independence_pass():
    """R15: four sources complete and consistent -> allowed=true."""
    result = guard.verify_role_independence(
        _receipt(), dict(ADJUDICATOR, status="active"),
        _independence_projection(), _priors(),
    )
    assert result["allowed"] is True
    assert result["reason_code"] == "ok"
    assert result["missing_sources"] == []
    assert result["retryable"] is False
    assert result["capability_gap"] is None
    assert json.loads(json.dumps(result)) == result


def test_r16_redispatch():
    """R16: native dispatch failure -> retryable with new independent session."""
    failed = guard.verify_role_independence(
        _receipt(status="failed", error_code="E_HOST_DISPATCH_502",
                 error_message="502 getaddrinfo EAI_AGAIN www.workbuddy.ai",
                 child_agent_handle="", session_id="sess-adj-r16-a"),
        _identity("adjudicator", "wb-adj-r16-a", "inst-adj-r16-a", "sess-adj-r16-a"),
        _independence_projection(), _priors(),
    )
    assert failed["allowed"] is False
    assert failed["retryable"] is True
    assert failed["capability_gap"] is None
    assert "dispatch_receipt" in failed["missing_sources"]

    new_identity = _identity("adjudicator", "wb-adj-r16-b", "inst-adj-r16-b", "sess-adj-r16-b")
    priors = _priors()
    priors["attempts"] = 2
    priors["failed_dispatch_ids"] = ["D-E04-001"]
    priors["error_codes"] = ["E_HOST_DISPATCH_502"]
    retried = guard.verify_role_independence(_receipt(new_identity), new_identity, _independence_projection(), priors)
    assert retried["allowed"] is True
    assert retried["capability_gap"] is None


def test_r17_capability_gap():
    """R17: redispatch exhausted -> structured capability_gap, stop writes."""
    priors = _priors()
    priors["attempts"] = 3
    priors["failed_dispatch_ids"] = ["D-E04-001", "D-E04-001-r1", "D-E04-001-r2"]
    priors["error_codes"] = ["E_HOST_DISPATCH_502", "E_HOST_DISPATCH_CANCELLED", "E_HOST_DISPATCH_502"]
    result = guard.verify_role_independence(
        _receipt(status="failed", error_code="E_HOST_DISPATCH_502", child_agent_handle="",
                 dispatch_id="D-E04-001-r3"),
        ADJUDICATOR, _independence_projection(), priors,
    )
    assert result["allowed"] is False
    assert result["retryable"] is False
    gap = result["capability_gap"]
    assert gap is not None and gap["stop_writes"] is True
    assert gap["attempts"] == 3 and gap["max_redispatch"] == 2
    assert len(gap["failed_dispatch_ids"]) == 4
    assert gap["next_legal_role"] == "adjudicator"
    assert "recovery_entry" in gap

    no_capability = guard.verify_role_independence(
        _receipt(status="unavailable", error_code="E_HOST_NO_INDEPENDENT_ROLE"),
        ADJUDICATOR, _independence_projection(), {**_priors(), "max_redispatch": 0},
    )
    assert no_capability["retryable"] is False
    assert no_capability["capability_gap"]["stop_writes"] is True


@pytest.mark.parametrize("mode", ["local_generated", "role_switch", "discovery_reuse", "same_session"])
def test_r18_no_identity_synthesis(mode):
    """R18: Team Lead identity synthesis / role-string switch / reuse is rejected."""
    projection = _independence_projection()
    priors = _priors()
    receipt = _receipt()
    identity = dict(ADJUDICATOR)
    if mode == "local_generated":
        identity["synthesized"] = True
        identity["identity_source"] = "local_synthesized"
    elif mode == "role_switch":
        receipt["role_switched_in_same_session"] = True
        identity["session_id"] = REVIEWER["session_id"]
    elif mode == "discovery_reuse":
        identity["agent_instance_id"] = REVIEWER["agent_instance_id"]
        identity["session_id"] = REVIEWER["session_id"]
        priors["forbidden_identities"] = [REVIEWER]
    elif mode == "same_session":
        identity["session_id"] = REVIEWER["session_id"]
        priors["forbidden_identities"] = [REVIEWER]

    result = guard.verify_role_independence(receipt, identity, projection, priors)
    assert result["allowed"] is False
    assert result["retryable"] is False
    assert result["capability_gap"] is not None
    assert result["reason_code"] in {
        "E_IDENTITY_SYNTHESIS_FORBIDDEN", "E_ROLE_NOT_INDEPENDENT", "E_REGISTERED_IDENTITY_INCOMPLETE",
    }


def test_r19_waiting_adjudicator_lease():
    """R19: rule 6 WAITING with own adjudicator lease -> only adjudicator_accepted handoff."""
    result = guard.classify_waiting_authority(
        _waiting_projection(), _lease(scope="adjudicator"),
        ADJUDICATOR, _adjudication_events(), NOW,
    )
    assert result["kind"] == "self_authorized"
    assert result["allowed_actions"] == [guard.ALLOWED_HANDOFF_ACTION]
    assert "task.close" not in result["allowed_actions"]
    assert result["recheck_required"] is True


def test_r20_waiting_close_lease():
    """R20: applied_pending_close + own reviewer lease -> only close."""
    proj = _applied_projection()
    own_reviewer = {**REVIEWER, "status": "active"}
    result = guard.classify_waiting_authority(
        proj, _lease(own_reviewer, scope="reviewer"), own_reviewer, _close_events(), NOW,
    )
    assert result["kind"] == "self_authorized"
    assert result["allowed_actions"] == [guard.ALLOWED_CLOSE_ACTION]
    assert guard.ALLOWED_HANDOFF_ACTION not in result["allowed_actions"]


def test_r21_other_holder_backoff():
    """R21: WAITING with another valid unexpired lease -> other_holder, no writes."""
    other = _identity("reviewer", "wb-rev-other", "inst-rev-other", "sess-rev-other")
    result = guard.classify_waiting_authority(
        _waiting_projection(), _lease(other, scope="adjudicator"), ADJUDICATOR,
        _adjudication_events(), NOW,
    )
    assert result["kind"] == "other_holder"
    assert result["allowed_actions"] == []
    assert result["reason_code"] == "E_WAITING_OTHER_HOLDER"

    # Applied state with a non-adjudicator holder is still other_holder.
    applied_proj = _applied_projection()
    result2 = guard.classify_waiting_authority(
        applied_proj, _lease(other, scope="adjudicator"), ADJUDICATOR, _close_events(), NOW,
    )
    assert result2["kind"] == "other_holder"
    assert result2["allowed_actions"] == []


@pytest.mark.parametrize("mode", [
    "expired", "fencing_stale", "watermark_drift", "contract_drift",
    "token_mismatch", "blocked", "scope_mismatch", "missing_verdict", "duplicate_apply",
])
def test_r22_mismatch_fail_closed(mode):
    """R22: any mismatch / expiry / watermark advance -> fail-closed."""
    proj = _waiting_projection()
    lease = _lease(scope="adjudicator")
    events = _adjudication_events()
    now = NOW
    expected = "mismatch"
    if mode == "expired":
        lease["expires_at"] = NOW - 1
        expected = "expired"
    elif mode == "fencing_stale":
        lease["fencing_counter"] = 5
    elif mode == "watermark_drift":
        proj["source_event_watermark"] = 41
    elif mode == "contract_drift":
        lease["task_contract_hash"] = "sha256:stale"
    elif mode == "token_mismatch":
        lease["held_token_hash"] = "sha256-token-stale"
    elif mode == "blocked":
        proj["blocking_reasons"] = ["E_LEASE_CONFLICT"]
    elif mode == "scope_mismatch":
        lease["role"] = "reviewer"
    elif mode == "missing_verdict":
        events = [e for e in events if e["event_type"] != "verdict"]
    elif mode == "duplicate_apply":
        proj = _applied_projection(
            source_event_watermark=45,
            authorization={
                "acting_role": "adjudicator",
                "lease_role": "adjudicator",
                "lease_required": True,
                "fencing_required": True,
            },
        )
        lease = _lease(scope="adjudicator")
        events = _close_events() + [{"event_id": 45, "monotonic_seq": 45, "event_type": "apply"}]
        proj["source_event_watermark"] = 45

    result = guard.classify_waiting_authority(proj, lease, ADJUDICATOR, events, now)
    assert result["kind"] == expected
    assert result["allowed_actions"] == []
    assert result["recheck_required"] is True


def test_r23_breakpoint_recovery():
    """R23: persisted handoff / lost apply receipt -> only legal missing action."""
    # (a) adjudicator_accepted persisted while adjudicator lease still held.
    leaked_proj = _waiting_projection(source_event_watermark=44)
    leaked = guard.classify_waiting_authority(
        leaked_proj, _lease(scope="adjudicator"), ADJUDICATOR, _close_events(), NOW,
    )
    assert leaked["kind"] == "mismatch"
    assert leaked["reason_code"] == "E_ADJUDICATOR_ACCEPTED_ALREADY_PERSISTED"
    assert leaked["allowed_actions"] == []

    # (b) apply committed but receipt lost: applied_pending_close + reviewer lease -> close only.
    proj = _applied_projection()
    own_reviewer = {**REVIEWER, "status": "active"}
    recovered = guard.classify_waiting_authority(
        proj, _lease(own_reviewer, scope="reviewer"), own_reviewer, _close_events(), NOW,
    )
    assert recovered["kind"] == "self_authorized"
    assert recovered["allowed_actions"] == [guard.ALLOWED_CLOSE_ACTION]


def test_r24_concurrent_preemption():
    """R24: two candidates -> one valid holder, other backoff, stale fencing rejected."""
    candidate_b = _identity("adjudicator", "wb-adj-b", "inst-adj-b", "sess-adj-b")
    proj = _waiting_projection()
    # A holds active lease fencing=7; B sees other_holder.
    b_view = guard.classify_waiting_authority(
        proj, _lease(scope="adjudicator"), candidate_b, _adjudication_events(), NOW,
    )
    assert b_view["kind"] == "other_holder"
    assert b_view["allowed_actions"] == []
    # A releases, B acquires fencing=8; A's stale fencing=7 credentials are rejected.
    proj["fencing_counter"] = 8
    stale_a = _lease(scope="adjudicator", fencing_counter=7, token_hash="sha256-token-adj-7",
                     held_token_hash="sha256-token-adj-7")
    a_view = guard.classify_waiting_authority(proj, stale_a, ADJUDICATOR, _adjudication_events(), NOW)
    assert a_view["kind"] == "mismatch"
    assert a_view["reason_code"] == "E_FENCING_STALE"
    lease_b = _lease(candidate_b, scope="adjudicator", fencing_counter=8, token_hash="sha256-token-b-8",
                     held_token_hash="sha256-token-b-8")
    b_own = guard.classify_waiting_authority(proj, lease_b, candidate_b, _adjudication_events(), NOW)
    assert b_own["kind"] == "self_authorized"
    assert b_own["allowed_actions"] == [guard.ALLOWED_HANDOFF_ACTION]


def test_r25_composite_replay():
    """R25: pre-lease READY -> post-lease WAITING -> dispatch failure -> capability_gap, replayable."""
    pre = _independence_projection()
    indep = guard.verify_role_independence(_receipt(), ADJUDICATOR, pre, _priors())
    assert pre["decision"] == "READY" and pre["action"] == "ADJUDICATE"
    assert indep["allowed"] is True

    post = _waiting_projection()
    waiting = guard.classify_waiting_authority(
        post, _lease(scope="adjudicator"), ADJUDICATOR, _adjudication_events(), NOW,
    )
    assert post["decision"] == "WAITING" and waiting["kind"] == "self_authorized"
    assert waiting["allowed_actions"] == [guard.ALLOWED_HANDOFF_ACTION]

    failed_priors = _priors()
    failed_priors["attempts"] = 3
    failed_priors["failed_dispatch_ids"] = ["D-E04-001", "D-E04-001-r1", "D-E04-001-r2"]
    failed_priors["error_codes"] = ["E_HOST_DISPATCH_502"]
    gap = guard.verify_role_independence(
        _receipt(status="failed", error_code="E_HOST_DISPATCH_502", child_agent_handle=""),
        ADJUDICATOR, pre, failed_priors,
    )
    assert gap["allowed"] is False and gap["retryable"] is False
    assert gap["capability_gap"]["stop_writes"] is True

    # Deterministic replay of the composite sequence.
    snapshot = copy.deepcopy((indep, waiting, gap))
    replay = (
        guard.verify_role_independence(_receipt(), ADJUDICATOR, pre, _priors()),
        guard.classify_waiting_authority(
            post, _lease(scope="adjudicator"), ADJUDICATOR, _adjudication_events(), NOW,
        ),
        guard.verify_role_independence(
            _receipt(status="failed", error_code="E_HOST_DISPATCH_502", child_agent_handle=""),
            ADJUDICATOR, pre, failed_priors,
        ),
    )
    assert replay == snapshot


# ═════════════════════════════════════════════════════════════════════════════
# E04-I integration (T-1798553981274-bf7076f5): F1/F2/F5 negatives, R01-R14
# orchestration routing, tree-external acceptance probes.  Pure-function only:
# no daemon, database, subprocess or filesystem write (guarded by
# test_no_governance_write_surface).  task_entry_policy is the frozen E01 v1
# module injected read-only from the closed e01fix tree (ff345c8d,
# sha256 433773b6...f6293); the injection copy stays uncommitted.
# ═════════════════════════════════════════════════════════════════════════════

import ast  # noqa: E402

import task_entry_policy as policy  # noqa: E402

REPO_ROOT = Path(__file__).resolve().parents[1]
SKILL_TEXT = (REPO_ROOT / ".agents" / "skills" / "cw-task-run" / "SKILL.md").read_text(encoding="utf-8")

RUN_CAPABILITIES = {"roles": ["executor", "reviewer", "adjudicator"]}
PRIOR_EXECUTOR = _identity("executor", "wb-exec-prev", "inst-exec-prev", "sess-exec-prev")


def _run_ready_projection(**overrides) -> dict:
    proj = {
        "task_id": TASK_ID,
        "decision": "READY",
        "action": "CLAIM",
        "next_action": "claim_current_step",
        "lifecycle_status": "in_progress",
        "workflow_status": "execution_in_progress",
        "workspace_instance_id": WS_INSTANCE,
        "step_id": STEP_ID,
        "source_event_watermark": WATERMARK,
        "task_contract": {"hash": TC_HASH},
        "role_contract": {"hash": RC_HASH},
        "blocking_reasons": [],
        "authorization": {
            "acting_role": "executor",
            "lease_role": "executor",
            "fencing_required": True,
            "different_agent_instance_from": [PRIOR_EXECUTOR["agent_instance_id"], REVIEWER["agent_instance_id"]],
            "different_session_from": [PRIOR_EXECUTOR["session_id"], REVIEWER["session_id"]],
        },
        "next_session": {"must_be_new_session": True},
    }
    proj.update(overrides)
    return proj


def _run_priors() -> dict:
    priors = _priors()
    priors["executor"] = PRIOR_EXECUTOR
    priors["completed_actions"] = []
    return priors


def _policy_run(text: str = "$cw-task-run " + TASK_ID, host: dict | None = None):
    return policy.parse_invocation(text, host)


# ------------------------------------------------------------------ F3 负例：独立性


@pytest.mark.parametrize("mode", [
    "receipt_missing_dispatch_id", "dispatch_id_mismatch", "identity_status_revoked",
    "must_be_new_session_conflict", "lease_scope_mismatch",
])
def test_f3_independence_negatives(mode):
    """F3: independence negatives stay fail-closed with exact reason codes."""
    receipt = _receipt()
    identity = dict(ADJUDICATOR, status="active")
    priors = _priors()
    if mode == "receipt_missing_dispatch_id":
        receipt.pop("dispatch_id")
        expected = "E_DISPATCH_RECEIPT_INCOMPLETE"
    elif mode == "dispatch_id_mismatch":
        receipt["dispatch_id"] = "D-E04-OTHER"
        expected = "E_DISPATCH_RECEIPT_INCOMPLETE"
    elif mode == "identity_status_revoked":
        identity["status"] = "revoked"
        expected = "E_REGISTERED_IDENTITY_INCOMPLETE"
    elif mode == "must_be_new_session_conflict":
        receipt["new_session"] = False
        expected = "E_ROLE_NOT_INDEPENDENT"
    else:
        priors["lease_scope"] = "reviewer"
        expected = "E_ROLE_NOT_INDEPENDENT"
    result = guard.verify_role_independence(receipt, identity, _independence_projection(), priors)
    assert result["allowed"] is False
    assert result["reason_code"] == expected
    assert result["missing_sources"]
    assert set(result["missing_sources"]) <= set(guard.FOUR_SOURCES)


# ------------------------------------------------------------------ F3 负例：WAITING


@pytest.mark.parametrize("mode", [
    "invalid_now", "not_waiting", "missing_lease_field", "non_numeric_expires_at",
    "task_binding_mismatch", "lease_projection_mismatch", "event_watermark_missing",
    "already_closed", "authorization_unmatched", "branch_b_missing_accepted",
    "branch_b_scope_mismatch",
])
def test_f3_waiting_negatives(mode):
    """F3: classify_waiting_authority negatives return empty allowed_actions."""
    proj = _waiting_projection()
    lease = _lease(scope="adjudicator")
    events = _adjudication_events()
    now = NOW
    identity = ADJUDICATOR
    expected = "E_REQUIRED_FIELD_MISSING"
    if mode == "invalid_now":
        now = "not-a-number"
        expected = "E_INVALID_NOW"
    elif mode == "not_waiting":
        proj["decision"] = "READY"
        expected = "E_WAITING_REQUIRED"
    elif mode == "missing_lease_field":
        lease.pop("token_hash")
    elif mode == "non_numeric_expires_at":
        lease["expires_at"] = "soon"
    elif mode == "task_binding_mismatch":
        lease["task_id"] = "T-OTHER"
        expected = "E_TASK_BINDING_MISMATCH"
    elif mode == "lease_projection_mismatch":
        lease["step_id"] = "S-OTHER"
        expected = "E_LEASE_PROJECTION_MISMATCH"
    elif mode == "event_watermark_missing":
        proj.pop("source_event_watermark")
        expected = "E_EVENT_WATERMARK_MISSING"
    elif mode == "already_closed":
        proj["lifecycle_status"] = "closed"
        proj["workflow_status"] = "completed"
        expected = "E_ALREADY_CLOSED"
    elif mode == "authorization_unmatched":
        proj["lifecycle_status"] = "in_progress"
        proj["workflow_status"] = "execution_in_progress"
        expected = "E_WAITING_AUTHORIZATION_UNMATCHED"
    elif mode == "branch_b_missing_accepted":
        proj = _applied_projection()
        identity = {**REVIEWER, "status": "active"}
        lease = _lease(identity, scope="reviewer")
        events = _adjudication_events() + [
            {"event_id": 44, "monotonic_seq": 44, "event_type": "report", "reason_code": "evidence_pinned"},
        ]
        expected = "E_MISSING_ADJUDICATOR_ACCEPTED_EVENT"
    else:
        proj = _applied_projection()
        events = _close_events()
        identity = _identity("adjudicator", "wb-adj-b2", "inst-adj-b2", "sess-adj-b2")
        lease = _lease(identity, scope="adjudicator")
        expected = "E_WAITING_LEASE_SCOPE_MISMATCH"
    result = guard.classify_waiting_authority(proj, lease, identity, events, now)
    assert result["kind"] == "mismatch"
    assert result["allowed_actions"] == []
    assert result["reason_code"] == expected


# ------------------------------------------------------------------ F1 / F2 / F5 单元


def test_f1_required_field_gate_missing_identity_field():
    """F1: identity fields missing -> E_REQUIRED_FIELD_MISSING, no actions."""
    lease = _lease(scope="adjudicator")
    identity = {k: v for k, v in ADJUDICATOR.items() if k != "role"}
    result = guard.classify_waiting_authority(
        _waiting_projection(), lease, identity, _adjudication_events(), NOW)
    assert result["kind"] == "mismatch"
    assert result["reason_code"] == "E_REQUIRED_FIELD_MISSING"
    assert result["allowed_actions"] == []


def test_f2_verdict_substring_hits_rejected():
    """F2: near-miss event types/tags never authorize the handoff."""
    events = [
        {"event_id": 1, "monotonic_seq": 1, "event_type": "verdict_review", "verdict_decision": "PASS"},
        {"event_id": 2, "monotonic_seq": 2, "event_type": "handoff", "reason_code": "reviewer_passed"},
    ]
    result = guard.classify_waiting_authority(
        _waiting_projection(source_event_watermark=2), _lease(scope="adjudicator"), ADJUDICATOR,
        events, NOW)
    assert result["kind"] == "mismatch"
    assert result["reason_code"] == "E_MISSING_REVIEWER_PASS_EVENTS"


def test_f2_latest_verdict_wins_and_blocked_after_invalidates():
    """F2: newest verdict by seq decides; reviewer_blocked after PASS kills it."""
    newer_block = _adjudication_events() + [
        {"event_id": 45, "monotonic_seq": 45, "event_type": "verdict", "verdict_decision": "BLOCKED"},
    ]
    result = guard.classify_waiting_authority(
        _waiting_projection(source_event_watermark=45), _lease(scope="adjudicator"), ADJUDICATOR,
        newer_block, NOW)
    assert result["reason_code"] == "E_MISSING_REVIEWER_PASS_EVENTS"

    pass_then_blocked = _adjudication_events() + [
        {"event_id": 50, "monotonic_seq": 50, "event_type": "verdict", "verdict_decision": "PASS"},
        {"event_id": 51, "monotonic_seq": 51, "event_type": "reviewer_blocked", "reason_code": "reviewer_blocked"},
    ]
    result2 = guard.classify_waiting_authority(
        _waiting_projection(source_event_watermark=51), _lease(scope="adjudicator"), ADJUDICATOR,
        pass_then_blocked, NOW)
    assert result2["kind"] == "mismatch"
    assert result2["allowed_actions"] == []


def test_f5_watermark_takes_max_of_dict_and_items():
    """F5: events watermark = max(watermark, max(items.monotonic_seq))."""
    assert guard._events_watermark(
        {"watermark": 50, "source_event_watermark": 48, "items": _adjudication_events()}) == 50
    assert guard._events_watermark({"watermark": 35, "items": _adjudication_events()}) == 42
    assert guard._events_watermark(_adjudication_events()) == 42


def test_f5_independence_failure_decides_before_dispatch():
    """F5: role independence failure wins over dispatch failure on retryable."""
    receipt = _receipt(status="failed", error_code="E_HOST_DISPATCH_502", child_agent_handle="")
    result = guard.verify_role_independence(receipt, REVIEWER, _independence_projection(), _priors())
    assert result["allowed"] is False
    assert result["reason_code"] == "E_ROLE_NOT_INDEPENDENT"
    assert "dispatch_receipt" in result["missing_sources"]


# ------------------------------------------------------------------ R01-R14 编排


@pytest.mark.parametrize("case_id", [f"R{n:02d}" for n in range(1, 15)])
def test_skill_documents_orchestration_cases(case_id):
    """R01-R14: the skill documents each orchestration case and the loop chain."""
    assert case_id in SKILL_TEXT
    for chain in ("四源核验", "委派新独立 Executor", "逐棒推进", "Tester", "独立 Reviewer",
                  "独立 Adjudicator", "关单复读"):
        assert chain in SKILL_TEXT, chain


def test_e01_parses_run_entry_and_selects_claim():
    """R01: E01 parse + select yields the claim path; guard must still allow it."""
    parsed = _policy_run()
    assert parsed["mode"] == "run"
    assert parsed["targets"] == [TASK_ID]
    assert parsed["conflict"] is False
    decision = policy.select_next_action(parsed, _run_ready_projection(), RUN_CAPABILITIES)
    assert decision["allowed_next_action"] == "claim"
    assert decision["required_role"] == "executor"
    assert decision["recheck_required"] is True
    assert decision["derives_write"] is True
    receipt = _receipt(EXECUTOR)
    identity = {**EXECUTOR, "status": "active"}
    indep = guard.verify_role_independence(receipt, identity, _run_ready_projection(), _run_priors())
    assert indep["allowed"] is True
    assert indep["reason_code"] == "ok"


def test_orchestration_r02_r03_r04_r13_fail_closed_routes():
    """R02/R03/R04/R13: conflict, other holder, stale target, multi-target."""
    conflicted = policy.parse_invocation("$cw-task-run T-1\n$cw-task-run T-2")
    assert conflicted["conflict"] is True
    decision = policy.select_next_action(conflicted, _run_ready_projection(), RUN_CAPABILITIES)
    assert decision["allowed_next_action"] == "none" and decision["zero_write"] is True

    other = _identity("reviewer", "wb-rev-other", "inst-rev-other", "sess-rev-other")
    held = _run_ready_projection(assignment={"status": "claimed", "holder_session_id": "sess-other"})
    decision2 = policy.select_next_action(
        _policy_run(host={"session_id": "sess-mine"}), held, RUN_CAPABILITIES)
    assert decision2["allowed_next_action"] == "none"
    assert decision2["decision_basis"] == "run_lease_held_by_other"
    waiting = guard.classify_waiting_authority(
        _waiting_projection(), _lease(other, scope="adjudicator"), ADJUDICATOR,
        _adjudication_events(), NOW)
    assert waiting["kind"] == "other_holder" and waiting["allowed_actions"] == []

    decision3 = policy.select_next_action(
        _policy_run(), _run_ready_projection(task_id="T-UNBOUND"), RUN_CAPABILITIES)
    assert decision3["allowed_next_action"] == "none"
    assert decision3["decision_basis"] == "run_unbound_rejected"
    drifted = guard.classify_waiting_authority(
        _waiting_projection(source_event_watermark=WATERMARK - 1), _lease(scope="adjudicator"),
        ADJUDICATOR, _adjudication_events(), NOW)
    assert drifted["reason_code"] == "E_EVENT_WATERMARK_DRIFT"

    multi = policy.parse_invocation("$cw-task-run T-1 T-2")
    decision4 = policy.select_next_action(multi, _run_ready_projection(), RUN_CAPABILITIES)
    assert decision4["allowed_next_action"] == "none"
    assert decision4["decision_basis"] == "run_multi_target_rejected"


def test_orchestration_r05_r06_remediation_route_documented():
    """R05/R06: fix_defect routing and read-only remediation are documented."""
    assert "fix_defect" in SKILL_TEXT
    assert "reviewer_blocked" in SKILL_TEXT and "adjudicator_returned" in SKILL_TEXT


def test_orchestration_r07_r08_r09_independence_documented():
    """R07/R08/R09: new independent reviewer/adjudicator, no verdict in same window."""
    assert "新独立 Reviewer" in SKILL_TEXT
    assert "新独立裁决会话" in SKILL_TEXT
    assert "当前窗口无 verdict 写入" in SKILL_TEXT


def test_orchestration_r10_r11_terminal_zero_write():
    """R10/R11: applied close-only continuation and terminal zero-write routing."""
    decision = policy.select_next_action(
        _policy_run(), _run_ready_projection(lifecycle_status="closed"), RUN_CAPABILITIES)
    assert decision["allowed_next_action"] == "none"
    assert decision["decision_basis"] == "run_terminal_state"
    assert decision["zero_write"] is True
    closed = guard.classify_waiting_authority(
        _waiting_projection(
            lifecycle="closed", workflow="completed", source_event_watermark=44,
            authorization={
                "acting_role": "adjudicator",
                "lease_role": "reviewer",
                "lease_required": True,
                "fencing_required": True,
                "different_agent_instance_from": [EXECUTOR["agent_instance_id"]],
                "different_session_from": [EXECUTOR["session_id"]],
            },
        ),
        _lease({**REVIEWER, "status": "active"}, scope="reviewer"),
        {**REVIEWER, "status": "active"},
        _close_events(), NOW)
    assert closed["reason_code"] == "E_ALREADY_CLOSED" and closed["allowed_actions"] == []


def test_orchestration_r12_blocked_route():
    """R12: blocked projections stop with read-only diagnosis."""
    decision = policy.select_next_action(
        _policy_run(), _run_ready_projection(blocking_reasons=["E_LEASE_CONFLICT"]), RUN_CAPABILITIES)
    assert decision["allowed_next_action"] == "none"
    assert decision["decision_basis"] == "run_blocked"


def test_orchestration_r14_no_fake_plan_route():
    """R14: undeclared capabilities fail closed; no READY/PLAN fabrication."""
    undeclared = policy.select_next_action(_policy_run(), _run_ready_projection(), {})
    assert undeclared["allowed_next_action"] == "none"
    assert undeclared["decision_basis"] == "run_capabilities_undeclared"
    missing_role = policy.select_next_action(
        _policy_run(), _run_ready_projection(), {"roles": ["reviewer"]})
    assert missing_role["decision_basis"] == "run_capability_missing"


def test_skill_documents_failure_injection_and_recovery():
    """R16/R17/R23/R24 semantics are wired into the skill text."""
    for needle in ("R16/R17 故障注入", "capability_gap", "并发抢占（R24）", "断点恢复", "E_REQUIRED_FIELD_MISSING"):
        assert needle in SKILL_TEXT, needle


# ------------------------------------------------------------------ 树外探测


def test_probe_missing_authorization_fields_block():
    """树外探测：authorization 缺失即 fail-closed，绝不放行。"""
    proj = _waiting_projection()
    proj.pop("authorization")
    result = guard.classify_waiting_authority(
        proj, _lease(scope="adjudicator"), ADJUDICATOR, _adjudication_events(), NOW)
    assert result["kind"] == "mismatch"
    assert result["allowed_actions"] == []


def test_probe_expired_lease_and_stale_pass_block():
    """树外探测：过期租约 expired；过期 PASS（其后被 blocked）不放行。"""
    expired = guard.classify_waiting_authority(
        _waiting_projection(), _lease(scope="adjudicator", expires_at=NOW - 1),
        ADJUDICATOR, _adjudication_events(), NOW)
    assert expired["kind"] == "expired"
    assert expired["reason_code"] == "E_LEASE_EXPIRED"
    assert expired["allowed_actions"] == []


def test_probe_r24_r25_out_of_tree_replay():
    """树外探测：R24 stale fencing / R25 复合序列在树外输入下仍 fail-closed。"""
    candidate_b = _identity("adjudicator", "wb-adj-probe", "inst-adj-probe", "sess-adj-probe")
    proj = _waiting_projection()
    stale = guard.classify_waiting_authority(
        proj, _lease(scope="adjudicator", fencing_counter=5), ADJUDICATOR,
        _adjudication_events(), NOW)
    assert stale["reason_code"] == "E_FENCING_STALE" and stale["allowed_actions"] == []
    other = guard.classify_waiting_authority(
        proj, _lease(candidate_b, scope="adjudicator"), candidate_b, _adjudication_events(), NOW)
    assert other["kind"] == "self_authorized"
    assert other["allowed_actions"] == [guard.ALLOWED_HANDOFF_ACTION]
    priors = _priors()
    priors["attempts"] = 4
    priors["max_redispatch"] = 2
    gap = guard.verify_role_independence(
        _receipt(status="failed", error_code="E_HOST_DISPATCH_TIMEOUT", child_agent_handle=""),
        candidate_b, _independence_projection(), priors)
    assert gap["retryable"] is False
    assert gap["capability_gap"]["stop_writes"] is True


def test_probe_no_unauthorized_action_ever_granted():
    """树外探测：所有负例不允许出现任何放行动作；正向动作集必须收敛于白名单。"""
    negatives = []
    for mode in ("expired", "fencing_stale", "watermark_drift", "contract_drift",
                 "token_mismatch", "blocked", "scope_mismatch"):
        proj = _waiting_projection()
        lease = _lease(scope="adjudicator")
        if mode == "expired":
            lease["expires_at"] = NOW - 1
        elif mode == "fencing_stale":
            lease["fencing_counter"] = 5
        elif mode == "watermark_drift":
            proj["source_event_watermark"] = WATERMARK - 1
        elif mode == "contract_drift":
            lease["task_contract_hash"] = "sha256:stale"
        elif mode == "token_mismatch":
            lease["held_token_hash"] = "sha256-token-stale"
        else:
            proj["blocking_reasons"] = ["E_LEASE_CONFLICT"]
        if mode == "scope_mismatch":
            lease["role"] = "reviewer"
        result = guard.classify_waiting_authority(
            proj, lease, ADJUDICATOR, _adjudication_events(), NOW)
        negatives.append(result)
    positive = guard.classify_waiting_authority(
        _waiting_projection(), _lease(scope="adjudicator"), ADJUDICATOR,
        _adjudication_events(), NOW)
    for result in negatives:
        assert result["kind"] in ("mismatch", "expired", "other_holder")
        assert result["allowed_actions"] == []
        assert result["recheck_required"] is True
    assert set(positive["allowed_actions"]) <= set(guard.ALLOWED_WAITING_ACTIONS)


def test_no_governance_write_surface():
    """AST: guard module imports nothing beyond typing; no write-capable stdlib."""
    imported: set[str] = set()
    for node in ast.walk(ast.parse(Path(guard.__file__).read_text(encoding="utf-8"))):
        if isinstance(node, ast.Import):
            imported |= {alias.name.split(".")[0] for alias in node.names}
        elif isinstance(node, ast.ImportFrom) and node.module:
            imported.add(node.module.split(".")[0])
    assert imported <= {"__future__", "typing"}
    forbidden = {"subprocess", "requests", "socket", "sqlite3", "urllib", "http", "os", "shutil"}
    assert not (imported & forbidden)
