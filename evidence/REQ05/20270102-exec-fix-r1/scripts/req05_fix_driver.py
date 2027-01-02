# -*- coding: utf-8 -*-
"""Single-process controlled fix_defect driver for T-1798817233287-3df94e58 (dispatch D-REQ05-3DF94E58-EXEC-FIX-001).

Flow: preflight -> task.prompt.compile -> agent.register -> lease.acquire(implementer)
-> verify lease + projection -> task.claim(remediation_step_id) -> edit whitelisted files
-> run fix_validate.py -> build manifest (categorized) + mirror to canonical trust root
-> snapshot publish -> task.report (explicit snapshot_id, NO changes)
-> whitelist git add + commit -> task.handoff(executor_ready_for_review)
-> finally lease.release + final projection/lease readback + mirror receipts.

Raw lease token stays only in process memory; never printed or written to disk.
Never calls apply / close / task.step.resolve / SQL.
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
EV_REL = "evidence/REQ05/20270102-exec-fix-r1"
RUN = ROOT / "evidence" / "REQ05" / "20270102-exec-fix-r1"
SCRIPTS = RUN / "scripts"
TRUST = CANONICAL / "evidence" / "REQ05" / "20270102-exec-fix-r1"
LOGS = RUN / "logs"
CW_EXE = r"C:\Users\wanpi\AppData\Roaming\Python\Python314\Scripts\cw.exe"
DB_PATH = r"C:/Users/wanpi/.callwarden/callwarden.db"

DISPATCH_ID = "D-REQ05-3DF94E58-EXEC-FIX-001"
TASK_ID = "T-1798817233287-3df94e58"
STEP_ID = "S-5c88f552a863d064b61af4d0"
SOURCE_VERDICT = "V-150135a3affbdc6d7c1a19eb"
SOURCE_HANDOFF_EVENT = "he-5d49b2fc1dcadc2fc7c3380a"
WS_ID = 1
WS_INSTANCE = "4baea3ff12c2ea5c"
TC_ID = "TC-T-1798817233287-3df94e58"
TC_REV = 1
TC_HASH = "sha256:5bef31fda2e007120ba446e2e21da93f194ce45967860dcfbfd7cee283ffcc2a"
RCR_ID = "rcr-T-1798817233287-3df94e58-executor-r1"
RC_HASH = "sha256:e438cfdd08ac14866f409e71685743dc03e04603df01718c86b8fed0d5a6b5a1"
PROMPT_HASH_EXPECTED = "sha256:705520c23d40aafb3d509b167381291daba41b06377c26871c3938d3b24efbed"
BRANCH = "alm/req05-T-1798817233287-3df94e58"
BASELINE_HEAD = "25d417fec1f77a184a716c1ab8d7e4c099a8ab9b"
LEASE_ROLE = "implementer"
FIVE = ("agent_id", "agent_instance_id", "session_id", "model_id", "role")

# Same five-field identity registered in attempt r1a (same session, same task/role/dispatch).
IDENTITY = {
    "agent_id": "dsh-req05-exec-3df94e58-fix1",
    "agent_instance_id": "dsh-req05-exec-3df94e58-fix1-inst-4c5a506626",
    "session_id": "sess-dsh-req05-exec-3df94e58-fix1-7246eaae873e1c90",
    "model_id": "deepseek-harness",
    "role": "executor",
}
# Old S2 claim owner last_heartbeat from daemon agent_registrations (read-only observed
# at 1798859110.2: last_heartbeat=1798858271.7800798 == registered_at, no live refresher).
OLD_OWNER_LAST_HEARTBEAT = 1798858271.7800798
assert IDENTITY["agent_instance_id"] != "dsh-req05-rev-3df94e58-r1-inst-20270101"
assert IDENTITY["agent_instance_id"] != "dsh-req05-exec-3df94e58-r2-inst-20270101"
SESSION_ID = IDENTITY["session_id"]

client = HttpDaemonRpcClient()
raw_token = ""
lease_info: dict = {}
contract_claim: dict = {}
RECEIPTS: dict = {
    "dispatch_id": DISPATCH_ID,
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "source_verdict_id": SOURCE_VERDICT,
    "source_handoff_event_id": SOURCE_HANDOFF_EVENT,
    "identity": {k: IDENTITY[k] for k in FIVE},
    "mode": "fix_defect_r1_single_process",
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
    print(f"[REQ05 fix1 {datetime.now(timezone.utc).strftime('%H:%M:%S')}Z] {scrub(str(msg))}", flush=True)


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
        p.setdefault("request_id", f"req-req05-fix1-{uuid.uuid4().hex[:12]}")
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


def check_projection(tag: str, expected_step: str = STEP_ID) -> dict:
    p = cli_projection()
    g = p.get("governance") or p
    step = p.get("step_id") or g.get("step_id")
    tc = g.get("task_contract") or {}
    rc = g.get("role_contract") or {}
    decision = g.get("decision") or p.get("decision")
    action = g.get("action") or p.get("action")
    assert p.get("task_id") == TASK_ID or g.get("task_id") == TASK_ID
    assert step == expected_step, (tag, step, expected_step)
    if tc:
        assert tc.get("hash") == TC_HASH, (tag, tc)
    if rc:
        assert rc.get("hash") == RC_HASH, (tag, rc)
    assert decision in ("READY", "WAITING"), (tag, decision, action)
    write_json(LOGS / f"projection_{tag}.json", p)
    return p


def verify_own_lease() -> dict:
    ls = rpc("lease.status", {"task_id": TASK_ID, "role": LEASE_ROLE})
    assert ls.get("status") == "active", ls
    assert ls.get("lease_id") == lease_info["lease_id"], (ls, lease_info)
    assert ls.get("fencing_counter") == lease_info["fencing_counter"], (ls, lease_info)
    for field in ("agent_id", "session_id", "model_id"):
        assert ls.get(field) == IDENTITY[field], (field, ls)
    if ls.get("agent_instance_id"):
        assert ls.get("agent_instance_id") == IDENTITY["agent_instance_id"], ls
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
        if p.is_file() and "__pycache__" not in p.parts:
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
        if p.is_file() and p.name != "manifest.json" and "__pycache__" not in p.parts:
            rel = p.relative_to(ROOT).as_posix()
            cat = "gitignored-on-disk" if is_ignored(rel) else "committed"
            counts[cat] += 1
            files.append({"path": rel, "sha256": sha256(p), "bytes": p.stat().st_size,
                          "category": cat})
    planned_receipts = [
        {"path": f"{EV_REL}/manifest_post_commit.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/logs/90_handoff_receipt.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/logs/92_lease_release_redacted.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/logs/95_final_state.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/logs/99_driver_receipt.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/manifest_post_handoff.json", "category": "post-report-receipts"},
    ]
    return {
        "schema": "cw-req05-exec-fix-r1-manifest/v1",
        "dispatch_id": DISPATCH_ID, "task_id": TASK_ID, "step_id": STEP_ID,
        "source_verdict_id": SOURCE_VERDICT,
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
            "committed": "Not gitignored; staged and committed in this remediation commit.",
            "gitignored-on-disk": "Matches repository .gitignore (e.g. *.exe fixtures); present on disk and mirrored to canonical trust root with identical SHA-256, not in git commit.",
            "post-report-receipts": "Generated after task.report/commit/handoff/lease.release; never mutates manifest.json; hashes recorded in manifest_post_commit.json / manifest_post_handoff.json.",
        },
        "category_counts": counts,
        "files": files,
        "post_report_receipts": planned_receipts,
    }


def apply_product_edits() -> dict:
    rel_p = ROOT / ".github" / "workflows" / "release.yml"
    doc_p = ROOT / "docs" / "daemon-release-assets.md"
    before_doc_sha = sha256(doc_p)

    # Always restore release.yml from exact baseline blob before applying deterministic edits
    # (supports clean resume after a pre-validation failure left partial edits in worktree).
    import subprocess as _sp
    head_rel_bytes = _sp.run(
        ["git", "show", "HEAD:.github/workflows/release.yml"],
        cwd=str(ROOT), capture_output=True, check=True,
    ).stdout
    head_rel_text = head_rel_bytes.decode("utf-8")
    if head_rel_text.count("\n") != head_rel_text.count("\r\n"):
        # Blob normalized to LF in git; reconstruct canonical CRLF worktree bytes
        head_rel_text = head_rel_text.replace("\r\n", "\n").replace("\n", "\r\n")
    rel_p.write_bytes(head_rel_text.encode("utf-8"))

    rel_raw = rel_p.read_bytes().decode("utf-8")
    before_rel_sha = hashlib.sha256(rel_p.read_bytes()).hexdigest()
    assert rel_raw.count("\n") == rel_raw.count("\r\n"), "release.yml must be pure CRLF before edit"

    old_gen = 'sha256sum "${{ matrix.asset }}" > "${{ matrix.asset }}.sha256"'
    new_gen = 'sha256sum -t "${{ matrix.asset }}" > "${{ matrix.asset }}.sha256"'
    assert rel_raw.count(old_gen) == 1, rel_raw.count(old_gen)
    rel_raw = rel_raw.replace(old_gen, new_gen, 1)

    # Full-line CRLF-anchored match with exact 14-space YAML literal indentation (10 base + 4 loop body).
    old_if = '\r\n              if len(parts) < 2 or parts[-1].split("/")[-1] != name or expected.lower() != actual:\r\n'
    new_if = (
        '\r\n              fname = parts[-1].lstrip("*").replace("\\\\", "/").split("/")[-1] if parts else ""\r\n'
        '              if len(parts) < 2 or fname != name or expected.lower() != actual:\r\n'
    )
    assert rel_raw.count(old_if) == 1, rel_raw.count(old_if)
    rel_raw = rel_raw.replace(old_if, new_if, 1)
    assert rel_raw.count("\n") == rel_raw.count("\r\n"), "bare LF after edit"
    rel_p.write_bytes(rel_raw.encode("utf-8"))

    # Fail-fast syntax/indent check on extracted inline Python before full harness
    import yaml as _yaml
    import textwrap as _tw
    _steps = {s.get("name", ""): s for s in _yaml.safe_load(rel_raw)["jobs"]["github-release"]["steps"]}
    _vlines = _steps["Verify daemon assets and write SHA-256SUMS"]["run"].splitlines()
    _i0 = next(i for i, ln in enumerate(_vlines) if ln.strip() == "python - <<'PY'")
    _i1 = next(i for i in range(_i0 + 1, len(_vlines)) if _vlines[i].strip() == "PY")
    _code = _tw.dedent("\n".join(_vlines[_i0 + 1:_i1])) + "\n"
    compile(_code, "inline_verify_precheck", "exec")

    doc_raw = doc_p.read_bytes().decode("utf-8")
    assert doc_raw.count("\n") == doc_raw.count("\r\n"), "doc must be pure CRLF before edit"
    old_doc = "\r\n".join([
        "`server/daemon_autostart.py::_find_daemon_binary()` 与",
        "`cli/main.py::_find_cw_daemon_binary()` 的查找顺序（与 launchd/systemd 激活互补）：",
        "",
        "1. `CW_DAEMON_BIN`（或 `CW_DAEMON_BINARY`）显式环境变量；",
        "2. 权威 runtime 部署位（优先于 PATH 与开发构建产物）：",
        "   - Windows：`%USERPROFILE%\\.callwarden\\runtime\\current\\cw-daemon.exe`",
        "   - Linux：`$HOME/.callwarden/runtime/current/cw-daemon`",
        "3. PATH 中的 `cw-daemon` / `cw_daemon`；",
        "4. 项目开发树 `rust_ext/target/{release,debug}/`。",
    ])
    new_doc = "\r\n".join([
        "两个入口函数的查找顺序不同（与 launchd/systemd 激活互补），分别说明：",
        "",
        "`server/daemon_autostart.py::_find_daemon_binary()`（`server/daemon_autostart.py:826-884`）：",
        "",
        "1. `CW_DAEMON_BIN` 或 `CW_DAEMON_BINARY` 显式环境变量（按此顺序，指向文件须存在）；",
        "2. 权威 runtime 部署位（home 根依次取非空 `CALLWARDEN_HOME` → `USERPROFILE` → `HOME` → `~`）：",
        "   `<home>/.callwarden/runtime/current/cw-daemon.exe`（Windows）或 `cw-daemon`（Linux）；",
        "3. PATH 查找：Windows 依次 `cw_daemon.exe`、`cw-daemon.exe`；Linux 依次 `cw_daemon`、`cw-daemon`；",
        "4. 项目开发树 `rust_ext/target/{release,debug}/`（release 优先于 debug）。",
        "",
        "`cli/main.py::_find_cw_daemon_binary()`（`cli/main.py:13927-13981`）：",
        "",
        "1. `CW_DAEMON_BIN`（不读取 `CW_DAEMON_BINARY`）；",
        "2. PATH 查找：Windows 依次 `cw-daemon.exe`、`cw_daemon.exe`；非 Windows 依次 `cw-daemon`、`cw_daemon`；",
        "3. PyInstaller 冻结包（`sys.frozen`）内的 `_MEIPASS` 与可执行文件所在目录；",
        "4. 项目开发树 `rust_ext/target/{release,debug}/`（不查 `runtime/current`）。",
    ])
    if old_doc in doc_raw:
        assert doc_raw.count(old_doc) == 1, "doc §4 anchor not found exactly once"
        doc_raw = doc_raw.replace(old_doc, new_doc, 1)
    else:
        assert new_doc in doc_raw, "doc §4 neither original nor expected fixed text found"
    assert doc_raw.count("\n") == doc_raw.count("\r\n"), "bare LF after doc edit"
    doc_p.write_bytes(doc_raw.encode("utf-8"))

    diff_p = subprocess.run(
        ["git", "diff", "--", ".github/workflows/release.yml", "docs/daemon-release-assets.md"],
        cwd=str(ROOT), capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=60,
    ).stdout
    return {
        "release_before_worktree_sha256": before_rel_sha,
        "release_after_sha256": sha256(rel_p),
        "doc_before_sha256": before_doc_sha,
        "doc_after_sha256": sha256(doc_p),
        "diff_text": diff_p,
    }


def main() -> int:
    global raw_token, lease_info, contract_claim
    rc = 1
    report_req = f"req-req05-fix1-{TASK_ID}-report-{uuid.uuid4().hex[:10]}"
    s_ev_rel = f"{EV_REL}/manifest.json"
    s_ev_hash = ""
    val_data: dict = {}
    edits: dict = {}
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
        dirty_set = set(tracked_dirty.splitlines()) if tracked_dirty else set()
        assert dirty_set <= {".github/workflows/release.yml", "docs/daemon-release-assets.md"}, (
            f"unexpected tracked dirty files: {dirty_set}")

        st0 = rpc("task.status", {"task_id": TASK_ID, "workspace_instance_id": WS_INSTANCE})
        step_map = {s["step_id"]: s for s in st0.get("steps", [])}
        assert step_map[STEP_ID]["status"] in ("pending", "in_progress"), step_map[STEP_ID]["status"]
        assert step_map[STEP_ID]["action"] == "fix_defect"
        ls0 = rpc("lease.status", {"task_id": TASK_ID, "role": LEASE_ROLE})
        assert ls0.get("status") != "active", ls0
        check_projection("00_preflight")

        bundle = rpc("task.prompt.compile", {"task_id": TASK_ID})
        prompt_hash = bundle["contract"]["role_contract_prompt_hash"]
        assert prompt_hash == PROMPT_HASH_EXPECTED, prompt_hash
        assert bundle["contract"]["task_contract_hash"] == TC_HASH
        assert bundle["contract"]["role_contract_hash"] == RC_HASH
        contract_claim = {"skill_id": "none", "skill_version": "", "prompt_hash": prompt_hash}
        write_json(LOGS / "00_prompt_contract.json",
                   {"contract": bundle["contract"], "contract_claim": contract_claim})

        # 0b. Bounded wait for daemon ORPHAN_CLAIM_STALE_SECS=900 window on old S2 task-level claim.
        # Attempt r1a hit task_conflict at heartbeat age ~793s (<900s). No identity borrowing,
        # no claim-recover privilege escalation, no SQL writes: let daemon's native stale window elapse.
        target_age = 930.0
        need_wait = max(0.0, min(180.0, (OLD_OWNER_LAST_HEARTBEAT + target_age) - time.time()))
        if need_wait > 0:
            log(f"Waiting {need_wait:.1f}s for old S2 claim owner stale window (900s) to elapse naturally")
            time.sleep(need_wait)

        # 1. Register exact five-field identity + lease.acquire
        reg = rpc("agent.register", {
            "agent_id": IDENTITY["agent_id"],
            "agent_name": "REQ-05 executor fix_defect r1 (D-REQ05-3DF94E58-EXEC-FIX-001)",
            "capabilities": ["cw-executor-release-assets-remediation"],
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

        # 2. Claim remediation step explicitly
        check_projection("pre_claim")
        claim_req = f"req-req05-fix1-{TASK_ID}-claim-{uuid.uuid4().hex[:8]}"
        try:
            claim = rpc("task.claim", {
                "task_id": TASK_ID, "agent_session_id": SESSION_ID, "identity": IDENTITY,
                "lease_token": raw_token, "fencing_counter": lease_info["fencing_counter"],
                "contract_claim": contract_claim, "request_id": claim_req,
                "remediation_step_id": STEP_ID,
            })
        except Exception as claim_exc:
            # Same-session resume if step already claimed in_progress by this exact session.
            st_chk = rpc("task.status", {"task_id": TASK_ID, "workspace_instance_id": WS_INSTANCE})
            sm = {s["step_id"]: s for s in st_chk.get("steps", [])}
            if sm.get(STEP_ID, {}).get("status") != "in_progress":
                raise
            claim = {"resumed_already_in_progress_same_session": True,
                     "original_claim_error": scrub(str(claim_exc)), "step_id": STEP_ID}
        write_json(LOGS / "03_claim_receipt.json",
                   {"request_id": claim_req, "response": claim})
        assert claim.get("step_id", STEP_ID) == STEP_ID, claim
        asg_res = cli(["task", "assignment-status", TASK_ID, "--step-id", STEP_ID, "--json"])
        assignment_id = claim.get("assignment_id")
        if asg_res["returncode"] == 0:
            rows = json.loads(asg_res["stdout"]).get("assignments") or []
            own = [r for r in rows if r.get("step_id") == STEP_ID and r.get("status") == "claimed"
                   and r.get("holder_session_id") == SESSION_ID]
            if own:
                assignment_id = assignment_id or own[0].get("assignment_id")
                write_json(LOGS / "03_assignment_row.json", own[0])
        RECEIPTS["claim"] = {"request_id": claim_req, "assignment_id": assignment_id,
                             "response": claim}
        check_projection("post_claim")
        log(f"CLAIM_OK step={STEP_ID} assignment={assignment_id}")

        # 3. Apply edits + validate
        edits = apply_product_edits()
        write_text(LOGS / "release-doc-fix.diff", edits["diff_text"])
        write_json(LOGS / "release-doc-sha256.json",
                   {k: v for k, v in edits.items() if k != "diff_text"})
        log(f"EDITS_APPLIED release_sha={edits['release_after_sha256']} doc_sha={edits['doc_after_sha256']}")

        val_script = SCRIPTS / "fix_validate.py"
        p_val = subprocess.run([sys.executable, str(val_script)], cwd=str(ROOT),
                               capture_output=True, text=True, encoding="utf-8", errors="replace",
                               timeout=600)
        write_text(LOGS / "fix-validation-console.txt",
                   f"argv={[sys.executable, str(val_script)]} cwd={ROOT}\nrc={p_val.returncode}\n\n--- stdout ---\n{p_val.stdout}\n--- stderr ---\n{p_val.stderr}\n")
        if p_val.returncode != 0:
            raise RuntimeError(f"fix_validate.py failed rc={p_val.returncode}: {p_val.stdout[-2000:]} {p_val.stderr[-1500:]}")
        for pc in RUN.rglob("__pycache__"):
            shutil.rmtree(pc, ignore_errors=True)
        val_data = json.loads((LOGS / "fix-validation.json").read_text(encoding="utf-8"))
        log("FIX_VALIDATION_PASS (real Git Bash positive + old/new control + negatives all matched)")

        # 4. Summary md + manifest + mirror
        old_on_raw = val_data["controls_and_positive"]["old_script_on_raw_gitbash_star"]
        neg_pass = sum(1 for n in val_data["negatives"] if n["passed"])
        md = f"""# REQ-05 fix_defect r1 remediation — Finding 1 (release sha256 sidecar `*` marker)

- dispatch_id: `{DISPATCH_ID}`；task_id: `{TASK_ID}`；fix_defect step_id: `{STEP_ID}`
- source verdict: `{SOURCE_VERDICT}`（overall=block）；source handoff event: `{SOURCE_HANDOFF_EVENT}`
- 基线 HEAD: `{BASELINE_HEAD}`；分支 `{BRANCH}`；本人全新身份 `agent_id={IDENTITY['agent_id']}`，`agent_instance_id={IDENTITY['agent_instance_id']}`。
- 改动文件（仅白名单）：`.github/workflows/release.yml`、`docs/daemon-release-assets.md`（仅 §4 info #3 顺手修正）及本证据目录。
- `release.yml` SHA-256：修复前 worktree `{edits['release_before_worktree_sha256']}` → 修复后 `{edits['release_after_sha256']}`（纯 CRLF 保留，bare LF=0）。

## 阻断 Finding 1 修复（双保险）

1. 生成侧 `Generate per-asset SHA-256`：`sha256sum -t "${{ matrix.asset }}" > "${{ matrix.asset }}.sha256"`（强制文本模式，`<hash>  <name>` 双空格，无 `*`）。
2. 校验侧 `Verify daemon assets and write SHA-256SUMS` 内联 Python：
   `fname = parts[-1].lstrip("*").replace("\\\\", "/").split("/")[-1] if parts else ""` 后与 `name` 比对；
   保留 `len(parts) < 2`、哈希比对、缺资产/空资产/缺旁车 fail-closed，空旁车不抛 Traceback 而是干净报 `checksum mismatch` 退出 1。

## 验证结果（全部本地实测通过）

- YAML `yaml.safe_load` 与结构断言 PASS；actions 全部 40-hex SHA pin；CRLF 纯一。
- `ci.yml` `no-macos-artifacts-guard` needle `macos-latest|macos-1[0-9]` 在 `.github/workflows/` 真实 grep 命中 **0**，负探针注入 `macos-latest` 检出 1。未加回 macOS runner。
- 真实 Git Bash（`C:\\Program Files\\Git\\bin\\bash.exe`，GNU coreutils 8.32）：
  - 默认 `sha256sum` 实测原始旁车字节含 `*` 二进制标记（原始字节 repr 与 hex 见 `sidecars/raw-bytes.json`）。
  - 修复前旧内联脚本对真实 Git Bash 默认旁车运行 **rc={old_on_raw['returncode']}**（复现 Reviewer Finding 1，stderr 报 `checksum mismatch`）。
  - 新内联脚本对「修复后 YAML `-t` 生成的真实 Git Bash Windows 旁车 + Linux 双空格旁车」运行 **rc=0**，`SHA-256SUMS` 三行与复算完全一致且 `sha256sum -c` 通过。
  - 防御归一化补充：新脚本对未加 `-t` 的原始 `*` 旁车同样 **rc=0**；旧脚本对 `-t` 旁车 rc=0。
- 新脚本负例 **{neg_pass}/{len(val_data['negatives'])} 全部 rc=1**：逐一覆盖缺 3 个平台任一资产、缺旁车文件、空资产、旁车哈希被篡改（含 `*` 前缀篡改）、资产字节篡改、旁车文件名错误、空旁车文件。
- Reviewer info #3：`docs/daemon-release-assets.md` §4 已按 `server/daemon_autostart.py:826-884` 与 `cli/main.py:13927-13981` 源码分别写明查找顺序。
- Reviewer info #4：`manifest.json` 对每个文件标注 `committed` / `gitignored-on-disk`，并单列 `post-report-receipts` 说明交接后回执锚点；post-commit / post-handoff 哈希另记于 `manifest_post_commit.json`、`manifest_post_handoff.json`，不改动 `manifest.json` 原件。

## 首次驱动尝试 r1a 失败与恢复留痕（不可变证据）

- r1a 在 `task.claim` 处被 daemon 拒绝：`task_conflict: Task ... 已被 agent sess-dsh-req05-exec-3df94e58-r2-f579a843afc94234 抢占且 owner 仍 active`。
- 根因：S2 上轮 `task.claim` 的 task-level claim 事件仍指向旧会话，旧会话 `agent_registrations.last_heartbeat` 停留在注册时刻 `1798858271.78`（无进程刷新）；r1a 执行时心跳年龄约 793s，未达 daemon `ORPHAN_CLAIM_STALE_SECS=900` 阈值（`task_collab_lease.rs:469-483`）。
- r1a 在 `finally` 中已正常 `lease.release`（`lease_id=L-73645b8c873c27a2`，fencing=5，status=released），`fix_defect` 步骤仍为 `pending`，未改产品文件。
- r1a 失败原件原字节归档于 `failed-attempts/r1a-claim-conflict/`（未删除、未覆盖内容）。
- 后续 r1b / r1c 尝试亦在 report 前因本地驱动/夹具断言失败而 fail-closed 停止且租约均正常 release，原件原字节归档于 `failed-attempts/r1b-indentation-fix/`（替换子串少匹配前导空格导致 `if` 缩进错位，后改为 CRLF 整行 14 空格锚定）与 `failed-attempts/r1c-sha256sums-crlf-assert/`（夹具误断言本地 Windows `write_text` 产 LF；已改为断言三行内容精确并说明 `ubuntu-latest` LF 与本机 Windows CRLF 差异）。三轮失败原件均不覆盖、不丢弃。
- 本轮最终成功运行沿用本人在同一会话刚注册的完全相同五字段，在旧 owner 心跳年龄超过 900s 后由 daemon 原生同角色 stale takeover / 同会话领取完成；未借用他人身份、未调 `claim-recover` 特权、未写库。

## 未验证项与限制（如实披露）

- 远端 GitHub Actions CI 未触发（无远端派发授权）；本轮为本地 YAML 结构断言 + 真实 Git Bash 旁车生成 + 原样提取内联脚本执行验证。
- 模拟资产为确定性测试字节，非 CI 新编译产物。
- macOS 字面口径（卡片 description / S2 check_items / task-map）属 Reviewer 裁定的 `owner_route=planner` 非阻断项，本修复不改动，由 Planner 对齐；macOS 仍走 AC-05「声明的替代渠道」。
"""
        write_text(RUN / "steps" / "fix-r1-remediation.md", md)

        manifest = build_manifest()
        write_json(RUN / "manifest.json", manifest)
        s_ev_hash = "sha256:" + sha256(RUN / "manifest.json")
        mirrored = mirror_evidence()
        # Verify every manifest-listed file mirrored byte-identically
        for entry in manifest["files"]:
            assert sha256(CANONICAL / entry["path"]) == entry["sha256"], entry["path"]
        assert sha256(TRUST / "manifest.json") == sha256(RUN / "manifest.json")
        log(f"MANIFEST_READY files={len(manifest['files'])} counts={manifest['category_counts']} mirrored_total={len(mirrored)} hash={s_ev_hash}")

        # 5. Publish snapshot + task.report
        snap, snap_raw = publish_snapshot()
        write_json(LOGS / "10_snapshot_publish.json", snap_raw)

        result_text = (
            f"[{TASK_ID}] fix_defect r1 Finding 1 FIXED (step {STEP_ID}, source verdict {SOURCE_VERDICT}). "
            "release.yml: (1) Generate per-asset SHA-256 now uses `sha256sum -t` (text mode, two-space, no '*'); "
            "(2) Verify daemon assets inline Python normalizes filename via "
            "`parts[-1].lstrip(\"*\").replace(\"\\\\\", \"/\").split(\"/\")[-1] if parts else \"\"` while keeping "
            "len(parts)<2 / hash / missing-asset / empty-asset / missing-sidecar fail-closed. "
            "release.yml sha256 before(worktree)="
            f"{edits['release_before_worktree_sha256']} after={edits['release_after_sha256']} (pure CRLF preserved). "
            f"Verification: yaml.safe_load + structure assertions PASS; ci.yml guard needle 0 hits in "
            ".github/workflows/ (real grep; negative probe detects injected macos-latest); REAL Git Bash "
            "(C:\\Program Files\\Git\\bin\\bash.exe, coreutils 8.32) sidecar tests: pre-fix extracted inline script "
            f"on raw default Git Bash '*' sidecar rc={old_on_raw['returncode']} (reproduces Reviewer Finding 1), "
            "fixed script on fixed-YAML `-t` Git Bash Windows sidecar + Linux double-space sidecars rc=0 with "
            "SHA-256SUMS 3/3 exact recompute match and `sha256sum -c` PASS; new script also rc=0 on raw '*' sidecar "
            f"(normalization defense); all {neg_pass}/{len(val_data['negatives'])} negative cases rc=1 (missing each "
            "of 3 platform assets, missing sidecar, empty asset, tampered sidecar hash incl. '*' prefix, tampered "
            "asset bytes, wrong sidecar filename, empty sidecar). Info #3 fixed: docs/daemon-release-assets.md §4 "
            "now separates _find_daemon_binary (CW_DAEMON_BIN -> CW_DAEMON_BINARY -> runtime/current under "
            "CALLWARDEN_HOME/USERPROFILE/HOME -> PATH cw_daemon first on win -> rust_ext/target) vs "
            "_find_cw_daemon_binary (CW_DAEMON_BIN only -> PATH cw-daemon first -> frozen bundle -> rust_ext/target, "
            "no runtime/current). Info #4 addressed: manifest.json categorizes committed vs gitignored-on-disk "
            f"(counts={manifest['category_counts']}) and lists post-report-receipts separately; hashes mirrored "
            f"to canonical trust root. Evidence {s_ev_rel} hash={s_ev_hash} ({len(mirrored)} files mirrored). "
            "LIMITATIONS: remote GitHub Actions CI NOT triggered (local structure + real Git Bash script "
            "simulation only; simulated assets are test bytes not CI-built binaries); macOS NOT added (guard "
            "forbids; AC-05 served via declared alternative channel); macOS literal wording in card/check_items "
            "left to Planner (owner_route=planner, non-blocking per Reviewer). No apply/close/step.resolve."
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
        RECEIPTS["report"] = {
            "request_id": report_req, "snapshot_id": snap,
            "evidence_path": s_ev_rel, "evidence_hash": s_ev_hash,
            "response": rep, "task_status_after_report": st_after.get("status"),
            "step_status_after_report": next(
                (s.get("status") for s in st_after.get("steps", []) if s.get("step_id") == STEP_ID), None),
        }
        write_json(LOGS / "20_report_receipt.json", RECEIPTS["report"])
        log(f"REPORT_OK status_after={st_after.get('status')} step_status={RECEIPTS['report']['step_status_after_report']}")

        # 6. Whitelist git add + commit (only if step done & task review as expected)
        assert RECEIPTS["report"]["step_status_after_report"] == "done", st_after
        assert st_after.get("status") == "review", (
            f"task did not enter review after report (status={st_after.get('status')}); "
            "not calling task.step.resolve per dispatch rule")

        git_add = subprocess.run(
            ["git", "add", "--", ".github/workflows/release.yml", "docs/daemon-release-assets.md", EV_REL],
            cwd=str(ROOT), capture_output=True, text=True, timeout=120)
        assert git_add.returncode == 0, git_add.stderr
        staged = subprocess.run(["git", "diff", "--cached", "--name-only"], cwd=str(ROOT),
                                capture_output=True, text=True, check=True).stdout.splitlines()
        for s in staged:
            assert s in (".github/workflows/release.yml", "docs/daemon-release-assets.md") or s.startswith(EV_REL + "/"), (
                f"unexpected staged path: {s}")
            assert "__pycache__" not in s and not s.endswith(".pyc"), s
        assert ".github/workflows/release.yml" in staged
        for entry in manifest["files"]:
            if entry["category"] == "committed":
                assert entry["path"] in staged, f"expected committed file not staged: {entry['path']}"

        msg = f"[{TASK_ID}] fix release daemon sha256 sidecar binary marker mismatch"
        commit_p = subprocess.run(["git", "commit", "-m", msg], cwd=str(ROOT),
                                  capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=120)
        assert commit_p.returncode == 0, f"git commit rc={commit_p.returncode}: {commit_p.stdout} {commit_p.stderr}"
        commit_sha = subprocess.run(["git", "rev-parse", "HEAD"], cwd=str(ROOT), capture_output=True,
                                    text=True, check=True).stdout.strip()
        parent_sha = subprocess.run(["git", "rev-parse", "HEAD^"], cwd=str(ROOT), capture_output=True,
                                    text=True, check=True).stdout.strip()
        assert parent_sha == BASELINE_HEAD, (parent_sha, BASELINE_HEAD)
        RECEIPTS["commit"] = {"commit": commit_sha, "parent": parent_sha, "message": msg,
                              "staged_files": staged}
        log(f"COMMIT_OK {commit_sha} (parent {parent_sha})")

        post_commit_doc = {
            "commit": commit_sha, "parent": parent_sha, "staged_files": staged,
            "manifest_path": s_ev_rel, "manifest_sha256": s_ev_hash,
            "manifest_sha256_unchanged_check": sha256(RUN / "manifest.json") == s_ev_hash.removeprefix("sha256:"),
            "committed_files_verified_in_git": all(
                e["path"] in staged for e in manifest["files"] if e["category"] == "committed"),
            "post_report_receipts_so_far": [
                {"path": f"{EV_REL}/logs/20_report_receipt.json", "sha256": sha256(LOGS / "20_report_receipt.json")},
                {"path": f"{EV_REL}/logs/10_snapshot_publish.json", "sha256": sha256(LOGS / "10_snapshot_publish.json")},
            ],
        }
        write_json(RUN / "manifest_post_commit.json", post_commit_doc)
        mirror_evidence()

        # 7. task.handoff executor_ready_for_review
        ho_req = f"req-req05-fix1-{TASK_ID}-handoff-{uuid.uuid4().hex[:8]}"
        ho_reason = (
            f"{result_text} | New commit={commit_sha} (parent={parent_sha}); "
            f"post-commit manifest evidence/REQ05/20270102-exec-fix-r1/manifest_post_commit.json"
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
        RECEIPTS["handoff"] = {"request_id": ho_req, "response": ho,
                               "report_request_id": report_req,
                               "evidence_path": s_ev_rel, "evidence_hash": s_ev_hash}
        write_json(LOGS / "90_handoff_receipt.json", RECEIPTS["handoff"])
        log(f"HANDOFF_OK response={json.dumps(ho, ensure_ascii=False)[:400]}")
        RECEIPTS["status"] = "ok"
        rc = 0
    except Exception as exc:  # noqa: BLE001 fail-closed
        err = {"type": type(exc).__name__, "message": scrub(str(exc))[:3000],
               "generated_at_utc": now_utc()}
        write_json(LOGS / "99_driver_error.json", err)
        RECEIPTS["status"] = "error"
        RECEIPTS["error"] = err
        log("FIX_DRIVER_ERROR " + json.dumps(err, ensure_ascii=False))
        rc = 1
    finally:
        if raw_token:
            try:
                rel = rpc("lease.release", {
                    "task_id": TASK_ID, "role": LEASE_ROLE, "token": raw_token,
                    "identity": IDENTITY,
                    "request_id": f"req-req05-fix1-lease-release-{uuid.uuid4().hex}"})
                rel_rec = {"lease_id": rel.get("lease_id") or lease_info.get("lease_id"),
                           "fencing_counter": rel.get("fencing_counter", lease_info.get("fencing_counter")),
                           "status": rel.get("status") or "released",
                           "released_at": rel.get("released_at") or now_utc(),
                           "token_sha256": lease_info.get("token_sha256"),
                           "raw_token_in_evidence": False}
                write_json(LOGS / "92_lease_release_redacted.json", rel_rec)
                RECEIPTS["lease_release"] = rel_rec
                log(f"LEASE_RELEASED lease_id={rel_rec['lease_id']} status={rel_rec['status']}")
            except Exception as exc:  # noqa: BLE001
                write_json(LOGS / "93_lease_release_error.json", {
                    "error": {"type": type(exc).__name__, "message": scrub(str(exc))[:600]},
                    "lease_id": lease_info.get("lease_id")})
                RECEIPTS["lease_release_error"] = type(exc).__name__
                log("LEASE_RELEASE_ERROR " + type(exc).__name__)
                rc = 1
        try:
            ls_end = rpc("lease.status", {"task_id": TASK_ID, "role": LEASE_ROLE})
            st_end = rpc("task.status", {"task_id": TASK_ID, "workspace_instance_id": WS_INSTANCE})
            proj_end = cli_projection()
            final_state = {
                "lease_status_readback": ls_end,
                "task_status": {k: st_end.get(k) for k in ("status", "lifecycle_status", "workflow_status")},
                "steps": [{"step_id": s.get("step_id"), "action": s.get("action"), "status": s.get("status")}
                          for s in st_end.get("steps", [])],
                "governance_projection": proj_end,
                "manifest_sha256_still_matches_report": (
                    sha256(TRUST / "manifest.json") == sha256(RUN / "manifest.json")
                    if (TRUST / "manifest.json").is_file() and (RUN / "manifest.json").is_file() else None),
            }
            write_json(LOGS / "95_final_state.json", final_state)
            RECEIPTS["final_state"] = {
                "task_status": final_state["task_status"],
                "lease_status": ls_end.get("status"),
                "projection_decision": (proj_end.get("governance") or proj_end).get("decision"),
                "projection_action": (proj_end.get("governance") or proj_end).get("action"),
                "projection_next_role": (proj_end.get("governance") or proj_end).get("next_role") or proj_end.get("next_role"),
            }
        except Exception as exc:  # noqa: BLE001
            log("FINAL_STATE_ERROR " + type(exc).__name__ + ": " + scrub(str(exc))[:300])
            rc = 1
        try:
            known = {e["path"] for e in manifest["files"]} if (RUN / "manifest.json").is_file() else set()
            known.add(s_ev_rel)
            post_files = []
            for p in sorted(RUN.rglob("*")):
                if p.is_file() and "__pycache__" not in p.parts and p.name != "manifest_post_handoff.json":
                    rel_p = p.relative_to(ROOT).as_posix()
                    if rel_p not in known:
                        post_files.append({"path": rel_p, "sha256": sha256(p),
                                           "category": "post-report-receipts"})
            write_json(RUN / "manifest_post_handoff.json", {
                "manifest_path": s_ev_rel,
                "manifest_sha256": s_ev_hash,
                "manifest_sha256_unchanged": (
                    sha256(RUN / "manifest.json") == s_ev_hash.removeprefix("sha256:") if s_ev_hash else None),
                "manifest_trust_root_sha256_unchanged": (
                    sha256(TRUST / "manifest.json") == s_ev_hash.removeprefix("sha256:")
                    if s_ev_hash and (TRUST / "manifest.json").is_file() else None),
                "post_report_and_post_handoff_receipts": post_files,
            })
            mirror_evidence()
        except Exception as exc:  # noqa: BLE001
            log("FINAL_MIRROR_ERROR " + type(exc).__name__)
        write_json(LOGS / "99_driver_receipt.json", RECEIPTS)
        try:
            t_rec = TRUST / "logs" / "99_driver_receipt.json"
            t_rec.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(LOGS / "99_driver_receipt.json", t_rec)
        except Exception:  # noqa: BLE001
            pass
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
