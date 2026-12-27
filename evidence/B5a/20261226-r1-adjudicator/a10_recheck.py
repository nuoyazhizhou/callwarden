"""B5a Adjudicator write-before mutation recheck (read-only against frozen artifacts).

Checks: next-action/governance projection, step status & status tree, authority verdict,
three-rod evidence manifests and every artifact hash, candidate tree HEAD/clean/diff,
identity independence, and raw-token hygiene. Writes only a sanitized receipt inside
this adjudicator evidence directory.
"""

import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

CANONICAL = Path("C:/git_work/callwarden")
CANDIDATE = Path("C:/Users/wanpi/cw-build/b5a-ce92b12e-20261226-r1/callwarden")
EV = CANONICAL / "evidence/B5a/20261226-r1-adjudicator"
TASK_ID = "T-1798334273140-ce92b12e"
STEP_ID = "S-1798334370817-0fefa4a8"
WS_INST = "4baea3ff12c2ea5c"
VERDICT_ID = "V-9a0672fbe912b7f70e918d40"
TC_HASH = "sha256:ab8a734b62c106519a8b62a93aaaae34e10643e6be943d11e8b7609f2b14e52f"
BASELINE = "020d8a49ca5f713ec5c204a9f9d7569d9194bd6c"
HEAD = "aaaa673e33e80383813d67f85badda0cc9864914"
DIFF_SHA = "260d99c61cd74fa9d07e9f91e25493af49f617aeb91f8786c4ad171129c44425"

MANIFESTS = {
    "executor": ("evidence/B5a/20261226-r1/manifest.json",
                 "6bb601e5405235b4a4e2783ae20a7cd57473b83a4359ba4fe5250ed9843d58ad"),
    "reviewer": ("evidence/B5a/20261226-r1-review/manifest.json",
                 "00783f2cd7cbe918471906acea7fd3f5ba4978b3226f4d24ee90a8c55ed679f0"),
    "tester": ("evidence/B5a/20261226-r1-tester/manifest.json",
               "c6200f1e3729e42af55ad4cced8b1849a7bc8311da8d569e27e1cffed010311e"),
}
EXTRA_FROZEN = {
    "docs/reports/review-T-1798334273140-ce92b12e-20261226.md":
        "9447fea06c1f8f35ba4bfa202e8cbb436130789fa6d2ac383e7b8a5a201caac0",
    "evidence/B5a/20261226-r1-tester/AC-B5a.md":
        "a45975b9fb1e652ad3813c8192be1967674758e57546ef09699ee7a8c40a3275",
}

IDENTITIES = {
    "executor": ["wb-exec-b5a-ce92b12e-r1", "inst-wb-exec-b5a-ce92b12e-r1-20261226",
                 "sess-wb-exec-b5a-ce92b12e-r1-20261226"],
    "reviewer": ["wb-rev-b5a-ce92b12e-r1", "inst-wb-rev-b5a-ce92b12e-r1-20261226",
                 "sess-wb-rev-b5a-ce92b12e-r1-20261226"],
}
ADJ_IDENTITY = ["wb-adj-b5a-ce92b12e-r1", "inst-wb-adj-b5a-ce92b12e-r1-20261226",
                "sess-wb-adj-b5a-ce92b12e-r1-20261226"]


def run(cmd, cwd=CANONICAL):
    r = subprocess.run(cmd, cwd=str(cwd), capture_output=True, text=True,
                       encoding="utf-8", errors="replace")
    if r.returncode != 0:
        raise RuntimeError(f"{cmd} rc={r.returncode}: {r.stderr[:400]} {r.stdout[:400]}")
    return r.stdout


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def git(*args):
    return run(["git", *args], cwd=CANDIDATE).strip()


receipt = {"task_id": TASK_ID, "step_id": STEP_ID, "dispatch_id": "DSP-B5A-20261226-04"}

# 1. Daemon projection
proj = json.loads(run(["cw", "task", "next-action", TASK_ID, "--workspace-instance-id", WS_INST, "--json"]))
gp = json.loads(run(["cw", "task", "governance-projection", TASK_ID, "--json"]))
tree = run(["cw", "task", "status-tree", TASK_ID])
receipt["projection"] = {
    "lifecycle_status": proj["lifecycle_status"],
    "workflow_status": proj["workflow_status"],
    "decision": proj["decision"],
    "action": proj["action"],
    "required_role": proj["required_role"],
    "step_id": proj["step_id"],
    "review": proj["review"],
    "blocking_reasons": proj["blocking_reasons"],
    "blocking_conditions": proj["blocking_conditions"],
    "authorization": proj["authorization"],
    "task_contract": proj["task_contract"],
    "role_contract_id": proj["role_contract"]["id"],
    "role_contract_hash": proj["role_contract"]["hash"],
    "inbound_handoff_event_id": proj["inbound_handoff"]["handoff_event_id"],
    "inbound_handoff_outcome": proj["inbound_handoff"]["outcome"],
    "inbound_handoff_matches_current_routing": proj["inbound_handoff"]["matches_current_routing"],
    "next_session": proj["next_session"],
    "assignment_status": proj["assignment_status"],
    "verdicts": gp["verdicts"],
    "review_input_snapshot": gp["review_input_snapshot"],
    "status_tree_summary": {
        "progress": next((l.strip() for l in tree.splitlines() if "Progress:" in l), ""),
        "steps": [l.strip() for l in tree.splitlines() if re.match(r"\s*#\d+ \[", l)],
        "governance_lines": [l.strip() for l in tree.splitlines() if "lifecycle_status:" in l or "workflow_status:" in l or "review:" in l],
    },
}
checks = {}
checks["projection_ready_adjudicate"] = (
    proj["lifecycle_status"] == "review" and proj["workflow_status"] == "adjudication_pending"
    and proj["decision"] == "READY" and proj["action"] == "ADJUDICATE"
    and proj["required_role"] == "adjudicator" and proj["step_id"] is None
    and proj["blocking_reasons"] == [] and proj["blocking_conditions"] == []
)
checks["verdict_same_version_pass"] = (
    proj["review"]["state"] == "passed" and proj["review"]["verdict_id"] == VERDICT_ID
    and proj["review"]["findings_count"] == 2
    and len(gp["verdicts"]) == 1 and gp["verdicts"][0]["verdict_id"] == VERDICT_ID
    and gp["verdicts"][0]["overall"] == "pass"
)
checks["contract_hash_match"] = proj["task_contract"]["hash"] == TC_HASH
checks["lease_role_reviewer"] = proj["authorization"]["lease_role"] == "reviewer"
step_lines = [l.strip() for l in tree.splitlines() if re.match(r"\s*#\d+\s+\[", l)]
checks["status_tree_steps"] = (
    "Progress: 1/1" in tree and len(step_lines) == 1 and step_lines[0].startswith("#0 [done]")
    and not any(s in step_lines[0].lower() for s in ("pending", "blocked", "failed"))
)
checks["snapshot_id_match"] = gp["review_input_snapshot"]["snapshot_id"] == "46215ce184c213c4"

# 2. Evidence manifests and artifacts
all_known_hashes = set()
manifest_data = {}
for role, (rel, declared) in MANIFESTS.items():
    p = CANONICAL / rel
    actual = sha256(p)
    all_known_hashes.add(declared)
    arts = {}
    missing, mismatch, nonregular = [], [], []
    for arel, ahash in json.loads(p.read_text(encoding="utf-8"))["artifacts_sha256"].items():
        all_known_hashes.add(ahash)
        ap = p.parent / arel
        if not ap.is_file() or ap.is_symlink():
            ap = CANONICAL / arel
        if not ap.is_file() or ap.is_symlink():
            missing.append(arel)
            continue
        got = sha256(ap)
        arts[arel] = got
        if got != ahash:
            mismatch.append(arel)
    manifest_data[role] = {
        "path": rel, "artifact_base": "manifest_dir_or_canonical",
        "regular_file": p.is_file() and not p.is_symlink(),
        "declared": declared, "recomputed": actual, "match": actual == declared,
        "artifact_count": len(arts), "artifacts_missing": missing,
        "artifacts_mismatch": mismatch, "artifacts_nonregular": nonregular,
    }
    checks[f"manifest_{role}"] = (actual == declared and not missing and not mismatch)
for rel, declared in EXTRA_FROZEN.items():
    p = CANONICAL / rel
    actual = sha256(p)
    all_known_hashes.add(declared)
    manifest_data[rel] = {"declared": declared, "recomputed": actual,
                          "regular_file": p.is_file() and not p.is_symlink(), "match": actual == declared}
    checks[f"frozen_{Path(rel).name}"] = (actual == declared and p.is_file() and not p.is_symlink())
receipt["evidence_manifests"] = manifest_data

# 3. Candidate tree
cand = {
    "head": git("rev-parse", "HEAD"),
    "branch": git("rev-parse", "--abbrev-ref", "HEAD"),
    "porcelain": git("status", "--porcelain"),
    "diff_sha": run(["git", "diff", f"{BASELINE}..HEAD"], cwd=CANDIDATE) and
                hashlib.sha256(subprocess.run(["git", "diff", f"{BASELINE}..HEAD"],
                               cwd=str(CANDIDATE), capture_output=True).stdout).hexdigest(),
    "lines": int(run(["git", "show", "HEAD:rust_ext/src/daemon/task_collab_lifecycle.rs"], cwd=CANDIDATE).count("\n")),
    "changed_files": git("diff", "--name-only", f"{BASELINE}..HEAD").splitlines(),
}
receipt["candidate_tree"] = cand
checks["candidate_tree"] = (
    cand["head"] == HEAD and cand["branch"] == "candidate/b5a-t1798334273140-ce92b12e"
    and cand["porcelain"] == "" and cand["diff_sha"] == DIFF_SHA
    and cand["lines"] == 2550 and cand["changed_files"] == ["rust_ext/src/daemon/task_collab_lifecycle.rs"]
)

# 4. Independence (compare five fields against executor/reviewer)
exec_id = json.loads((CANONICAL / MANIFESTS["executor"][0]).read_text(encoding="utf-8"))["identity"]
rev_id = json.loads((CANONICAL / MANIFESTS["reviewer"][0]).read_text(encoding="utf-8"))["identity"]
adj_id = dict(zip(["agent_id", "agent_instance_id", "session_id"], ADJ_IDENTITY))
adj_id["model_id"] = "hy4.1-flash"
adj_id["role"] = "adjudicator"
receipt["identity_independence"] = {
    "executor": exec_id, "reviewer": rev_id, "adjudicator_planned": adj_id,
    "all_five_fields_differ_from_executor": all(adj_id[k] != exec_id[k] for k in adj_id),
    "all_five_fields_differ_from_reviewer": all(adj_id[k] != rev_id[k] for k in adj_id),
}
checks["independence"] = (
    receipt["identity_independence"]["all_five_fields_differ_from_executor"]
    and receipt["identity_independence"]["all_five_fields_differ_from_reviewer"]
)

# 5. Raw-token hygiene: no JSON token-key carries a 32+ char hex/urlsafe secret value;
# redacted placeholders and source-code subscripts are allowed.
token_like = []
for d in [CANONICAL / "evidence/B5a/20261226-r1", CANONICAL / "evidence/B5a/20261226-r1-review",
          CANONICAL / "evidence/B5a/20261226-r1-tester"]:
    for f in d.rglob("*"):
        if not f.is_file():
            continue
        txt = f.read_text(encoding="utf-8", errors="replace")
        for m in re.finditer(r'"(?:lease_token|token|raw_token)"\s*:\s*"([^"]+)"', txt):
            v = m.group(1)
            if len(v) >= 32 and re.fullmatch(r"[0-9a-fA-F]+|[A-Za-z0-9_\-]+", v) and v not in all_known_hashes:
                token_like.append(str(f.relative_to(CANONICAL)))
receipt["raw_token_scan"] = {"suspicious_hits": sorted(set(token_like)), "count": len(set(token_like))}
checks["no_raw_token"] = (len(set(token_like)) == 0)

receipt["checks"] = checks
receipt["all_passed"] = all(checks.values()) and receipt["evidence_manifests"]["reviewer"]["artifact_count"] > 0
(EV / "a10_recheck.json").write_text(json.dumps(receipt, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print(json.dumps({"all_passed": receipt["all_passed"], "checks": checks,
                  "artifact_counts": {k: v.get("artifact_count") for k, v in manifest_data.items() if isinstance(v, dict)},
                  "raw_token_scan": receipt["raw_token_scan"]}, ensure_ascii=False, indent=2))
sys.exit(0 if receipt["all_passed"] else 1)
