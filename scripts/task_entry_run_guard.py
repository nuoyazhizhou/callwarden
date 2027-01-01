"""E04 / AC-04a + AC-04b pure-function authority guards for $cw-task-run.

This module is intentionally side-effect free: it never calls the daemon,
acquires or releases leases, mutates files, derives identities, or signs any
permission.  Callers must pass freshly read daemon projections, lease records,
registered identities and persisted events; a ``self_authorized`` decision is
still subject to a live daemon recheck immediately before the protected write.

Contracts:
  - .design/task-entrypoints-v1/contracts.md E04.1 (real role independence)
  - .design/task-entrypoints-v1/contracts.md E04.2 (WAITING + own lease)
  - .design/task-entrypoints-v1/cases.json R15-R25

Origin: A8 execution exposed two failure modes:
  1. native expert dispatch returned 502 / was cancelled and Team Lead must not
     synthesize agent_instance_id / session_id / role strings to impersonate an
     independent Reviewer or Adjudicator;
  2. daemon ``next_action`` rule 6 projects WAITING while the current legal
     holder owns a valid lease (adjudicator scope before adjudicator_accepted,
     reviewer scope after apply), so WAITING is neither a universal stop nor a
     writable state.

E04-G reconciliation (E04-I + E04-FIX): the FIX fail-closed required-field
gates are merged into both guards without weakening any E04-I F1/F2/F5 check.
A missing or wrongly typed required field returns ``E_REQUIRED_FIELD_MISSING``
(or ``E_EVENT_WATERMARK_MISSING`` for ``projection.source_event_watermark``)
with an exact ``missing_fields`` path list and ``allowed_actions=[]`` /
``allowed=False``; it is never a skipped comparison.  Signatures, ``__all__``,
success semantics and the cw-task-run skill are unchanged.
"""
from __future__ import annotations

from typing import Any, Iterable

REQUIRED_IDENTITY_FIELDS = ("agent_id", "agent_instance_id", "session_id", "model_id", "role")
FOUR_SOURCES = ("host_session", "dispatch_receipt", "registered_identity", "role_independence")
SOURCE_HOST_SESSION, SOURCE_DISPATCH_RECEIPT, SOURCE_REGISTERED_IDENTITY, SOURCE_ROLE_INDEPENDENCE = FOUR_SOURCES
PRIOR_ROLE_KEYS = ("executor", "reviewer", "adjudicator", "team_lead")
REQUIRED_LEASE_FIELDS = (
    "lease_id",
    "task_id",
    "workspace_instance_id",
    "step_id",
    "task_contract_hash",
    "role_contract_hash",
    "token_hash",
    "held_token_hash",
    "expires_at",
    "status",
    "role",
    "agent_id",
    "agent_instance_id",
    "session_id",
    "model_id",
)

VERDICT_EVENT_TYPES = frozenset({"verdict", "verdict_submit"})
APPLY_EVENT_TYPES = frozenset({"apply", "task.apply"})
BLOCKED_EVENT_TYPES = frozenset({"reviewer_blocked", "adjudicator_returned"})
BLOCKED_EVENT_TAGS = frozenset({"reviewer_blocked", "adjudicator_returned"})

# ---------------------------------------------------------------------------
# Required-field tables (E04-FIX fail-closed, merged into E04-I by E04-G).
#
# Source: .design/e04-failclosed-remediation-20261229/contracts.md CARD-1
# 必查字段表; upstream .design/task-entrypoints-v1/contracts.md E04.1 四源联合
# 核验（缺一即 fail-closed）and E04.2 必查字段表.  A required field that is
# absent or of the wrong type is a failure, never a skipped comparison.
# ---------------------------------------------------------------------------

# verify_role_independence · projection.authorization (E04.1 身份与动作行 +
# 角色独立性行；E04.2 身份与动作).  ``lease_role`` is NOT required to equal
# ``acting_role``: daemon render always maps adjudicator->reviewer and
# executor->implementer.  ``lease_required`` is deliberately NOT a verify
# requirement (E04.1 four-source table does not list it).
AUTH_REQUIRED_TEXT_FIELDS = ("acting_role", "lease_role")
AUTH_REQUIRED_BOOL_FIELDS = ("fencing_required",)
AUTH_REQUIRED_LIST_FIELDS = ("different_agent_instance_from", "different_session_from")
# verify_role_independence · projection.next_session (E04.1 角色独立性行).
NEXT_SESSION_REQUIRED_BOOL_FIELDS = ("must_be_new_session",)

# classify_waiting_authority · projection (E04.2 任务与绑定 / 实际生命周期).
# ``source_event_watermark`` is deliberately absent here: E04-I's dedicated
# E_EVENT_WATERMARK_MISSING is preserved (with missing_fields attached).
PROJECTION_REQUIRED_TEXT_FIELDS = (
    "task_id",
    "workspace_instance_id",
    "step_id",
    "lifecycle_status",
    "workflow_status",
)
PROJECTION_REQUIRED_CONTRACT_BLOCKS = ("task_contract", "role_contract")
# classify_waiting_authority · projection.authorization (E04.2 身份与动作 +
# 判定 2 fencing).  Only "key exists and is bool" is required: daemon emits
# false whenever decision != READY, so the truth value must not be required.
WAITING_AUTH_REQUIRED_BOOL_FIELDS = ("lease_required", "fencing_required")
# classify_waiting_authority · lease_record (E04.2 租约维度).
LEASE_REQUIRED_TEXT_FIELDS = (
    "lease_id",
    "task_id",
    "role",
    "agent_id",
    "agent_instance_id",
    "session_id",
    "status",
    "token_hash",
    "held_token_hash",
    "workspace_instance_id",
    "step_id",
    "task_contract_hash",
    "role_contract_hash",
)

ALLOWED_HANDOFF_ACTION = "task.handoff(outcome=adjudicator_accepted)"
ALLOWED_CLOSE_ACTION = "task.close"
ALLOWED_WAITING_ACTIONS = frozenset({ALLOWED_HANDOFF_ACTION, ALLOWED_CLOSE_ACTION})

DISPATCH_OK_STATUSES = frozenset({"spawned", "active", "ok", "dispatched", "running"})
DISPATCH_FAILURE_STATUSES = frozenset({"failed", "cancelled", "unavailable", "timeout", "error"})
TRANSIENT_ERROR_CODES = frozenset({
    "E_HOST_DISPATCH_502",
    "E_HOST_DISPATCH_CANCELLED",
    "E_HOST_DISPATCH_TIMEOUT",
    "E_HOST_DISPATCH_UNAVAILABLE",
    "E_HOST_DISPATCH_NO_HANDLE",
    "E_GATEWAY_502",
    "getaddrinfo EAI_AGAIN",
})
SYNTHESIS_SOURCES = frozenset({
    "local_synthesized",
    "team_lead_generated",
    "role_string_switch",
    "identity_discovery_reuse",
    "client_generated",
})


def _as_dict(value: Any) -> dict[str, Any]:
    return value if isinstance(value, dict) else {}


def _as_list(value: Any) -> list[Any]:
    if isinstance(value, list):
        return value
    if isinstance(value, tuple):
        return list(value)
    return []


def _text(value: Any) -> str:
    if isinstance(value, str):
        return value.strip()
    return ""


def _same(left: Any, right: Any) -> bool:
    a, b = _text(left), _text(right)
    return bool(a and b and a == b)


def _flag(value: Any) -> bool:
    return value is True or value == "true" or value == 1


def _unique_strings(values: Iterable[Any]) -> list[str]:
    out: list[str] = []
    for value in values:
        text = _text(value)
        if text and text not in out:
            out.append(text)
    return out


def _identity_fields(identity: dict[str, Any]) -> dict[str, str]:
    return {field: _text(identity.get(field)) for field in REQUIRED_IDENTITY_FIELDS}


def _synthesis_detected(
    receipt: dict[str, Any],
    identity: dict[str, Any],
    priors: dict[str, Any],
) -> bool:
    """Detect Team Lead identity fabrication or same-window role switching."""
    if _flag(receipt.get("identity_synthesized")) or _flag(receipt.get("role_switched_in_same_session")):
        return True
    if _flag(identity.get("synthesized")) or _flag(identity.get("locally_generated")):
        return True
    source = _text(identity.get("identity_source") or identity.get("source")).lower()
    if source and source in SYNTHESIS_SOURCES:
        return True
    for forbidden in _as_list(priors.get("forbidden_identities")):
        entry = _as_dict(forbidden)
        if not entry:
            continue
        if _same(identity.get("agent_instance_id"), entry.get("agent_instance_id")):
            return True
        if _same(identity.get("session_id"), entry.get("session_id")):
            return True
    return False


def _dispatch_failure(receipt: dict[str, Any]) -> tuple[bool, str]:
    """Return (is_native_dispatch_failure, error_code)."""
    status = _text(receipt.get("status")).lower()
    error_code = _text(receipt.get("error_code"))
    error_message = _text(receipt.get("error_message"))
    if status in DISPATCH_FAILURE_STATUSES or error_code or any(code in error_message for code in TRANSIENT_ERROR_CODES):
        return True, error_code or status or "E_HOST_DISPATCH_FAILURE"
    if not _text(receipt.get("child_agent_handle")):
        return True, error_code or "E_HOST_DISPATCH_NO_HANDLE"
    return False, ""


def _required_text_missing(
    source: dict[str, Any],
    fields: Iterable[str],
    prefix: str,
) -> list[str]:
    return [f"{prefix}.{field}" for field in fields if not _text(source.get(field))]


def _required_bool_missing(
    source: dict[str, Any],
    fields: Iterable[str],
    prefix: str,
) -> list[str]:
    return [f"{prefix}.{field}" for field in fields if not isinstance(source.get(field), bool)]


def _independence_required_missing(
    auth: dict[str, Any],
    next_session: dict[str, Any],
) -> list[str]:
    """Required projection fields for verify_role_independence, declaration order."""
    missing = _required_text_missing(auth, AUTH_REQUIRED_TEXT_FIELDS, "authorization")
    missing += _required_bool_missing(auth, AUTH_REQUIRED_BOOL_FIELDS, "authorization")
    missing += [
        f"authorization.{field}"
        for field in AUTH_REQUIRED_LIST_FIELDS
        if not isinstance(auth.get(field), list)
    ]
    missing += _required_bool_missing(next_session, NEXT_SESSION_REQUIRED_BOOL_FIELDS, "next_session")
    return _unique_strings(missing)


def _waiting_required_missing(
    proj: dict[str, Any],
    auth: dict[str, Any],
    lease: dict[str, Any],
    ident: dict[str, str],
    events: Any,
) -> list[str]:
    """Required fields for classify_waiting_authority, declaration order.

    ``projection.source_event_watermark`` is intentionally checked later by
    E04-I's dedicated ``E_EVENT_WATERMARK_MISSING`` branch (with missing_fields
    attached), per .design/parallel-closeout-20261230/test-plan.md §3.
    """
    missing = _required_text_missing(proj, PROJECTION_REQUIRED_TEXT_FIELDS, "projection")
    for block in PROJECTION_REQUIRED_CONTRACT_BLOCKS:
        if not _text(_as_dict(proj.get(block)).get("hash")):
            missing.append(f"projection.{block}.hash")
    if not isinstance(proj.get("blocking_reasons"), list):
        missing.append("projection.blocking_reasons")
    missing += _required_text_missing(auth, AUTH_REQUIRED_TEXT_FIELDS, "authorization")
    missing += _required_bool_missing(auth, WAITING_AUTH_REQUIRED_BOOL_FIELDS, "authorization")
    missing += _required_text_missing(lease, LEASE_REQUIRED_TEXT_FIELDS, "lease")
    fencing = lease.get("fencing_counter")
    if not isinstance(fencing, int) or isinstance(fencing, bool) or fencing <= 0:
        missing.append("lease.fencing_counter")
    expires_at = lease.get("expires_at")
    if not isinstance(expires_at, (int, float)) or isinstance(expires_at, bool):
        missing.append("lease.expires_at")
    missing += [
        f"identity.{field}"
        for field in REQUIRED_IDENTITY_FIELDS
        if not _text(ident.get(field))
    ]
    if _events_watermark(events) is None:
        missing.append("events.watermark")
    return _unique_strings(missing)


def verify_role_independence(
    dispatch_receipt: Any,
    registered_identity: Any,
    projection: Any,
    priors: Any,
) -> dict[str, Any]:
    """Four-source joint verification for a genuinely independent role worker.

    Sources (all four must be present and mutually consistent):
      1. host_session       - real host session type, unique handle, new/empty
                              context flag, cross-task isolation;
      2. dispatch_receipt   - native host spawn/dispatch handle, dispatch_id,
                              created_at, status and failure originals;
      3. registered_identity - daemon-readback five fields (agent_id,
                              agent_instance_id, session_id, model_id, role);
      4. role_independence  - distinct agent_instance_id/session_id from all
                              prior roles, identity_discovery entries and
                              authorization constraints; lease scope match.

    Returns ``{allowed, reason_code, missing_sources, retryable, capability_gap}``.
    ``allowed=True`` never grants write permission by itself; ``retryable=False``
    or any failed check forbids deriving a protected write action.
    """
    receipt = _as_dict(dispatch_receipt)
    identity = _as_dict(registered_identity)
    projection_d = _as_dict(projection)
    prior = _as_dict(priors)
    auth = _as_dict(projection_d.get("authorization"))
    next_session = _as_dict(projection_d.get("next_session"))
    ident = _identity_fields(identity)

    missing: list[str] = []

    # Source 1: host actual session.
    host_type = _text(receipt.get("host_session_type"))
    host_handle = _text(receipt.get("host_session_handle"))
    new_session = _flag(receipt.get("new_session"))
    isolated = _flag(receipt.get("cross_task_isolated"))
    host_ok = bool(host_type and host_handle and new_session and isolated)
    if not host_ok:
        missing.append(SOURCE_HOST_SESSION)

    # Source 2: native subagent dispatch receipt.
    dispatch_failed, dispatch_error = _dispatch_failure(receipt)
    dispatch_id = _text(receipt.get("dispatch_id"))
    child_handle = _text(receipt.get("child_agent_handle"))
    created_at = receipt.get("created_at")
    expected_dispatch = _text(prior.get("dispatch_id"))
    dispatch_ok = (
        not dispatch_failed
        and bool(child_handle and dispatch_id and created_at is not None)
        and _text(receipt.get("status")).lower() in DISPATCH_OK_STATUSES
        and (not expected_dispatch or dispatch_id == expected_dispatch)
    )
    if not dispatch_ok:
        missing.append(SOURCE_DISPATCH_RECEIPT)

    # Source 3: daemon-readback registered identity (five fields + active status).
    identity_ok = all(ident.values())
    if identity_ok:
        status = _text(identity.get("status")).lower()
        if status and status != "active":
            identity_ok = False
        source = _text(identity.get("identity_source") or identity.get("source")).lower()
        if source and source in SYNTHESIS_SOURCES:
            identity_ok = False
        receipt_ident = _as_dict(receipt.get("registered_identity") or receipt.get("identity"))
        for field in REQUIRED_IDENTITY_FIELDS:
            if _text(receipt_ident.get(field)) and not _same(identity.get(field), receipt_ident.get(field)):
                identity_ok = False
        if _text(receipt.get("session_id")) and not _same(receipt.get("session_id"), ident["session_id"]):
            identity_ok = False
    if not identity_ok:
        missing.append(SOURCE_REGISTERED_IDENTITY)

    # Source 4: role independence (agent_instance_id + session_id + constraints).
    # E04-FIX required-field gate: the authorization / next_session fields below
    # are mandatory; absence is a failure, never a skipped comparison.
    independence_missing_fields = _independence_required_missing(auth, next_session)
    independent = bool(ident["agent_instance_id"] and ident["session_id"])
    if independent:
        for role_key in PRIOR_ROLE_KEYS:
            prior_role = _as_dict(prior.get(role_key))
            if _same(ident["agent_instance_id"], prior_role.get("agent_instance_id")):
                independent = False
            if _same(ident["session_id"], prior_role.get("session_id")):
                independent = False
        for forbidden in _as_list(prior.get("forbidden_identities")):
            entry = _as_dict(forbidden)
            if _same(ident["agent_instance_id"], entry.get("agent_instance_id")):
                independent = False
            if _same(ident["session_id"], entry.get("session_id")):
                independent = False
        for value in _as_list(auth.get("different_agent_instance_from")):
            if _same(ident["agent_instance_id"], value):
                independent = False
        for value in _as_list(auth.get("different_session_from")):
            if _same(ident["session_id"], value):
                independent = False
        if _flag(next_session.get("must_be_new_session")) and not new_session:
            independent = False
        expected_scope = _text(prior.get("lease_scope"))
        if expected_scope and _text(auth.get("lease_role")) and expected_scope != _text(auth.get("lease_role")):
            independent = False
    if independence_missing_fields:
        independent = False
    if not independent:
        missing.append(SOURCE_ROLE_INDEPENDENCE)

    synthesis = _synthesis_detected(receipt, identity, prior)
    if synthesis:
        missing = _unique_strings(
            list(missing) + [SOURCE_REGISTERED_IDENTITY, SOURCE_ROLE_INDEPENDENCE])

    attempts = prior.get("attempts", 1)
    try:
        attempts = int(attempts)
    except (TypeError, ValueError):
        attempts = 1
    max_redispatch = prior.get("max_redispatch", 2)
    try:
        max_redispatch = int(max_redispatch)
    except (TypeError, ValueError):
        max_redispatch = 2

    missing = [source for source in _unique_strings(missing) if source in FOUR_SOURCES]
    allowed = not missing

    if allowed:
        return {
            "allowed": True,
            "reason_code": "ok",
            "missing_sources": [],
            "retryable": False,
            "capability_gap": None,
        }

    if synthesis:
        reason_code = "E_IDENTITY_SYNTHESIS_FORBIDDEN"
        retryable = False
    elif independence_missing_fields:
        # E04-FIX fail-closed required field: a re-dispatch cannot supply a
        # field the daemon projection omitted -> retryable=False.
        reason_code = "E_REQUIRED_FIELD_MISSING"
        retryable = False
    elif "role_independence" in missing:
        # E04-I F5: independence failure wins over dispatch failure on retryable.
        reason_code = "E_ROLE_NOT_INDEPENDENT"
        retryable = attempts <= max_redispatch
    elif dispatch_failed:
        reason_code = "E_NATIVE_DISPATCH_UNAVAILABLE"
        retryable = attempts <= max_redispatch
    elif "dispatch_receipt" in missing or "host_session" in missing:
        reason_code = "E_DISPATCH_RECEIPT_INCOMPLETE"
        retryable = attempts <= max_redispatch
    elif "registered_identity" in missing:
        reason_code = "E_REGISTERED_IDENTITY_INCOMPLETE"
        retryable = False
    else:
        reason_code = "E_ROLE_INDEPENDENCE_FAILED"
        retryable = False

    failed_dispatch_ids = _unique_strings(_as_list(prior.get("failed_dispatch_ids")))
    if dispatch_failed and dispatch_id and dispatch_id not in failed_dispatch_ids:
        failed_dispatch_ids.append(dispatch_id)
    error_codes = _unique_strings(_as_list(prior.get("error_codes")))
    if dispatch_error and dispatch_error not in error_codes:
        error_codes.append(dispatch_error)

    capability_gap = None
    if not retryable:
        capability_gap = {
            "missing_sources": list(missing),
            "attempts": attempts,
            "max_redispatch": max_redispatch,
            "failed_dispatch_ids": failed_dispatch_ids,
            "error_codes": error_codes,
            "completed_actions": _unique_strings(_as_list(prior.get("completed_actions"))),
            "next_legal_role": _text(auth.get("acting_role")) or _text(projection_d.get("next_role")),
            "missing_fields": list(independence_missing_fields),
            "recovery_entry": (
                "re-dispatch through a native host independent session with a freshly "
                "registered identity under the same dispatch_id lineage; no identity "
                "synthesis, role-string switch, identity_discovery reuse or proxy close"
            ),
            "stop_writes": True,
        }

    return {
        "allowed": False,
        "reason_code": reason_code,
        "missing_sources": missing,
        "retryable": retryable,
        "capability_gap": capability_gap,
    }


def _event_items(events: Any) -> list[dict[str, Any]]:
    if isinstance(events, dict):
        candidates = events.get("items") or events.get("events") or []
    else:
        candidates = events
    return [item for item in _as_list(candidates) if isinstance(item, dict)]


def _events_watermark(events: Any) -> int | None:
    if isinstance(events, dict):
        values = [
            events.get(key)
            for key in ("watermark", "source_event_watermark")
        ]
        values = [
            value
            for value in values
            if isinstance(value, int) and not isinstance(value, bool)
        ]
    else:
        values = []
    seqs = [
        ev.get("monotonic_seq")
        for ev in _event_items(events)
        if isinstance(ev.get("monotonic_seq"), int) and not isinstance(ev.get("monotonic_seq"), bool)
    ]
    candidates = values + seqs
    return max(candidates) if candidates else None


def _event_name(ev: dict[str, Any]) -> str:
    return _text(ev.get("event_type") or ev.get("type") or ev.get("name")).lower()


def _event_tags(ev: dict[str, Any]) -> set[str]:
    tags: set[str] = set()
    for key in ("reason_code", "outcome", "event", "action", "result"):
        value = _text(ev.get(key)).lower()
        if value:
            tags.add(value)
    return tags


def _event_seq(ev: dict[str, Any]) -> int | None:
    for key in ("monotonic_seq", "event_id"):
        value = ev.get(key)
        if isinstance(value, int) and not isinstance(value, bool):
            return value
    return None


def _latest_verdict_pass(events: Any) -> bool:
    """F2: exact verdict selection.

    Only events whose ``event_type`` is exactly in ``VERDICT_EVENT_TYPES``
    count (no substring hits such as ``verdict_review``).  The latest verdict
    by ``monotonic_seq``/``event_id`` must be exactly ``PASS`` and no
    ``reviewer_blocked``/``adjudicator_returned`` event may be persisted after
    it.
    """
    latest: dict[str, Any] | None = None
    latest_seq: int | None = None
    for ev in _event_items(events):
        if _event_name(ev) not in VERDICT_EVENT_TYPES:
            continue
        seq = _event_seq(ev)
        if latest is None or (seq is not None and (latest_seq is None or seq > latest_seq)):
            latest, latest_seq = ev, seq
    if latest is None:
        return False
    decision = _text(
        latest.get("verdict_decision")
        or latest.get("verdict")
        or latest.get("decision")
        or latest.get("outcome")
    ).upper()
    for ev in _event_items(events):
        seq = _event_seq(ev)
        if latest_seq is None or seq is None or seq <= latest_seq:
            continue
        if _event_name(ev) in BLOCKED_EVENT_TYPES or (_event_tags(ev) & BLOCKED_EVENT_TAGS):
            return False
    return decision == "PASS"


def _has_tag(events: Any, expected: str) -> bool:
    for ev in _event_items(events):
        if expected in _event_tags(ev) or _event_name(ev) == expected:
            return True
    return False


def _count_apply_events(events: Any) -> int:
    count = 0
    for ev in _event_items(events):
        name = _event_name(ev)
        tags = _event_tags(ev)
        if name in APPLY_EVENT_TYPES or "applied" in tags or "applied_pending_close" in tags:
            count += 1
    return count


def _result(
    kind: str,
    allowed_actions: list[str],
    reason_code: str,
    missing_fields: list[str] | None = None,
) -> dict[str, Any]:
    return {
        "kind": kind,
        "allowed_actions": allowed_actions,
        "reason_code": reason_code,
        "recheck_required": True,
        "missing_fields": list(missing_fields or []),
    }


def classify_waiting_authority(
    projection: Any,
    lease_record: Any,
    identity: Any,
    events: Any,
    now: Any,
) -> dict[str, Any]:
    """Classify a WAITING projection using own-process lease and persisted events.

    Returns ``{kind, allowed_actions, reason_code, recheck_required,
    missing_fields}`` where kind is one of ``other_holder``, ``self_authorized``,
    ``mismatch``, ``expired``.  ``allowed_actions`` is either empty or exactly
    one of the protocol-authorized actions
    (``task.handoff(outcome=adjudicator_accepted)`` or ``task.close``).
    Even ``self_authorized`` requires a live daemon recheck before the write.

    E04-FIX fail-closed gate: every required projection / authorization /
    lease / identity / events field must be present *before* any semantic
    comparison; a missing field is ``E_REQUIRED_FIELD_MISSING`` with an empty
    ``allowed_actions`` and never a skipped comparison.  E04-I's dedicated
    ``E_EVENT_WATERMARK_MISSING`` is preserved with ``missing_fields`` attached.
    """
    proj = _as_dict(projection)
    lease = _as_dict(lease_record)
    ident = _identity_fields(_as_dict(identity))
    auth = _as_dict(proj.get("authorization"))

    if not isinstance(now, (int, float)) or isinstance(now, bool):
        return _result("mismatch", [], "E_INVALID_NOW")

    if _text(proj.get("decision")).upper() != "WAITING":
        return _result("mismatch", [], "E_WAITING_REQUIRED")

    # 0) E04-FIX required-field gate (fail-closed, before any comparison).
    # E04-I's REQUIRED_LEASE_FIELDS / F1 gate is preserved and extended with
    # the complete CARD-1 field table and exact missing paths.
    missing_fields = _waiting_required_missing(proj, auth, lease, ident, events)
    if missing_fields:
        return _result("mismatch", [], "E_REQUIRED_FIELD_MISSING", missing_fields)
    expires_at = lease.get("expires_at")

    # 1) Task binding and contract / step / watermark consistency.
    if not _same(proj.get("task_id"), lease.get("task_id")):
        return _result("mismatch", [], "E_TASK_BINDING_MISMATCH")

    for proj_key, lease_key in (
        ("workspace_instance_id", "workspace_instance_id"),
        ("step_id", "step_id"),
    ):
        pv, lv = _text(proj.get(proj_key)), _text(lease.get(lease_key))
        if not pv or not lv or pv != lv:
            return _result("mismatch", [], "E_LEASE_PROJECTION_MISMATCH")

    for proj_path, lease_key in (
        (("task_contract", "hash"), "task_contract_hash"),
        (("role_contract", "hash"), "role_contract_hash"),
    ):
        pv = _text(_as_dict(proj.get(proj_path[0])).get(proj_path[1]))
        lv = _text(lease.get(lease_key))
        if not pv or not lv or pv != lv:
            return _result("mismatch", [], "E_CONTRACT_HASH_DRIFT")

    proj_watermark = proj.get("source_event_watermark")
    events_watermark = _events_watermark(events)
    if isinstance(proj_watermark, int) and not isinstance(proj_watermark, bool):
        if events_watermark is not None and proj_watermark != events_watermark:
            return _result("mismatch", [], "E_EVENT_WATERMARK_DRIFT")
    elif events_watermark is not None:
        return _result("mismatch", [], "E_EVENT_WATERMARK_MISSING", ["projection.source_event_watermark"])

    if _as_list(proj.get("blocking_reasons")) or _as_list(proj.get("blocking_conditions")):
        return _result("mismatch", [], "E_PROJECTION_BLOCKED")

    # 2) Lease validity and holder identity (five fields complete: F1).
    expired = isinstance(expires_at, (int, float)) and not isinstance(expires_at, bool) and float(now) > float(expires_at)
    status = _text(lease.get("status")).lower()

    self_holder = all(
        _same(ident.get(field), lease.get(field))
        for field in ("agent_id", "agent_instance_id", "session_id")
    )
    if not _same(ident["model_id"], lease.get("model_id")):
        self_holder = False

    if not self_holder:
        if expired:
            return _result("expired", [], "E_LEASE_EXPIRED")
        if status and status != "active":
            return _result("mismatch", [], "E_LEASE_NOT_ACTIVE")
        return _result("other_holder", [], "E_WAITING_OTHER_HOLDER")

    if expired:
        return _result("expired", [], "E_LEASE_EXPIRED")
    if status and status != "active":
        return _result("mismatch", [], "E_LEASE_NOT_ACTIVE")

    # 3) Own token hash (process-local only), fencing and independence constraints.
    # E04-FIX: both hashes are mandatory (required-field gate) and must be equal;
    # absence can never fall through to self_authorized.
    token_hash = _text(lease.get("token_hash"))
    held_token_hash = _text(lease.get("held_token_hash"))
    if token_hash and held_token_hash and token_hash != held_token_hash:
        return _result("mismatch", [], "E_TOKEN_HASH_MISMATCH")

    # E04-FIX: fencing is validated unconditionally.  The former
    # ``if _flag(auth.get("fencing_required")) and (...)`` guard let a missing
    # fencing_required flag skip fencing entirely (fail-open); the required-field
    # gate already guarantees a positive non-bool fencing_counter.
    fencing = lease.get("fencing_counter")
    proj_fencing = proj.get("fencing_counter")
    if not isinstance(fencing, int) or isinstance(fencing, bool) or fencing <= 0:
        return _result("mismatch", [], "E_FENCING_INVALID")
    if isinstance(proj_fencing, int) and not isinstance(proj_fencing, bool) and fencing != proj_fencing:
        return _result("mismatch", [], "E_FENCING_STALE")

    for value in _as_list(auth.get("different_agent_instance_from")):
        if _same(ident["agent_instance_id"], value):
            return _result("mismatch", [], "E_ROLE_INDEPENDENCE_VIOLATION")
    for value in _as_list(auth.get("different_session_from")):
        if _same(ident["session_id"], value):
            return _result("mismatch", [], "E_ROLE_INDEPENDENCE_VIOLATION")

    lifecycle = _text(proj.get("lifecycle_status")).lower()
    workflow = _text(proj.get("workflow_status")).lower()
    scope = _text(lease.get("role")).lower()
    lease_role = _text(auth.get("lease_role")).lower()

    if lifecycle in ("closed", "completed") or workflow in ("closed", "completed"):
        return _result("mismatch", [], "E_ALREADY_CLOSED")

    # 4) Branch A: adjudicator-scope lease under WAITING rule 6 -> adjudicator_accepted.
    if lifecycle == "review" and workflow == "adjudication_pending":
        if scope != "adjudicator" or (lease_role and lease_role != "adjudicator"):
            return _result("mismatch", [], "E_WAITING_LEASE_SCOPE_MISMATCH")
        if not _flag(auth.get("lease_required")):
            return _result("mismatch", [], "E_LEASE_REQUIRED_MISSING")
        if not (_latest_verdict_pass(events) and _has_tag(events, "reviewer_pass")):
            return _result("mismatch", [], "E_MISSING_REVIEWER_PASS_EVENTS")
        if _has_tag(events, "adjudicator_accepted"):
            return _result("mismatch", [], "E_ADJUDICATOR_ACCEPTED_ALREADY_PERSISTED")
        return _result("self_authorized", [ALLOWED_HANDOFF_ACTION], "E_WAITING_SELF_AUTHORIZED_HANDOFF")

    # 5) Branch B: applied_pending_close + own reviewer-scope lease -> close only.
    if lifecycle in ("applied", "applied_pending_close"):
        expected_scope = lease_role or "reviewer"
        if scope != expected_scope:
            return _result("mismatch", [], "E_WAITING_LEASE_SCOPE_MISMATCH")
        if not _has_tag(events, "adjudicator_accepted"):
            return _result("mismatch", [], "E_MISSING_ADJUDICATOR_ACCEPTED_EVENT")
        if _count_apply_events(events) > 1:
            return _result("mismatch", [], "E_DUPLICATE_APPLY_EVENT")
        return _result("self_authorized", [ALLOWED_CLOSE_ACTION], "E_WAITING_SELF_AUTHORIZED_CLOSE")

    return _result("mismatch", [], "E_WAITING_AUTHORIZATION_UNMATCHED")


__all__ = [
    "ALLOWED_CLOSE_ACTION",
    "ALLOWED_HANDOFF_ACTION",
    "ALLOWED_WAITING_ACTIONS",
    "FOUR_SOURCES",
    "REQUIRED_IDENTITY_FIELDS",
    "REQUIRED_LEASE_FIELDS",
    "VERDICT_EVENT_TYPES",
    "APPLY_EVENT_TYPES",
    "BLOCKED_EVENT_TYPES",
    "classify_waiting_authority",
    "verify_role_independence",
]
