"""T-1797300767880-a0067788 adjudicator (r3) stage-2: independent checks a-g.

a) projection re-read (READY/ADJUDICATE, review.state=passed, verdict_id match)
b) step gate (single step, done, Progress 1/1, no pending/blocked/failed)
c) independence (executor/reviewer/adjudicator instance+session all different,
   cross-checked between evidence files and daemon task events)
d) reviewer evidence spot-check (r40 receipt vs projection, r90 manifest sha256
   recompute, canonical commits 373aff41/30af7ca3 whitelist)
e) executor evidence spot-check (v1/manifest.json sha256 7265a388 recompute, 7 files)
f) no active lease (executor/reviewer both released)
g) three findings non-blocking rationale (recorded from r40 receipt)

All raw outputs are persisted under raw/. Read-only: no lease, no mutation.
"""

import hashlib
import json
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1797300767880-a0067788"
STEP_ID = "S-1797300767903-a165c96c"
WS_INST = "4baea3ff12c2ea5c"
CANONICAL = r"C:/git_work/callwarden"
EV = Path(CANONICAL) / "evidence/T-1797300767880-a0067788/r3-20261226-adjudicator"
RAW = EV / "raw"

VERDICT_ID = "V-eee76526db5427abe8ddc639"
TASK_CONTRACT_HASH = "sha256:06857044dabf6e00919ea17e8b172b95045db304cd805b9fb9ce5e8f7cc17193"
ROLE_CONTRACT_HASH = "sha256:3a0004bbdd458b688bad1b9efaae0bd612c7c5dfa2d5ad2a0cc8457da6b21b25"
INBOUND_HE = "he-fef5c71eb9c9a4934d212925"
INBOUND_REQ = "rq-t1797300767880-ho-rev-handoff-2"
REVIEWER_MANIFEST_SHA = "87a1aff1204484fb5d7ce361b63abad011b16c4ae3240279d2313fe5887cfe01"
EXECUTOR_MANIFEST_SHA = "7265a388bb95a7e66bac6565f7789f451f4a49031a68cd2f8f4f3177b6d1862d"

IDENTITY_ADJ = {
    "agent_id": "wb-adj-t1797300767880-ho-r1",
    "agent_instance_id": "inst-wb-adj-t1797300767880-ho-r1-20261226",
    "session_id": "sess-wb-adj-t1797300767880-ho-r1-20261226-25da",
}

results = {"task_id": TASK_ID, "step_id": STEP_ID, "checks": {}}


def sha256_file(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def check(name, cond, detail=""):
    results["checks"][name] = {"pass": bool(cond), "detail": detail}
    print(("PASS " if cond else "FAIL ") + name + (" :: " + detail if detail else ""), flush=True)
    assert cond, f"CHECK FAILED: {name} {detail}"


def read_action():
    raw = subprocess.run(
        ["cw", "task", "next-action", TASK_ID, "--workspace-instance-id", WS_INST, "--json"],
        cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace")
    assert raw.returncode == 0, f"next-action rc={raw.returncode}: {raw.stderr[:400]}"
    return json.loads(raw.stdout)


client = HttpDaemonRpcClient()

# ---------- a) projection re-read ----------
p = read_action()
(RAW / "a05_projection_recheck.json").write_text(json.dumps(p, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
check("a1.lifecycle_workflow",
      p["lifecycle_status"] == "review" and p["workflow_status"] == "adjudication_pending",
      f"{p['lifecycle_status']}/{p['workflow_status']}")
check("a2.ready_adjudicate", p["decision"] == "READY" and p["action"] == "ADJUDICATE"
      and p["next_action"] == "adjudicate_current_verdict", f"{p['decision']}/{p['action']}/{p['next_action']}")
check("a3.review_passed_verdict",
      p["review"]["state"] == "passed" and p["review"]["verdict_id"] == VERDICT_ID
      and p["review"]["findings_count"] == 3,
      json.dumps(p["review"], ensure_ascii=False))
auth = p["authorization"]
check("a4.authorization_split",
      auth["acting_role"] == "adjudicator" and auth["lease_role"] == "reviewer"
      and auth["lease_required"] is True and auth["fencing_required"] is True,
      json.dumps(auth, ensure_ascii=False))
tc, rc = p["task_contract"], p["role_contract"]
check("a5.task_contract",
      tc["id"] == "TC-T-1797300767880-a0067788" and tc["revision"] == 1 and tc["hash"] == TASK_CONTRACT_HASH,
      json.dumps(tc, ensure_ascii=False))
check("a6.role_contract",
      rc["id"] == "rcl-T-1797300767880-a0067788-adjudicator"
      and rc["revision_id"] == "rcr-T-1797300767880-a0067788-adjudicator-r1"
      and rc["revision"] == 1 and rc["hash"] == ROLE_CONTRACT_HASH
      and rc["skill_id"] == "none" and rc["prompt_template_id"] == "cw.aprime.adjudicator.startup.v1",
      json.dumps({k: rc[k] for k in ("id", "revision_id", "revision", "hash", "skill_id", "prompt_template_id")}, ensure_ascii=False))
ih = p["inbound_handoff"]
check("a7.inbound_handoff",
      ih["handoff_event_id"] == INBOUND_HE and ih["from_role"] == "reviewer"
      and ih["outcome"] == "reviewer_pass" and ih["request_id"] == INBOUND_REQ
      and ih["step_id"] == STEP_ID and ih["matches_current_routing"] is True,
      json.dumps({k: ih[k] for k in ("handoff_event_id", "from_role", "outcome", "request_id", "step_id", "matches_current_routing")}, ensure_ascii=False))
check("a8.no_blockers", p["blocking_conditions"] == [] and p["blocking_reasons"] == [],
      f"blocking_conditions={p['blocking_conditions']} blocking_reasons={p['blocking_reasons']}")

# ---------- b) step gate ----------
show = subprocess.run(["cw", "task", "show", TASK_ID],
                      cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace")
assert show.returncode == 0, f"task show rc={show.returncode}: {show.stderr[:400]}"
(RAW / "a06_task_show.txt").write_text(show.stdout, encoding="utf-8")
import re as _re
prog = _re.search(r"Progress: (\d+)/(\d+)", show.stdout)
check("b1.progress_1_of_1", prog and prog.group(1) == "1" and prog.group(2) == "1",
      prog.group(0) if prog else "no progress line")
step_lines = _re.findall(r"#(\d+) \[(\w+)\] (\S+)", show.stdout)
check("b2.single_step_done",
      len(step_lines) == 1 and step_lines[0][1] == "done" and step_lines[0][2] == "handoff",
      json.dumps(step_lines))
bad_states = [s for s in ("pending", "blocked", "failed") if f"[{s}]" in show.stdout]
check("b3.no_pending_blocked_failed", not bad_states, f"bad_states={bad_states}")

# ---------- c) independence ----------
exec_receipt = json.loads((Path(CANONICAL) / "evidence/T-1797300767880-a0067788/v1/raw/05_register_lease_claim_receipts.json").read_text(encoding="utf-8"))
exec_id = exec_receipt["agent_register"]
rev_manifest = json.loads((Path(CANONICAL) / "evidence/T-1797300767880-a0067788/r1-20261226/review/r90_evidence_manifest.json").read_text(encoding="utf-8"))
rev_id = rev_manifest["reviewer_identity"]
adj_reg = json.loads((RAW / "a01_register_receipt.json").read_text(encoding="utf-8"))
trip = {
    "executor": (exec_id["agent_instance_id"], exec_id["session_id"]),
    "reviewer": (rev_manifest["reviewer_identity"]["agent_instance_id"], rev_manifest["reviewer_identity"]["session_id"]),
    "adjudicator": (IDENTITY_ADJ["agent_instance_id"], IDENTITY_ADJ["session_id"]),
}
check("c1.register_receipts_consistent",
      adj_reg["agent_instance_id"] == IDENTITY_ADJ["agent_instance_id"]
      and adj_reg["session_id"] == IDENTITY_ADJ["session_id"]
      and adj_reg["role"] == "adjudicator",
      json.dumps(trip["adjudicator"]))
check("c2.instances_all_different",
      len({v[0] for v in trip.values()}) == 3, json.dumps({k: v[0] for k, v in trip.items()}))
check("c3.sessions_all_different",
      len({v[1] for v in trip.values()}) == 3, json.dumps({k: v[1] for k, v in trip.items()}))
events = json.loads((RAW / "a04_task_events.json").read_text(encoding="utf-8"))["events"]
ev_by_id = {e["event_id"]: e for e in events}
ev_exec = ev_by_id[25541]
ev_rev_verdict = ev_by_id[25542]
ev_rev_handoff = ev_by_id[25544]
check("c4.daemon_events_match_evidence",
      ev_exec["agent_session_id"] == trip["executor"][1]
      and ev_rev_verdict["agent_session_id"] == trip["reviewer"][1]
      and ev_rev_handoff["agent_session_id"] == trip["reviewer"][1]
      and ev_rev_verdict["role"] == "reviewer" and ev_exec["role"] == "executor",
      f"exec={ev_exec['agent_session_id']} rev={ev_rev_verdict['agent_session_id']} adj={IDENTITY_ADJ['session_id']}")
check("c5.adjudicator_session_not_in_prior_events",
      all(e.get("agent_session_id") != IDENTITY_ADJ["session_id"] for e in events),
      "adjudicator session absent from all prior 15 events")

# ---------- d) reviewer evidence spot-check ----------
r40 = json.loads((Path(CANONICAL) / "evidence/T-1797300767880-a0067788/r1-20261226/review/r40_verdict_handoff_receipt.json").read_text(encoding="utf-8"))
vd = r40["verdict"]
check("d1.r40_verdict_matches_projection",
      vd["verdict_id"] == VERDICT_ID and vd["overall"] == "pass"
      and vd["findings_count"] == 3 and vd["task_event_id"] == ev_rev_verdict["event_id"]
      and vd["request_id"] == "rq-t1797300767880-ho-rev-verdict-1"
      and vd["contract_id"] == "TC-T-1797300767880-a0067788"
      and vd["role_contract_id"] == "rcl-T-1797300767880-a0067788-reviewer",
      json.dumps({k: vd[k] for k in ("verdict_id", "overall", "findings_count", "task_event_id", "request_id")}, ensure_ascii=False))
success_ho = [h for h in r40["handoff_attempts"] if h.get("result") == "SUCCESS"]
check("d2.r40_handoff_success_event",
      len(success_ho) == 1 and success_ho[0]["response"]["event_id"] == ev_rev_handoff["event_id"]
      and success_ho[0]["request_id"] == INBOUND_REQ and success_ho[0]["persisted"] is True
      and success_ho[0]["outcome"] == "reviewer_pass",
      json.dumps({"event_id": success_ho[0]["response"]["event_id"], "request_id": success_ho[0]["request_id"]}))
check("d3.r40_handoff_fields_match_daemon_event",
      success_ho[0]["evidence_path"] == ev_rev_handoff["evidence_path"]
      and success_ho[0]["evidence_hash"].endswith(REVIEWER_MANIFEST_SHA),
      f"evidence_path={success_ho[0]['evidence_path']}")
rel = r40["lease_release"]["final"]
check("d4.reviewer_lease_released_receipt",
      rel["lease_id"] == "L-bbd471329d4c475b" and rel["fencing_counter"] == 4 and rel["status"] == "released",
      json.dumps(rel))
r90_path = Path(CANONICAL) / "evidence/T-1797300767880-a0067788/r1-20261226/review/r90_evidence_manifest.json"
check("d5.r90_manifest_sha256", sha256_file(r90_path) == REVIEWER_MANIFEST_SHA,
      "sha256=" + sha256_file(r90_path))
mismatches = []
for rel_path, expected in rev_manifest["files_sha256"].items():
    fp = r90_path.parent / rel_path
    if not fp.exists() or sha256_file(fp) != expected:
        mismatches.append(rel_path)
check("d6.r90_files_recompute", not mismatches,
      f"{len(rev_manifest['files_sha256'])} files checked, mismatches={mismatches}")
for commit in ("373aff4131da3b00eb62ca9f2fab96f8fbe2ae2b", "30af7ca3257da4737e416e692cbb28cfb830fd2a"):
    gs = subprocess.run(["git", "show", "--name-only", "--format=", commit],
                        cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace")
    files = [ln.strip() for ln in gs.stdout.splitlines() if ln.strip()]
    outside = [f for f in files if not f.startswith("evidence/T-1797300767880-a0067788/")]
    check(f"d7.whitelist_{commit[:8]}", gs.returncode == 0 and files and not outside,
          f"{len(files)} files, outside={outside}")

# ---------- e) executor evidence spot-check ----------
exec_manifest_path = Path(CANONICAL) / "evidence/T-1797300767880-a0067788/v1/manifest.json"
check("e1.executor_manifest_sha256", sha256_file(exec_manifest_path) == EXECUTOR_MANIFEST_SHA,
      "sha256=" + sha256_file(exec_manifest_path))
em = json.loads(exec_manifest_path.read_text(encoding="utf-8"))
mismatches = []
for item in em["files"]:
    fp = Path(CANONICAL) / item["path"]
    if not fp.exists() or sha256_file(fp) != item["sha256"] or fp.stat().st_size != item["bytes"]:
        mismatches.append(item["path"])
check("e2.executor_files_recompute", not mismatches,
      f"{len(em['files'])} files checked, mismatches={mismatches}")
check("e3.executor_handoff_event_evidence",
      ev_exec["evidence_path"] == "evidence/T-1797300767880-a0067788/v1/manifest.json"
      and ev_exec["evidence_hash"] == EXECUTOR_MANIFEST_SHA,
      f"event 25541 evidence_hash={ev_exec['evidence_hash'][:16]}…")

# ---------- f) no active lease ----------
ls = client.call("lease.status", {"task_id": TASK_ID})
(RAW / "a07_lease_status.json").write_text(json.dumps(ls, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
check("f1.lease_status_released",
      ls.get("status") == "released" and ls.get("role") == "reviewer"
      and ls.get("lease_id") == "L-bbd471329d4c475b",
      json.dumps({k: ls.get(k) for k in ("lease_id", "role", "status", "fencing_counter")}, ensure_ascii=False))
addendum = json.loads((Path(CANONICAL) / "evidence/T-1797300767880-a0067788/v1/addendum-governance-receipts.json").read_text(encoding="utf-8"))
er = addendum["lease_release"]
check("f2.executor_lease_released_record",
      er["lease_id"] == "L-61eb8dcd39b87b60" and er["role"] == "executor"
      and er["status"] == "released" and er["fencing_counter"] == 1,
      json.dumps(er, ensure_ascii=False))
check("f3.no_active_lease_blocking", p["blocking_conditions"] == [],
      "projection blocking_conditions empty (an active lease would surface as blocking condition)")

# ---------- g) findings non-blocking rationale ----------
findings = r40["findings_submitted"]
check("g1.three_findings", len(findings) == 3, json.dumps([f["severity"] for f in findings]))
sev = [f["severity"] for f in findings]
check("g2.severities_non_blocking", sev == ["warn", "info", "info"], json.dumps(sev))
results["findings_assessment"] = [
    {
        "index": i + 1,
        "severity": f["severity"],
        "subject": f["subject"],
        "adjudicator_rationale": rationale,
        "blocking": False,
    }
    for i, (f, rationale) in enumerate(zip(findings, [
        "台账 side-record 元数据瑕疵：daemon 权威绑定（task_events 25541 evidence_path=evidence/T-.../v1/manifest.json 且 evidence_hash=7265a388… 与 manifest 实际复算一致）正确，仅 cw_task_commit_led.json 条目 evidence_sha256 误填 handoff-receipt.md 哈希；证据链权威绑定不受影响，非阻断。",
        "raw/05 记录的 lease 请求 role=implementer 与响应 role=executor 不一致已由 Executor 如实记录；daemon 权威事件（25533-25541）与 addendum lease_release 显示租约完整走完 acquire→claim→report→handoff→release 且 role=executor，无治理影响，非阻断。",
        "交接单三处 stale fact（runtime hash/master HEAD/skill_id）已被 Executor 逐条标注并以 daemon 实测为准（handoff-receipt.md §2 对照表 #8、补充 stale facts 节、raw/05 E_CONTRACT_SKILL_MISMATCH resolution），未造成后果；属交接模板改进建议（owner_route=planner），非阻断。",
    ]))
]
results["conclusion"] = "ALL CHECKS PASSED — gates satisfied for adjudicator_accepted"
(RAW / "a08_independent_checks.json").write_text(json.dumps(results, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print("\nALL CHECKS PASSED:", len(results["checks"]), "checks")
