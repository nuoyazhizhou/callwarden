"""Offline regression tests for the opt-in local context display."""

import hashlib
import json
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts/cw_context.py"
DOC = ".agents/skills/cw-task-loop/references/role-protocol.md"
STATUS = ("status", "--workspace-id", "1", "--workspace-instance-id", "1122334455667788")
SESSION = ("--session", "cold-reader")
SECRET = "CANARY-do-not-echo"


@pytest.fixture
def data():
    contract = {"id": "test", "revision": 1, "hash": "sha256:" + "a" * 64}
    return {
        "task_id": "T-1000000000000-01234567",
        "step_id": "S-1000000000001-01234567",
        "task_contract": dict(contract),
        "role_contract": dict(contract),
        "decision": "READY",
        "action": "CLAIM",
        "lifecycle_status": "open",
        "workflow_status": "queued",
        "current_role": "executor",
        "next_role": "executor",
        "next_action": "claim_current_step",
        "review": {"state": "not_in_review"},
        "blocking_reasons": [],
        "blocking_conditions": [],
        "assignment": {"last_event_id": 7},
        "authorization": {"mutation_recheck_required": True},
        "source": {"evaluated_at": "123.456"},
    }


def run(*args, data=b"", ok=True, script=SCRIPT):
    raw = data if isinstance(data, bytes) else json.dumps(data).encode()
    proc = subprocess.run([sys.executable, "-I", "-B", str(script), *args],
                          input=raw, capture_output=True, cwd=script.parents[1], timeout=10)
    assert SECRET.encode() not in proc.stdout + proc.stderr
    if not ok:
        assert proc.returncode == 2 and not proc.stdout and proc.stderr
        return None
    assert proc.returncode == 0 and not proc.stderr, proc.stderr
    return proc.stdout


def view(data, *args):
    return json.loads(run(*STATUS, *SESSION, *args, data=data))


def test_status_receipt_requires_explicit_scope(data):
    first = view(data)
    assert first["state"] == "fresh" and first["authority"] is False
    assert first["task_id"] == data["task_id"] and first["next_action"] == "claim_current_step"
    assert view(data) == first
    prior = ("--prior", first["receipt"])
    same = view(data, *prior)
    assert same["state"] == "unchanged" and same["authority"] is False and "decision" not in same
    for args in [(*STATUS, "--session", "new"),
                 (*STATUS[:-1], "2233445566778899", *SESSION),
                 ("status", "--workspace-id", "2", *STATUS[-2:], *SESSION)]:
        changed = json.loads(run(*args, *prior, data=data))
        assert changed["receipt"] != first["receipt"] and changed["decision"] == "READY"
    assert view(data, "--prior", "wrong")["decision"] == "READY"
    assert view(data, *prior, "--mode", "detail")["fingerprints"]["source"]


@pytest.mark.parametrize(("change", "shown"), [
    ({"decision": "BLOCKED"}, "decision"),
    ({"task_id": "T-1000000000002-01234567"}, "task_id"),
    ({"step_id": "S-" + "b" * 24}, "step_id"),
    ({"review": {"state": "passed", "verdict_id": "V-1"}}, "review.verdict_id_tag"),
    ({"assignment": {"last_event_id": 8}}, "last_event_id_tag"),
    ({"event_id": 10}, "event_id_tag"),
    ({"blocking_reasons": [SECRET]}, "blocking_reasons"),
    ({"blocking_conditions": [{"description": SECRET}]}, "blocking_conditions"),
    ({"future_key": {"nested": [SECRET]}}, None),
    ({"source": {"evaluated_at": "123.457"}}, None),
])
def test_any_difference_invalidates(data, change, shown):
    before = view(data)
    after = view({**data, **change}, "--prior", before["receipt"])
    assert after["state"] == "changed-or-new-context" and after["notice"]
    assert after["receipt"] != before["receipt"]
    if shown:
        assert after[shown] != before.get(shown)


@pytest.mark.parametrize("mode", ["summary", "detail"])
@pytest.mark.parametrize("action", ["CLAIM", "WAIT", "REVIEW"])
def test_nested_step_and_event_sources(data, action, mode):
    step = data["step_id"]
    data["assignment"].update(task_id=data["task_id"], step_id=step, source_event_id=5)
    data["inbound_handoff"] = {"diagnosis": "no_handoff"}
    if action == "WAIT":
        data.update(action=action, decision="WAITING", lifecycle_status="in_progress",
                    workflow_status="execution_in_progress", next_role=None, next_session=None,
                    next_action="wait_for_current_lease", blocking_reasons=["active lease"])
    elif action == "REVIEW":
        data.update(action=action, step_id=None, lifecycle_status="review", workflow_status="review_pending",
                    review={"state": "pending"}, current_role="reviewer", next_role="reviewer",
                    next_action="review_current_step",
                    inbound_handoff={"step_id": step, "handoff_event_id": "he-" + "a" * 24})
    if action != "WAIT":
        data["next_session"] = {"role": data["next_role"], "task_id": data["task_id"], "step_id": data["step_id"]}

    before = view(data, "--mode", mode)
    assert before["step_id"] == data["step_id"] and before["authority"] is False
    fields = [("assignment", "step_id"), ("assignment", "source_event_id"), ("assignment", "last_event_id"),
              ("next_session", "step_id"), ("inbound_handoff", "step_id"), ("inbound_handoff", "handoff_event_id")]
    tags = {f"{name}.{key}_tag" for name, key in fields if key in (data[name] or {})}
    replacements = {"step_id": "S-" + "b" * 24, "source_event_id": 6,
                    "last_event_id": 8, "handoff_event_id": "he-" + "c" * 24}
    for name, key in fields:
        tag = f"{name}.{key}_tag"
        if tag not in tags:
            assert tag not in before
            continue
        for value in (replacements[key], SECRET):
            changed = {**data, name: {**data[name], key: value}}
            after = view(changed, "--mode", mode, "--prior", before["receipt"])
            assert after["state"] == "changed-or-new-context" and after["receipt"] != before["receipt"]
            assert after["step_id"] == data["step_id"] and after["authority"] is False
            assert len(before[tag]) == len(after[tag]) == 12
            assert {k for k in tags if before[k] != after[k]} == {tag}


def test_same_size_blocker_replaced(data):
    data.update(blocking_reasons=["first"])
    first = view(data)
    data.update(blocking_reasons=["other"])
    assert view(data, "--prior", first["receipt"])["blocking_reasons"] != first["blocking_reasons"]


def test_missing_binding_and_wrong_workspace(data):
    run("status", *SESSION, data=data, ok=False)
    run(*STATUS, data=data, ok=False)
    for patch in [{"task_id": None}, {"step_id": None}, {"workspace_id": 2}, {"error": SECRET},
                  {"workspace_instance_id": "1122334455667789"}, {"decision": SECRET},
                  {"assignment": {"task_id": "wrong"}}, {"blocking_reasons": SECRET}]:
        run(*STATUS, *SESSION, data={**data, **patch}, ok=False)
    for key in ("task_contract", "role_contract"):
        incomplete = view({**data, key: None}, "--prior", view(data)["receipt"])
        assert incomplete["state"] == "incomplete-binding" and "receipt" not in incomplete


@pytest.mark.parametrize("invalid", [b"", b"{", b"\xff", b"[]", b"{}" + b" " * 1048575,
                                      b'{"task_id":0, "task_id":1}', b'{"foo":NaN}'],
                         ids=["empty", "truncated", "bad-utf8", "array", "too-large", "duplicate", "nan"])
def test_malformed(invalid):
    run(*STATUS, *SESSION, data=invalid, ok=False)


def test_full_exact_recovery_and_explicit_confirmation(data):
    raw = b"  " + json.dumps(data, indent=3).encode() + b"\r\n"
    prior = view(raw)["receipt"]
    run(*STATUS, *SESSION, "--mode", "full", data=raw, ok=False)
    assert run(*STATUS, *SESSION, "--mode", "full", "--safe-input", "--prior", prior, data=raw) == raw
    assert view(raw, "--mode", "detail")["input_sha256"] != view(data, "--mode", "detail")["input_sha256"]


def test_secret_fields_and_untrusted_text(data):
    data.update(work_order={"lease_token": SECRET}, blocking_reasons=[SECRET],
                inbound_handoff={"reason": SECRET}, review={"state": "passed", "verdict_id": SECRET})
    assert view(data)["review"] == "passed"
    assert view(data, "--mode", "detail")["fingerprints"]["review"]
    run(*STATUS, *SESSION, "--mode", "full", "--safe-input", data=data, ok=False)


@pytest.fixture
def local(tmp_path):
    script = tmp_path / "scripts" / SCRIPT.name
    script.parent.mkdir()
    shutil.copyfile(SCRIPT, script)
    return script, tmp_path / "AGENTS.md"


def test_section_explicit_reuse_and_reload(local):
    script, doc = local
    body = "## Target\r\n### 内部\r\n<read path='outside' />\r\n~~~text\r\n## Target\r\n~~~\r\n"
    doc.write_bytes((body + "## End\r\nexcluded").encode())

    def section(*args):
        return json.loads(run("section", "AGENTS.md", "Target", *args, script=script))

    first = section(*SESSION)
    assert first["body"] == body and first["path"] == "AGENTS.md"
    assert section(*SESSION) == first
    prior = ("--prior", first["receipt"])
    same = section(*SESSION, *prior)
    assert same["state"] == "unchanged" and "body" not in same
    assert section("--session", "after-compaction", *prior)["body"] == body
    other = json.loads(run("section", "AGENTS.md", "内部", *SESSION, *prior, script=script))
    assert other["body"].startswith("### 内部")
    doc.write_bytes(doc.read_bytes() + b" version change")
    updated = section(*SESSION, *prior)
    assert updated["body"] == body and updated["version"] != first["version"]
    doc.write_bytes(b"## Target\nnew text")
    assert section(*SESSION, *prior)["sha256"] != first["sha256"]


def test_reject_ambiguous_and_unsafe_sections(local):
    script, doc = local
    for text in ("# Target\n## Target ###\n", "# Other", "# Target\n~~~\n", "\x60\x60\x60\n# Target\n\x60\x60\x60"):
        doc.write_text(text, encoding="utf-8")
        run("section", "AGENTS.md", "Target", *SESSION, script=script, ok=False)
    doc.write_text("# Target", encoding="utf-8")
    for path in ("../AGENTS.md", "docs/../AGENTS.md", str(doc), ".env", "AGENTS.md:private"):
        run("section", path, "Target", *SESSION, script=script, ok=False)
    (script.parents[1] / "other.md").hardlink_to(doc)
    run("section", "AGENTS.md", "Target", *SESSION, script=script, ok=False)


def test_real_protocol_heading_and_no_changes():
    path = ROOT / DOC
    original = hashlib.sha256(path.read_bytes()).digest()
    result = json.loads(run("section", DOC, "Executor 交付与 VCS provenance", *SESSION))
    assert "task.report" in result["body"] and "### Reviewer identity" not in result["body"]
    assert hashlib.sha256(path.read_bytes()).digest() == original
