# -*- coding: utf-8 -*-
"""Single-process governance driver for REQ-05 Adjudicator R1 CRLF remediation.

Flow:
preflight -> task.prompt.compile -> agent.register -> lease.acquire(implementer)
-> task.claim(remediation_step_id=S-12c2653d7b96b119ba4cc528)
-> single-line release.yml edit (CRLF preserved) -> crlf_validate.py
-> manifest.json + mirror to canonical root -> snapshot publish -> task.report
(no changes, explicit snapshot_id, evidence manifest path+hash)
-> whitelist git add + commit -> task.handoff(executor_ready_for_review)
-> finally lease.release -> post-release final projection readback + token-leak scan.

Raw lease token NEVER touches disk, argv, env, stdout/stderr, or evidence.
Never calls apply / close / supersede / step.resolve / SQL; never pushes/tags/publishes release.
"""
from __future__ import annotations

import hashlib
import json
import re
import shutil
import subprocess
import sys
import time
import uuid
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

ROOT = Path(r"C:\Users\wanpi\cw-build\req05-T-1798817233287-3df94e58\callwarden")
CANONICAL = Path(r"C:\git_work\callwarden")
EV_REL = "evidence/REQ05/20270102-exec-crlf-r1"
RUN = ROOT / "evidence" / "REQ05" / "20270102-exec-crlf-r1"
SCRIPTS = RUN / "scripts"
TRUST = CANONICAL / "evidence" / "REQ05" / "20270102-exec-crlf-r1"
LOGS = RUN / "logs"
CW_EXE = r"C:\Users\wanpi\AppData\Roaming\Python\Python314\Scripts\cw.exe"
DB_PATH = r"C:/Users/wanpi/.callwarden/callwarden.db"

DISPATCH_ID = "D-REQ05-3DF94E58-EXEC-CRLF-001"
TASK_ID = "T-1798817233287-3df94e58"
STEP_ID = "S-12c2653d7b96b119ba4cc528"
SOURCE_VERDICT = "V-3e2325866c53650c1b582c7b"
SOURCE_HANDOFF_EVENT = "he-16680bbdfcc9dd6790aa44c8"
WS_ID = 1
WS_INSTANCE = "4baea3ff12c2ea5c"
TC_ID = "TC-T-1798817233287-3df94e58"
TC_REV = 1
TC_HASH = "sha256:5bef31fda2e007120ba446e2e21da93f194ce45967860dcfbfd7cee283ffcc2a"
RCR_ID = "rcr-T-1798817233287-3df94e58-executor-r1"
RC_HASH = "sha256:e438cfdd08ac14866f409e71685743dc03e04603df01718c86b8fed0d5a6b5a1"
BRANCH = "alm/req05-T-1798817233287-3df94e58"
BASELINE_HEAD = "7a3223dab7d1cd5945b8784a7b173b93374bb1fe"
LEASE_ROLE = "implementer"
FIVE = ("agent_id", "agent_instance_id", "session_id", "model_id", "role")

OLD_BYTES = b'(base / "SHA-256SUMS").write_text("\\n".join(sums) + "\\n", encoding="utf-8")'
NEW_BYTES = b'(base / "SHA-256SUMS").write_text("\\n".join(sums) + "\\n", encoding="utf-8", newline="\\n")'

client = HttpDaemonRpcClient()
raw_token = ""
lease_info: dict = {}
contract_claim: dict = {}
manifest: dict = {}
s_ev_rel = f"{EV_REL}/manifest.json"
s_ev_hash = ""
RECEIPTS: dict = {
    "dispatch_id": DISPATCH_ID,
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "source_verdict_id": SOURCE_VERDICT,
    "source_handoff_event_id": SOURCE_HANDOFF_EVENT,
    "mode": "adjudicator_returned_fix_defect_single_process",
}


def now_utc() -> str:
    return datetime.now(timezone.utc).isoformat()


def sha256(path: Path) -> str:
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def scrub(value) -> str:
    text = value if isinstance(value, str) else json.dumps(value, ensure_ascii=False, default=str)
    if raw_token:
        text = text.replace(raw_token, "[REDACTED_LEASE_TOKEN]")
    return text


def log(msg: str) -> None:
    print(f"[REQ05 crlf {datetime.now(timezone.utc).strftime('%H:%M:%S')}Z] {scrub(str(msg))}", flush=True)


def write_json(path: Path, payload) -> str:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(scrub(json.dumps(payload, ensure_ascii=False, indent=2)) + "\n", encoding="utf-8")
    return sha256(path)


def write_text(path: Path, text: str) -> str:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(scrub(text), encoding="utf-8")
    return sha256(path)


def rpc(method: str, params: dict) -> dict:
    p = dict(params)
    if method not in ("task.next_action", "task.prompt.compile", "lease.status", "task.status"):
        p.setdefault("request_id", f"req-req05-crlf-{uuid.uuid4().hex[:12]}")
    resp = client.call(method, p)
    s = scrub(resp)
    if isinstance(resp, dict) and (resp.get("error") or resp.get("status") == "error"):
        raise RuntimeError(f"{method} rejected: {s[:2000]}")
    return resp


def cli(args: list[str], cwd: Path = CANONICAL) -> dict:
    p = subprocess.run([CW_EXE, *args], cwd=str(cwd), capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=240)
    return {"argv": args, "cwd": str(cwd), "returncode": p.returncode,
            "stdout": scrub(p.stdout), "stderr": scrub(p.stderr)}


def cli_projection() -> dict:
    r = cli(["task", "governance-projection", TASK_ID, "--json"])
    if r["returncode"] != 0:
        raise RuntimeError(f"governance-projection rc={r['returncode']}: {r['stderr'][-800:]}")
    return json.loads(r["stdout"])


def check_projection_executor(tag: str) -> dict:
    """Pre-write recheck while holding lease: only task/step(non-null)/contract hashes+revision_id.
    Per dispatch protocol, do NOT assert decision==READY or review.state (lease overlay changes them).
    """
    p = cli_projection()
    g = p.get("governance") or p
    step = p.get("step_id") or g.get("step_id")
    tc = g.get("task_contract") or {}
    rc = g.get("role_contract") or {}
    assert p.get("task_id") == TASK_ID or g.get("task_id") == TASK_ID
    if step is not None:
        assert step == STEP_ID, (tag, step, STEP_ID)
    if tc:
        assert tc.get("hash") == TC_HASH, (tag, tc)
    if rc:
        assert rc.get("hash") == RC_HASH, (tag, rc)
        if rc.get("revision_id"):
            assert rc.get("revision_id") == RCR_ID, (tag, rc)
    write_json(LOGS / f"projection_{tag}.json", p)
    return p


def verify_own_lease() -> dict:
    ls = rpc("lease.status", {"task_id": TASK_ID, "role": LEASE_ROLE})
    assert ls.get("status") == "active", ls
    assert ls.get("lease_id") == lease_info["lease_id"], (ls, lease_info)
    assert ls.get("fencing_counter") == lease_info["fencing_counter"], (ls, lease_info)
    for field in ("agent_id", "session_id", "model_id"):
        assert ls.get(field) == IDENTITY[field], (field, ls)
    assert float(ls["expires_at"]) > time.time(), ls
    return ls


def publish_snapshot() -> tuple[str, dict]:
    p = subprocess.run([CW_EXE, "daemon", "publish", WS_INSTANCE, DB_PATH],
                       cwd=str(CANONICAL), capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=180)
    if p.returncode != 0:
        raise RuntimeError(f"snapshot.publish rc={p.returncode}: {(p.stdout + p.stderr)[-800:]}")
    parsed = json.loads(p.stdout)
    snap = str(parsed.get("snapshot_id") or "").lower()
    assert re.fullmatch(r"[0-9a-f]{16}", snap), parsed
    return snap, parsed


def is_ignored(rel: str) -> bool:
    p = subprocess.run(["git", "check-ignore", "-q", "--", rel], cwd=str(ROOT),
                       capture_output=True, timeout=30)
    return p.returncode == 0


def mirror_evidence() -> list[str]:
    mirrored = []
    for p in sorted(RUN.rglob("*")):
        if p.is_file() and "__pycache__" not in p.parts and not p.name.endswith(".pyc"):
            rel = p.relative_to(ROOT).as_posix()
            assert rel.startswith(EV_REL + "/"), rel
            t = TRUST / p.relative_to(RUN)
            t.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(p, t)
            assert sha256(t) == sha256(p), rel
            mirrored.append(rel)
    return mirrored


def build_manifest() -> dict:
    files = []
    counts = {"committed": 0, "gitignored-on-disk": 0}
    for p in sorted(RUN.rglob("*")):
        if p.is_file() and p.name != "manifest.json" and "__pycache__" not in p.parts and not p.name.endswith(".pyc"):
            rel = p.relative_to(ROOT).as_posix()
            cat = "gitignored-on-disk" if is_ignored(rel) else "committed"
            counts[cat] += 1
            files.append({"path": rel, "sha256": sha256(p), "bytes": p.stat().st_size,
                          "category": cat})
    return {
        "schema": "cw-req05-exec-crlf-r1-manifest/v1",
        "dispatch_id": DISPATCH_ID, "task_id": TASK_ID, "step_id": STEP_ID,
        "source_outcome": "adjudicator_returned",
        "source_verdict_id": SOURCE_VERDICT,
        "source_handoff_event_id": SOURCE_HANDOFF_EVENT,
        "finding_id": "ADJ-R1-1",
        "generated_at_utc": now_utc(),
        "identity": {k: IDENTITY[k] for k in FIVE},
        "lease": {"lease_id": lease_info.get("lease_id"),
                  "fencing_counter": lease_info.get("fencing_counter"),
                  "scope": LEASE_ROLE, "raw_token_in_evidence": False},
        "authority": {"workspace_id": WS_ID, "workspace_instance_id": WS_INSTANCE,
                      "task_contract": {"id": TC_ID, "revision": TC_REV, "hash": TC_HASH},
                      "role_contract": {"revision_id": RCR_ID, "hash": RC_HASH},
                      "contract_claim": contract_claim,
                      "identity_policy": "legacy_identity_v1"},
        "category_definitions": {
            "committed": "Staged and committed in this remediation commit (plus manifest.json itself).",
            "gitignored-on-disk": "Present on disk and mirrored to canonical trust root, not staged.",
            "post-report-receipts": "Written ONLY to canonical trust root mirror after report/commit/handoff/lease.release; candidate manifest.json and committed tree never mutated.",
        },
        "category_counts": counts,
        "files": files,
        "post_report_receipts_in_canonical_mirror": [
            f"{EV_REL}/logs/10_snapshot_publish.json",
            f"{EV_REL}/logs/20_report_receipt.json",
            f"{EV_REL}/manifest_post_commit.json",
            f"{EV_REL}/logs/90_handoff_receipt.json",
            f"{EV_REL}/logs/92_lease_release_redacted.json",
            f"{EV_REL}/logs/95_final_state.json",
            f"{EV_REL}/logs/99_driver_receipt.json",
        ],
    }


def apply_product_edit() -> dict:
    rel_p = ROOT / ".github" / "workflows" / "release.yml"
    raw_before = rel_p.read_bytes()
    before_sha = hashlib.sha256(raw_before).hexdigest()
    assert raw_before.count(b"\r\n") == 391 and raw_before.count(b"\n") == 391, "pre-edit must be pure CRLF (391)"
    assert raw_before.count(OLD_BYTES) == 1 and raw_before.count(NEW_BYTES) == 0
    raw_after = raw_before.replace(OLD_BYTES, NEW_BYTES, 1)
    assert len(raw_after) - len(raw_before) == len(NEW_BYTES) - len(OLD_BYTES)
    assert raw_after.count(b"\r\n") == 391 and raw_after.count(b"\n") == 391
    rel_p.write_bytes(raw_after)
    diff_p = subprocess.run(
        ["git", "diff", "--", ".github/workflows/release.yml"],
        cwd=str(ROOT), capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=60,
    ).stdout
    numstat = subprocess.run(
        ["git", "diff", "--numstat", "--", ".github/workflows/release.yml"],
        cwd=str(ROOT), capture_output=True, text=True, encoding="utf-8", check=True,
    ).stdout.strip()
    assert numstat.split()[:2] == ["1", "1"], numstat
    diff_names = subprocess.run(
        ["git", "diff", "--name-only"], cwd=str(ROOT), capture_output=True, text=True, check=True,
    ).stdout.split()
    assert diff_names == [".github/workflows/release.yml"], diff_names
    return {
        "release_before_worktree_sha256": before_sha,
        "release_after_sha256": sha256(rel_p),
        "release_crlf_count_after": raw_after.count(b"\r\n"),
        "release_bare_lf_after": 0,
        "numstat": numstat,
        "diff_text": diff_p,
    }


def load_or_create_identity() -> dict:
    f = SCRIPTS / "executor_identity.json"
    if f.is_file():
        ident = json.loads(f.read_text(encoding="utf-8"))
    else:
        tag = uuid.uuid4().hex
        ident = {
            "agent_id": "dsh-req05-exec-3df94e58-crlf",
            "agent_instance_id": f"dsh-req05-exec-3df94e58-crlf-inst-{tag[:12]}",
            "session_id": f"sess-dsh-req05-exec-3df94e58-crlf-{tag[:16]}",
            "model_id": "deepseek-harness",
            "role": "executor",
        }
        f.write_text(json.dumps(ident, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    for k in FIVE:
        assert ident.get(k), (k, ident)
    assert ident["agent_instance_id"] and ident["session_id"]
    assert ident["role"] == "executor"
    return ident


IDENTITY = load_or_create_identity()
SESSION_ID = IDENTITY["session_id"]


def scan_token_leaks() -> dict:
    needles = []
    if raw_token:
        needles.append(("full", raw_token.encode("utf-8")))
        needles.append(("prefix16", raw_token[:16].encode("utf-8")))
    scanned = 0
    hits = []
    for base in (RUN, TRUST):
        if not base.exists():
            continue
        for p in base.rglob("*"):
            if p.is_file() and "__pycache__" not in p.parts and not p.name.endswith(".pyc"):
                data = p.read_bytes()
                scanned += 1
                for label, nd in needles:
                    if nd in data:
                        hits.append({"file": str(p), "kind": label})
    return {"files_scanned": scanned, "leak_hits": hits, "passed": not hits}


def main() -> int:
    global raw_token, lease_info, contract_claim, manifest, s_ev_hash
    rc = 1
    report_req = f"req-req05-crlf-{TASK_ID}-report-{uuid.uuid4().hex[:12]}"
    try:
        LOGS.mkdir(parents=True, exist_ok=True)
        # 0. Preflight
        head0 = subprocess.run(["git", "rev-parse", "HEAD"], cwd=str(ROOT), capture_output=True,
                               text=True, check=True).stdout.strip()
        br0 = subprocess.run(["git", "branch", "--show-current"], cwd=str(ROOT), capture_output=True,
                             text=True, check=True).stdout.strip()
        tracked_dirty = subprocess.run(["git", "diff", "--name-only"], cwd=str(ROOT), capture_output=True,
                                       text=True, check=True).stdout.strip()
        assert head0 == BASELINE_HEAD, (head0, BASELINE_HEAD)
        assert br0 == BRANCH, br0
        assert not tracked_dirty, f"unexpected tracked dirty files: {tracked_dirty}"

        st0 = rpc("task.status", {"task_id": TASK_ID, "workspace_instance_id": WS_INSTANCE})
        step_map = {s["step_id"]: s for s in st0.get("steps", [])}
        step0 = step_map[STEP_ID]
        assert step0["action"] == "fix_defect" and step0["target_file"] == ".github/workflows/release.yml"
        meta0 = json.loads(step0["result"])
        assert meta0.get("source_outcome") == "adjudicator_returned"
        assert meta0.get("source_verdict_id") == SOURCE_VERDICT
        assert meta0.get("source_handoff_event_id") == SOURCE_HANDOFF_EVENT
        assert step0["status"] in ("pending", "in_progress"), step0["status"]
        ls0 = rpc("lease.status", {"task_id": TASK_ID, "role": LEASE_ROLE})
        assert ls0.get("status") != "active", ls0
        check_projection_executor("00_preflight")

        # 1. Dynamic contract claim (G3) + register + lease
        bundle = rpc("task.prompt.compile", {"task_id": TASK_ID})
        bcontract = bundle["contract"]
        prompt_hash = bcontract["role_contract_prompt_hash"]
        assert prompt_hash.startswith("sha256:")
        assert bcontract["task_contract_hash"] == TC_HASH
        assert bcontract["role_contract_hash"] == RC_HASH
        assert bcontract["role_contract_revision_id"] == RCR_ID
        contract_claim = {"skill_id": "none", "skill_version": "", "prompt_hash": prompt_hash}
        write_json(LOGS / "00_prompt_contract.json",
                   {"contract": bcontract, "contract_claim": contract_claim})

        reg = rpc("agent.register", {
            "agent_id": IDENTITY["agent_id"],
            "agent_name": "REQ-05 executor CRLF fix_defect (D-REQ05-3DF94E58-EXEC-CRLF-001)",
            "capabilities": ["cw-executor-release-assets-crlf-remediation"],
            "identity": IDENTITY,
        })
        assert reg.get("status") == "registered" or reg.get("agent_id") == IDENTITY["agent_id"], reg
        write_json(LOGS / "01_register_receipt.json",
                   {k: reg.get(k) for k in FIVE + ("status",)})

        lease = rpc("lease.acquire", {
            "task_id": TASK_ID, "role": LEASE_ROLE, "ttl_seconds": 3600,
            "identity": IDENTITY})
        raw_token = lease.get("token") or lease.get("lease_token") or ""
        assert raw_token, f"no token in lease.acquire keys={sorted(lease.keys())}"
        lease_info = {"lease_id": lease.get("lease_id"), "role": lease.get("role"),
                      "scope_requested": LEASE_ROLE,
                      "fencing_counter": lease.get("fencing_counter"),
                      "acquired_at": lease.get("acquired_at"),
                      "expires_at": lease.get("expires_at"), "status": "acquired",
                      "token_sha256": hashlib.sha256(raw_token.encode("utf-8")).hexdigest(),
                      "raw_token_in_evidence": False}
        assert float(lease_info["expires_at"]) > time.time() + 3000, lease_info
        write_json(LOGS / "02_lease_acquire_redacted.json", lease_info)
        RECEIPTS["lease_acquire"] = lease_info
        log(f"LEASE_ACQUIRED lease_id={lease_info['lease_id']} fencing={lease_info['fencing_counter']}")
        verify_own_lease()

        # 2. Claim provenance-bound fix_defect step
        check_projection_executor("pre_claim")
        claim_req = f"req-req05-crlf-{TASK_ID}-claim-{uuid.uuid4().hex[:10]}"
        try:
            claim = rpc("task.claim", {
                "task_id": TASK_ID, "agent_session_id": SESSION_ID, "identity": IDENTITY,
                "lease_token": raw_token, "fencing_counter": lease_info["fencing_counter"],
                "contract_claim": contract_claim, "request_id": claim_req,
                "remediation_step_id": STEP_ID,
            })
        except Exception as claim_exc:
            st_chk = rpc("task.status", {"task_id": TASK_ID, "workspace_instance_id": WS_INSTANCE})
            sm = {s["step_id"]: s for s in st_chk.get("steps", [])}
            if sm.get(STEP_ID, {}).get("status") != "in_progress":
                raise
            claim = {"resumed_already_in_progress": True,
                     "original_claim_error": scrub(str(claim_exc)), "step_id": STEP_ID}
        write_json(LOGS / "03_claim_receipt.json", {"request_id": claim_req, "response": claim})
        assert claim.get("step_id", STEP_ID) == STEP_ID, claim
        assignment_id = claim.get("assignment_id")
        if not assignment_id:
            asg_res = cli(["task", "assignment-status", TASK_ID, "--step-id", STEP_ID, "--json"])
            if asg_res["returncode"] == 0:
                rows = json.loads(asg_res["stdout"]).get("assignments") or []
                own = [r for r in rows if r.get("step_id") == STEP_ID and r.get("status") == "claimed"
                       and r.get("holder_session_id") == SESSION_ID]
                if own:
                    assignment_id = own[0].get("assignment_id")
                    write_json(LOGS / "03_assignment_row.json", own[0])
        RECEIPTS["claim"] = {"request_id": claim_req, "assignment_id": assignment_id,
                             "response": claim}
        check_projection_executor("post_claim")
        log(f"CLAIM_OK step={STEP_ID} assignment={assignment_id}")

        # 3. Edit release.yml only (preserve CRLF) + validate
        edits = apply_product_edit()
        write_text(LOGS / "release-crlf-fix-full.diff", edits["diff_text"])
        write_json(LOGS / "release-sha256.json",
                   {k: v for k, v in edits.items() if k != "diff_text"})
        log(f"EDIT_APPLIED release_sha={edits['release_after_sha256']} numstat={edits['numstat']}")

        val_script = SCRIPTS / "crlf_validate.py"
        p_val = subprocess.run([sys.executable, str(val_script)], cwd=str(ROOT),
                               capture_output=True, text=True, encoding="utf-8", errors="replace",
                               timeout=600)
        write_text(LOGS / "crlf-validation-console.txt",
                   f"argv={[sys.executable, str(val_script)]} cwd={ROOT}\nrc={p_val.returncode}\n\n--- stdout ---\n{p_val.stdout}\n--- stderr ---\n{p_val.stderr}\n")
        if p_val.returncode != 0:
            raise RuntimeError(f"crlf_validate.py failed rc={p_val.returncode}: {p_val.stdout[-2000:]} {p_val.stderr[-1500:]}")
        val_data = json.loads((LOGS / "crlf-validation.json").read_text(encoding="utf-8"))
        assert val_data["all_passed"]
        check_projection_executor("pre_evidence_report")

        # 4. Remediation summary md + clean pycache + manifest + mirror
        pos = val_data["positive_and_control"]["positive_after_native_python"]
        ctl = val_data["positive_and_control"]["control_before_7a3223da_native_python"]
        neg_pass = sum(1 for n in val_data["negatives"] if n["passed"])
        md = f"""# REQ-05 Adjudicator R1 退回整改 — Finding ADJ-R1-1 (SHA-256SUMS LF 硬化)

- dispatch_id: `{DISPATCH_ID}`；task_id: `{TASK_ID}`；fix_defect step_id: `{STEP_ID}`
- source_outcome: `adjudicator_returned`；source verdict: `{SOURCE_VERDICT}`；source handoff event: `{SOURCE_HANDOFF_EVENT}`（event_id 27756）
- 基线 HEAD: `{BASELINE_HEAD}`；分支 `{BRANCH}`；本人全新身份 `agent_id={IDENTITY['agent_id']}`，`agent_instance_id={IDENTITY['agent_instance_id']}`，`session_id={IDENTITY['session_id']}`。
- 唯一产品文件改动：`.github/workflows/release.yml` 第 341 行（`git diff --numstat` = `1  1`；CRLF=391、bare LF=0 保持纯 CRLF）。`docs/daemon-release-assets.md` 与 `ci.yml` 零改动。

## 修改内容（用户裁决路线 A）

- 原：`(base / "SHA-256SUMS").write_text("\\n".join(sums) + "\\n", encoding="utf-8")`
- 改：`(base / "SHA-256SUMS").write_text("\\n".join(sums) + "\\n", encoding="utf-8", newline="\\n")`

显式 `newline="\\n"`（Python 3.10+ 支持，CI 为 3.11）使 Windows/Linux 均写出 LF 清单，消除 Windows 下 GNU `sha256sum -c` 把 `\\r` 计入文件名导致误报失败。

## 验证结果（真实 Git Bash + Windows 本机原样执行，未做任何 LF 后处理）

1. **修改后脚本 Windows 本机原样跑**：`python` rc={pos['run']['returncode']}；`SHA-256SUMS` 原始字节 **CR={pos['sums_cr']} / LF={pos['sums_lf']}**，三行哈希精确匹配；紧接真实 Git Bash `sha256sum -c SHA-256SUMS` rc={pos['gitbash_sha256sum_c_plain']['returncode']}、`sha256sum -c SHA-256SUMS --status` rc={pos['gitbash_sha256sum_c_status']['returncode']}。`lf_postprocessing_applied=False`。
2. **完整 Verify workflow run 块原样在 Git Bash 跑**：`bash.exe -c <verify_run_block>` 整体 rc={val_data['positive_and_control']['positive_full_workflow_run_block_gitbash']['run']['returncode']}（含脚本末尾 `(cd release-assets && sha256sum -c SHA-256SUMS --status)` 原样执行），stdout 含 `SHA-256SUMS verified`。
3. **修复前对照（`7a3223da` 脚本）**：Windows 本机原样跑 python rc={ctl['run']['returncode']}，但 `SHA-256SUMS` 原始字节 **CR={ctl['sums_cr']} / LF={ctl['sums_lf']}**（CRLF），紧接着 Git Bash `sha256sum -c SHA-256SUMS` rc=**{ctl['gitbash_sha256sum_c_plain']['returncode']}**、`--status` rc=**{ctl['gitbash_sha256sum_c_status']['returncode']}**（复现 Tester T4 / ADJ-R1-1 的 CRLF 失败；原始 CRLF 字节保留于 `artifacts/control_before_crlf/SHA-256SUMS`）。
4. **既有 `*` 旁车归一正例**：原始 Git Bash 默认 `*` Windows 旁车上新脚本 rc=0、`sha256sum -c` rc=0（r1 成果不回退）。
5. **负例 {neg_pass}/{len(val_data['negatives'])}**：缺 3 平台资产逐个、空资产、旁车哈希篡改（含 `*` 前缀）、资产字节篡改、空旁车、纯换行旁车、缺旁车、错文件名 —— 全部 rc=1 且无 Traceback。
6. **YAML / 结构 / pin / 守卫**：`yaml.safe_load` PASS；除 Verify run 块外结构与基线完全相等；全部 actions 为 40-hex SHA pin；`macos-latest|macos-1[0-9]` 在 `.github/workflows/` 真实 grep 与 Python re 均 0 命中，注入负探针检出 {val_data['guard']['negative_probe_hits']} 处。未加回 macOS runner。

## 范围与未验证边界（如实披露）

- Finding `ADJ-R1-2`（卡片 description / check_items 的 macOS 字面措辞）`owner_route=planner` 且非阻断：本棒只复查不改，macOS 继续走 AC-05 已声明的替代渠道，绝不加回 macOS runner。
- 远端 GitHub Actions 未触发（无发布/触发授权）；本地为 YAML 结构 + 真实 Git Bash 旁车与原样脚本 dry-run（资产为确定性仿真测试字节，非 CI 编译二进制），未在独立 Linux 主机上重跑（CI `github-release` 运行于 `ubuntu-latest`）。
- T1 真实远端 GitHub Release 发布与下载→校验→放置→`cw daemon ping` 未执行：发布需用户显式授权，Executor 严禁打 tag/推送/触发 workflow/发布 Release；留待授权后由 Tester 补验。未执行 apply/close/supersede/step.resolve。
"""
        write_text(RUN / "steps" / "crlf-remediation.md", md)

        for pc in list(RUN.rglob("__pycache__")):
            shutil.rmtree(pc, ignore_errors=True)
        for pyc in list(RUN.rglob("*.pyc")):
            pyc.unlink(missing_ok=True)

        manifest = build_manifest()
        write_json(RUN / "manifest.json", manifest)
        s_ev_hash = "sha256:" + sha256(RUN / "manifest.json")
        mirrored = mirror_evidence()
        for entry in manifest["files"]:
            assert sha256(CANONICAL / entry["path"]) == entry["sha256"], entry["path"]
        assert sha256(TRUST / "manifest.json") == sha256(RUN / "manifest.json")
        log(f"MANIFEST_READY files={len(manifest['files'])} counts={manifest['category_counts']} hash={s_ev_hash}")

        # 5. Publish snapshot + task.report (NO changes). Post-report receipts go to TRUST only.
        snap, snap_raw = publish_snapshot()
        write_json(TRUST / "logs" / "10_snapshot_publish.json", snap_raw)

        result_text = (
            f"[{TASK_ID}] fix_defect (adjudicator_returned, Finding ADJ-R1-1) FIXED "
            f"(step {STEP_ID}, source verdict {SOURCE_VERDICT}, source handoff {SOURCE_HANDOFF_EVENT}). "
            "Single-line release.yml:341 edit: SHA-256SUMS write_text now passes newline=\"\\n\" "
            "(encoding=\"utf-8\", newline=\"\\n\"), so Windows and Linux both write LF manifest. "
            f"release.yml sha256 before(worktree)={edits['release_before_worktree_sha256']} "
            f"after={edits['release_after_sha256']}; release.yml itself remains pure CRLF (CRLF=391, bare LF=0, numstat=1/1); "
            "docs/daemon-release-assets.md and ci.yml unchanged. "
            "Verification (NO LF postprocessing anywhere): verbatim extracted after-script on Windows Python rc=0, "
            f"SHA-256SUMS raw bytes CR={pos['sums_cr']}/LF={pos['sums_lf']}, real Git Bash sha256sum -c SHA-256SUMS "
            f"(plain and --status) rc=0; entire Verify workflow bash run block verbatim in Git Bash rc=0; "
            f"before-script (7a3223da) control on Windows Python writes CRLF (CR={ctl['sums_cr']}/LF={ctl['sums_lf']}) "
            "and real Git Bash sha256sum -c (plain and --status) rc=1 (reproduces ADJ-R1-1/T4 root cause); "
            "new script on raw Git Bash '*' sidecar rc=0; "
            f"{neg_pass}/{len(val_data['negatives'])} negatives rc=1 with no Traceback; yaml.safe_load + structure equality "
            "except Verify run block + all 40-hex action SHA pins PASS; no-macos guard needle macos-latest|macos-1[0-9] "
            f"0 hits in .github/workflows/ (negative probe detects {val_data['guard']['negative_probe_hits']} injected hits). "
            f"Evidence {s_ev_rel} sha256={s_ev_hash} ({len(mirrored)} files mirrored to canonical root). "
            "LIMITATIONS: remote GitHub Actions CI NOT triggered; local dry-run uses deterministic test bytes; "
            "independent Linux host run not executed (CI github-release runs on ubuntu-latest); T1 real remote Release "
            "publish/download-verify-place-ping NOT done (requires explicit user release authorization, left for Tester); "
            "ADJ-R1-2 macOS card wording is owner_route=planner (non-blocking, macOS not re-added, AC-05 alternative channel); "
            "no apply/close/supersede/step.resolve/push/tag."
        )
        rep = rpc("task.report", {
            "task_id": TASK_ID, "step_id": STEP_ID, "agent_session_id": SESSION_ID,
            "identity": IDENTITY, "workspace_instance_id": WS_INSTANCE,
            "snapshot_id": snap, "summary": result_text, "result": result_text, "success": True,
            "evidence_path": s_ev_rel, "evidence_hash": s_ev_hash,
            "contract_claim": contract_claim, "request_id": report_req,
            "lease_token": raw_token, "fencing_counter": lease_info["fencing_counter"],
        })
        st_after = rpc("task.status", {"task_id": TASK_ID, "workspace_instance_id": WS_INSTANCE})
        report_rec = {
            "request_id": report_req,
            "event_id": rep.get("event_id") or rep.get("report_event_id"),
            "snapshot_id": snap, "evidence_path": s_ev_rel, "evidence_hash": s_ev_hash,
            "response": rep, "task_status_after_report": st_after.get("status"),
            "step_status_after_report": next(
                (s.get("status") for s in st_after.get("steps", []) if s.get("step_id") == STEP_ID), None),
        }
        write_json(TRUST / "logs" / "20_report_receipt.json", report_rec)
        RECEIPTS["report"] = report_rec
        log(f"REPORT_OK status_after={st_after.get('status')} step_status={report_rec['step_status_after_report']}")

        assert report_rec["step_status_after_report"] == "done", st_after
        assert st_after.get("status") == "review", f"unexpected status after report: {st_after.get('status')}"

        # 6. Whitelist git add + commit (exact staged set check)
        git_add = subprocess.run(
            ["git", "add", "--", ".github/workflows/release.yml", EV_REL],
            cwd=str(ROOT), capture_output=True, text=True, timeout=120)
        assert git_add.returncode == 0, git_add.stderr
        staged = subprocess.run(["git", "diff", "--cached", "--name-only"], cwd=str(ROOT),
                                capture_output=True, text=True, check=True).stdout.splitlines()
        expected_staged = {e["path"] for e in manifest["files"] if e["category"] == "committed"} | {s_ev_rel}
        assert set(staged) == expected_staged, (set(staged) ^ expected_staged)
        for s in staged:
            assert s == ".github/workflows/release.yml" or s.startswith(EV_REL + "/"), s
            assert "__pycache__" not in s and not s.endswith(".pyc"), s

        msg = f"[{TASK_ID}] fix SHA-256SUMS newline LF hardening"
        commit_p = subprocess.run(["git", "commit", "-m", msg], cwd=str(ROOT),
                                  capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=120)
        assert commit_p.returncode == 0, f"git commit rc={commit_p.returncode}: {commit_p.stdout} {commit_p.stderr}"
        commit_sha = subprocess.run(["git", "rev-parse", "HEAD"], cwd=str(ROOT), capture_output=True,
                                    text=True, check=True).stdout.strip()
        parent_sha = subprocess.run(["git", "rev-parse", "HEAD^"], cwd=str(ROOT), capture_output=True,
                                    text=True, check=True).stdout.strip()
        assert parent_sha == BASELINE_HEAD, (parent_sha, BASELINE_HEAD)
        show_stat = subprocess.run(["git", "show", "--stat", "--format=fuller", "HEAD"], cwd=str(ROOT),
                                   capture_output=True, text=True, encoding="utf-8", errors="replace", check=True).stdout
        show_names = subprocess.run(["git", "show", "--format=", "--name-only", "HEAD"], cwd=str(ROOT),
                                    capture_output=True, text=True, encoding="utf-8", errors="replace", check=True).stdout.split()
        assert ".github/workflows/release.yml" in show_names and len(show_names) == len(staged)
        RECEIPTS["commit"] = {"commit": commit_sha, "parent": parent_sha, "message": msg,
                              "staged_files": staged, "show_stat": show_stat}
        log(f"COMMIT_OK {commit_sha} (parent {parent_sha})")

        write_json(TRUST / "manifest_post_commit.json", {
            "commit": commit_sha, "parent": parent_sha, "staged_files": staged,
            "show_names": show_names, "show_stat": show_stat,
            "manifest_path": s_ev_rel, "manifest_sha256": s_ev_hash,
            "manifest_sha256_unchanged_check": sha256(RUN / "manifest.json") == s_ev_hash.removeprefix("sha256:"),
            "staged_set_equals_manifest_plus_manifest_json": set(staged) == expected_staged,
        })

        # 7. task.handoff executor_ready_for_review (evidence_path/hash identical to report)
        ho_req = f"req-req05-crlf-{TASK_ID}-handoff-{uuid.uuid4().hex[:10]}"
        ho_reason = (
            f"{result_text} | New commit={commit_sha} (parent={parent_sha}); "
            f"git show --stat files={len(show_names)}; post-commit receipt in canonical mirror {EV_REL}/manifest_post_commit.json"
        )
        ho = rpc("task.handoff", {
            "task_id": TASK_ID, "from_role": "executor",
            "outcome": "executor_ready_for_review", "next_role": "reviewer",
            "next_action": "review_current_step",
            "reason": ho_reason,
            "independence_requirement": "required",
            "request_id": ho_req,
            "step_id": STEP_ID,
            "report_request_id": report_req,
            "evidence_path": s_ev_rel,
            "evidence_hash": s_ev_hash,
            "lease_token": raw_token,
            "fencing_counter": lease_info["fencing_counter"],
            "identity": IDENTITY,
            "contract_claim": contract_claim,
        })
        ho_rec = {"request_id": ho_req, "response": ho,
                  "event_id": ho.get("event_id"), "handoff_event_id": ho.get("handoff_event_id"),
                  "report_request_id": report_req,
                  "evidence_path": s_ev_rel, "evidence_hash": s_ev_hash}
        write_json(TRUST / "logs" / "90_handoff_receipt.json", ho_rec)
        RECEIPTS["handoff"] = ho_rec
        log(f"HANDOFF_OK event_id={ho_rec['event_id']} handoff_event_id={ho_rec['handoff_event_id']}")
        RECEIPTS["status"] = "ok"
        rc = 0
    except Exception as exc:  # noqa: BLE001 fail-closed
        err = {"type": type(exc).__name__, "message": scrub(str(exc))[:3000],
               "generated_at_utc": now_utc()}
        write_json(TRUST / "logs" / "99_driver_error.json", err)
        RECEIPTS["status"] = "error"
        RECEIPTS["error"] = err
        log("CRLF_DRIVER_ERROR " + json.dumps(err, ensure_ascii=False))
        rc = 1
    finally:
        if raw_token:
            try:
                rel = rpc("lease.release", {
                    "task_id": TASK_ID, "role": LEASE_ROLE, "token": raw_token,
                    "identity": IDENTITY,
                    "request_id": f"req-req05-crlf-lease-release-{uuid.uuid4().hex}"})
                rel_rec = {"lease_id": rel.get("lease_id") or lease_info.get("lease_id"),
                           "fencing_counter": rel.get("fencing_counter", lease_info.get("fencing_counter")),
                           "status": rel.get("status") or "released",
                           "released_at": rel.get("released_at") or now_utc(),
                           "token_sha256": lease_info.get("token_sha256"),
                           "raw_token_in_evidence": False}
                write_json(TRUST / "logs" / "92_lease_release_redacted.json", rel_rec)
                RECEIPTS["lease_release"] = rel_rec
                log(f"LEASE_RELEASED lease_id={rel_rec['lease_id']} status={rel_rec['status']}")
            except Exception as exc:  # noqa: BLE001
                write_json(TRUST / "logs" / "93_lease_release_error.json", {
                    "error": {"type": type(exc).__name__, "message": scrub(str(exc))[:600]},
                    "lease_id": lease_info.get("lease_id")})
                RECEIPTS["lease_release_error"] = type(exc).__name__
                log("LEASE_RELEASE_ERROR " + type(exc).__name__)
                rc = 1
        try:
            ls_end = rpc("lease.status", {"task_id": TASK_ID, "role": LEASE_ROLE})
            st_end = rpc("task.status", {"task_id": TASK_ID, "workspace_instance_id": WS_INSTANCE})
            proj_end = cli_projection()
            g_end = proj_end.get("governance") or proj_end
            review_state = (proj_end.get("review") or {}).get("state") or (g_end.get("review") or {}).get("state")
            final_state = {
                "lease_status_readback": ls_end,
                "task_status": {k: st_end.get(k) for k in ("status", "lifecycle_status", "workflow_status")},
                "lifecycle_status": st_end.get("lifecycle_status"),
                "workflow_status": st_end.get("workflow_status"),
                "review_state": review_state,
                "next_role": g_end.get("next_role") or proj_end.get("next_role"),
                "next_action": g_end.get("next_action") or proj_end.get("next_action"),
                "inbound_handoff": g_end.get("inbound_handoff") or proj_end.get("inbound_handoff"),
                "governance_projection": proj_end,
                "manifest_sha256_still_matches_report": (
                    sha256(TRUST / "manifest.json") == s_ev_hash.removeprefix("sha256:")
                    if s_ev_hash and (TRUST / "manifest.json").is_file() else None),
            }
            write_json(TRUST / "logs" / "95_final_state.json", final_state)
            RECEIPTS["final_state"] = {
                "task_status": final_state["task_status"],
                "review_state": review_state,
                "lease_status": ls_end.get("status"),
                "next_role": final_state["next_role"],
                "next_action": final_state["next_action"],
                "inbound_handoff_event_id": (final_state["inbound_handoff"] or {}).get("handoff_event_id"),
            }
            if RECEIPTS.get("status") == "ok":
                assert ls_end.get("status") == "released", ls_end
                assert st_end.get("lifecycle_status") == "review", final_state["task_status"]
                assert st_end.get("workflow_status") == "review_pending", final_state["task_status"]
                assert review_state == "pending", review_state
                assert final_state["manifest_sha256_still_matches_report"] is True
        except Exception as exc:  # noqa: BLE001
            log("FINAL_STATE_ERROR " + type(exc).__name__ + ": " + scrub(str(exc))[:300])
            RECEIPTS["final_state_error"] = scrub(str(exc))[:500]
            rc = 1
        try:
            leak = scan_token_leaks()
            RECEIPTS["token_leak_scan"] = leak
            if not leak["passed"]:
                log("TOKEN_LEAK_SCAN_FAILED count=" + str(len(leak["leak_hits"])))
                rc = 1
        except Exception as exc:  # noqa: BLE001
            log("TOKEN_LEAK_SCAN_ERROR " + type(exc).__name__)
            rc = 1
        write_json(TRUST / "logs" / "99_driver_receipt.json", RECEIPTS)
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
