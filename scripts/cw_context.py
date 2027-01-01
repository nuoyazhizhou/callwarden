"""Optional local display of task.next_action JSON and selected project sections."""

import argparse
import base64
import hashlib
import json
import math
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DOCS = {
    "AGENTS.md",
    "docs/agent-lessons.md",
    ".agents/skills/cw-task-loop/SKILL.md",
    ".agents/skills/cw-task-loop/references/role-protocol.md",
}
LIMIT = 1024 * 1024
ROLES = {None, "executor", "reviewer", "adjudicator", "planner"}
FIELDS = {
    "decision": {"READY", "WAITING", "BLOCKED", "COMPLETE"},
    "action": {"NONE", "CLAIM", "REVISE", "REVIEW", "ADJUDICATE", "WAIT"},
    "lifecycle_status": {"open", "in_progress", "review", "applied", "closed", "reverted", "superseded"},
    "workflow_status": {
        "queued", "execution_in_progress", "review_pending", "adjudication_pending",
        "remediation_pending", "remediation_in_progress", "applied_pending_close",
        "completed", "reverted", "superseded", "governance_blocked", "unknown",
    },
    "current_role": ROLES,
    "next_role": ROLES,
    "next_action": {
        "claim_current_step", "wait_for_current_lease", "review_current_step",
        "revise_current_step", "adjudicate_current_verdict", "finalize", "none",
    },
}
SECRET = re.compile(r"token|password|passphrase|api[_-]?key|credential|secret|private[_-]?key|cookie", re.I)


def require(condition):
    if not condition:
        raise ValueError("invalid local input")


def digest(raw):
    return base64.urlsafe_b64encode(hashlib.sha256(raw).digest()).decode().rstrip("=")


def encode(obj):
    return json.dumps(obj, ensure_ascii=False, separators=(",", ":"), allow_nan=False).encode()


def bounded(stream):
    raw = stream.read(LIMIT + 1)
    require(0 < len(raw) <= LIMIT)
    return raw


def envelope(args, *scope):
    require(args.session.strip() and len(args.session) <= 128)
    receipt = "v1." + digest(encode([str(ROOT), args.command, args.session, *scope]))
    if args.prior is None:
        state = "fresh"
    elif receipt == args.prior:
        state = "unchanged"
    else:
        state = "changed-or-new-context"
    return {"kind": args.command, "state": state, "receipt": receipt}


def unique_object(pairs):
    obj = dict(pairs)
    require(len(obj) == len(pairs))
    return obj


def validate_json(obj, full):
    if isinstance(obj, dict):
        for key, value in obj.items():
            key.encode("utf-8")
            if full:
                require(not SECRET.search(key))
                if key.lower() == "authorization":
                    require(isinstance(value, dict))
            validate_json(value, full)
    elif isinstance(obj, list):
        for item in obj:
            validate_json(item, full)
    elif isinstance(obj, float):
        require(math.isfinite(obj))
    elif isinstance(obj, str):
        obj.encode("utf-8")
        if full:
            require(not re.search(r"(?i)\bbearer\s+\S|-----BEGIN .*PRIVATE KEY-----", obj))


def marker(value):
    """Expose changes in unconstrained fields without echoing free text."""
    return digest(encode(value))[:12]


def status(args):
    raw = bounded(sys.stdin.buffer)
    data = json.loads(raw.decode("utf-8"), object_pairs_hook=unique_object)
    require(isinstance(data, dict) and not {"error", "errors"} & data.keys())
    validate_json(data, args.mode == "full")
    require(0 < args.workspace_id < 2**63 and re.fullmatch("[0-9a-f]{16}", args.workspace_instance_id))
    pair = dict(workspace_id=args.workspace_id, workspace_instance_id=args.workspace_instance_id)
    for key, expected in pair.items():
        require(key not in data or (type(data[key]) is type(expected) and data[key] == expected))

    task, step = data["task_id"], data["step_id"]
    require(re.fullmatch(r"T-[0-9]{13}-[0-9a-f]{8}", task))
    require(step is None or re.fullmatch(r"S-(?:[0-9]{13}-[0-9a-f]{8}|[0-9a-f]{24})", step))
    require(step or data["action"] not in {"CLAIM", "REVISE"})
    for key, choices in FIELDS.items():
        require(data[key] in choices)
    review = data["review"]
    require(review["state"] in {"not_in_review", "pending", "passed", "blocked", "unverified"})
    blockers = {k: data[k] for k in ("blocking_reasons", "blocking_conditions") if k in data}
    require(blockers and all(isinstance(v, list) for v in blockers.values()))
    assignment = data.get("assignment")
    if assignment is None:
        assignment = {}
    require(isinstance(assignment, dict) and assignment.get("task_id", task) == task)
    if args.mode == "full":
        require(args.safe_input)
        return raw

    result = envelope(args, pair, args.mode, digest(raw))
    result["authority"] = False
    # A blocked or terminal projection can legitimately lack contracts. Never
    # issue a reusable receipt for one, even if the input matches byte for byte.
    for key in ("task_contract", "role_contract"):
        contract = data.get(key)
        if not (isinstance(contract, dict) and isinstance(contract.get("id"), str)
                and contract["id"].strip() and type(contract.get("revision")) is int
                and contract["revision"] > 0 and re.fullmatch("sha256:[0-9a-f]{64}", contract.get("hash", ""))):
            result.pop("receipt")
            result.update(state="incomplete-binding")
            break
    if result["state"] == "unchanged":
        return encode(result)

    result.update(pair, task_id=task, step_id=step)
    result.update({key: data[key] for key in FIELDS})
    result["review"] = review["state"]
    for key, value in blockers.items():
        result[key] = [len(value), marker(value)] if value else 0
    for key in ("verdict_id", "verdict", "event_id", "source_event_watermark", "inbound_handoff"):
        if key in data:
            result[key + "_tag"] = marker(data[key])
    # REVIEW 当前步骤可能为空，交接仍指向原步骤。按来源区分，并保留显式空值和缺失的差别。
    for name, keys in (
        ("review", ("verdict_id",)),
        ("assignment", ("step_id", "source_event_id", "last_event_id")),
        ("next_session", ("step_id",)),
        ("inbound_handoff", ("step_id", "handoff_event_id")),
    ):
        source = data.get(name)
        if isinstance(source, dict):
            for key in keys:
                if key in source:
                    result[f"{name}.{key}_tag"] = marker(source[key])
    if "last_event_id" in assignment:  # 兼容原摘要字段。
        result["last_event_id_tag"] = result["assignment.last_event_id_tag"]
    if result["state"] != "fresh":
        result["notice"] = "Check original, including unshown fields."
    if args.mode == "detail":
        result["input_sha256"] = digest(raw)
        result["field_count"] = len(data)
        result["fingerprints"] = {
            key: marker(data[key]) for key in (
                "assignment", "authorization", "role_contract", "task_contract", "source",
                "work_order", "review", "revision_hint", "routing", "next_session",
            ) if key in data
        }
    return encode(result)


def select_section(text, heading):
    """Read a unique ATX heading and its descendants outside fenced code."""
    lines = text.splitlines(keepends=True)
    headings = []
    fence = None
    for index, line in enumerate(lines):
        if fence:
            if fence.fullmatch(line.rstrip("\r\n")):
                fence = None
            continue
        start = re.match(r" {0,3}(\x60{3,}|~{3,})", line)
        if start:
            run = start[1]
            fence = re.compile(r" {0,3}" + run[0] + "{%d,}" % len(run) + r"[ \t]*")
            continue
        match = re.match(r" {0,3}(#{1,6})(?:[ \t]+(.*)|\r?$)", line)
        if match:
            title = re.sub(r"[ \t]+#+$", "", (match[2] or "").rstrip())
            headings.append((index, len(match[1]), title))
    require(fence is None and heading.strip())
    (begin, level, _), = [item for item in headings if item[2] == heading]
    end = next((i for i, depth, _ in headings if i > begin and depth <= level), len(lines))
    return "".join(lines[begin:end])


def section(args):
    require(args.path in DOCS)
    path = ROOT / args.path
    require(path.resolve(strict=True) == path and path.is_file() and path.stat().st_nlink == 1)
    with path.open("rb") as stream:
        raw = bounded(stream)
    body = select_section(raw.decode("utf-8-sig"), args.heading)
    version, fingerprint = digest(raw), digest(body.encode())
    result = envelope(args, args.path, version, args.heading, fingerprint)
    result.update(path=args.path, version=version, heading=args.heading, sha256=fingerprint)
    if result["state"] != "unchanged":
        result["body"] = body
    return encode(result)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    commands = parser.add_subparsers(dest="command", required=True)
    view = commands.add_parser("status", allow_abbrev=False, help="UTF-8 JSON on stdin")
    view.add_argument("--workspace-id", required=True, type=int)
    view.add_argument("--workspace-instance-id", required=True)
    view.add_argument("--mode", choices=("summary", "detail", "full"), default="summary")
    view.add_argument("--safe-input", action="store_true", help="Confirm credential-free input for full output")
    doc = commands.add_parser("section", allow_abbrev=False)
    doc.add_argument("path", choices=sorted(DOCS))
    doc.add_argument("heading")
    for command in (view, doc):
        command.add_argument("--session", required=True, help="Fresh local label after reset or agent change")
        command.add_argument("--prior", help="Receipt from this session")
    args = parser.parse_args()
    try:
        out = status(args) if args.command == "status" else section(args)
        sys.stdout.buffer.write(out)
    except (OSError, ValueError, TypeError, KeyError, RuntimeError):
        sys.stderr.write("Invalid or unsafe context. Check binding, original input and section selection.\n")
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
