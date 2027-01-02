# -*- coding: utf-8 -*-
"""Single-process controlled fix_defect driver for Linux cw-daemon E0425 fix.

Task T-1798817233287-3df94e58, step S-98865927a2f6cd150d98acc3,
dispatch D-REQ05-3DF94E58-EXEC-LINUX-001.

Flow: preflight -> task.prompt.compile -> agent.register (fresh 5-field identity)
-> lease.acquire(implementer) -> verify lease + light projection
-> task.claim(remediation_step_id) -> edit rust_ext/src/bin/cw_daemon.rs ONLY
-> verify_static_import.py -> summary + manifest + canonical mirror
-> cw daemon publish -> task.report (explicit snapshot_id, NO changes)
-> whitelist git add + commit -> task.handoff(executor_ready_for_review)
-> finally lease.release + final readback + mirror + token leak scan.

Never calls apply / close / supersede / task.step.resolve / SQL.
Raw lease token stays only in process memory and is scrubbed from every output.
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
EV_REL = "evidence/REQ05/20270102-exec-linux-fix-r1"
RUN = ROOT / EV_REL.replace("/", "\\")
SCRIPTS = RUN / "scripts"
TRUST = CANONICAL / EV_REL.replace("/", "\\")
LOGS = RUN / "logs"
CW_EXE = r"C:\Users\wanpi\AppData\Roaming\Python\Python314\Scripts\cw.exe"
DB_PATH = r"C:/Users/wanpi/.callwarden/callwarden.db"

DISPATCH_ID = "D-REQ05-3DF94E58-EXEC-LINUX-001"
TASK_ID = "T-1798817233287-3df94e58"
STEP_ID = "S-98865927a2f6cd150d98acc3"
SOURCE_VERDICT = "V-f2019a427f2daf1970461c68"
SOURCE_HANDOFF_EVENT = "he-bb7a828e972f91c365f12188"
SOURCE_HANDOFF_ROW_EVENT_ID = 27836
WS_ID = 1
WS_INSTANCE = "4baea3ff12c2ea5c"
TC_ID = "TC-T-1798817233287-3df94e58"
TC_REV = 1
TC_HASH = "sha256:5bef31fda2e007120ba446e2e21da93f194ce45967860dcfbfd7cee283ffcc2a"
RCR_ID = "rcr-T-1798817233287-3df94e58-executor-r1"
RC_HASH = "sha256:e438cfdd08ac14866f409e71685743dc03e04603df01718c86b8fed0d5a6b5a1"
BRANCH = "alm/req05-T-1798817233287-3df94e58"
BASELINE_HEAD = "820575b1d1fd0d9c763082b71853ebd773a704d9"
LEASE_ROLE = "implementer"
CODE_REL = "rust_ext/src/bin/cw_daemon.rs"
COMMIT_MSG = f"[{TASK_ID}] fix linux cw-daemon missing resources_reload_diff_message import"
FIVE = ("agent_id", "agent_instance_id", "session_id", "model_id", "role")

# Same-session recovery: exact same five-field identity already registered and holding
# the step claim in attempt r1 (whose failure logs are archived under failed-attempts/r1-anchor-nonunique).
IDENTITY = {
    "agent_id": "dsh-req05-exec-3df94e58-lxfix",
    "agent_instance_id": "dsh-req05-exec-3df94e58-lxfix-inst-e38da2ec61",
    "session_id": "sess-dsh-req05-exec-3df94e58-lxfix-efb2ce40e8a540ca",
    "model_id": "deepseek-harness",
    "role": "executor",
}
SESSION_ID = IDENTITY["session_id"]

client = HttpDaemonRpcClient()
raw_token = ""
lease_info: dict = {}
contract_claim: dict = {}
manifest_built: dict | None = None
s_ev_rel = f"{EV_REL}/manifest.json"
s_ev_hash = ""

RECEIPTS: dict = {
    "dispatch_id": DISPATCH_ID,
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "source_verdict_id": SOURCE_VERDICT,
    "source_handoff_event_id": SOURCE_HANDOFF_EVENT,
    "identity": dict(IDENTITY),
    "mode": "linux_fix_defect_single_process",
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
    print(f"[REQ05 lxfix {datetime.now(timezone.utc).strftime('%H:%M:%S')}Z] {scrub(str(msg))}", flush=True)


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
        p.setdefault("request_id", f"req-req05-lxfix-{uuid.uuid4().hex[:12]}")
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


def check_projection_light(tag: str) -> dict:
    """Under-lease recheck: only verify task_id + contract identity/hash, NOT decision/review.state."""
    p = cli_projection()
    g = p.get("governance") or p
    tc = g.get("task_contract") or {}
    rc = g.get("role_contract") or {}
    assert p.get("task_id") == TASK_ID or g.get("task_id") == TASK_ID, tag
    if tc.get("hash"):
        assert tc.get("hash") == TC_HASH, (tag, tc)
    if rc.get("hash"):
        assert rc.get("hash") == RC_HASH, (tag, rc)
    if rc.get("revision_id"):
        assert rc.get("revision_id") == RCR_ID, (tag, rc.get("revision_id"))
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


def clean_pycache() -> None:
    for pc in RUN.rglob("__pycache__"):
        shutil.rmtree(pc, ignore_errors=True)


def mirror_evidence() -> list[str]:
    clean_pycache()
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
    planned_receipts = [
        {"path": f"{EV_REL}/manifest_post_commit.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/logs/90_handoff_receipt.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/logs/92_lease_release_redacted.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/logs/95_final_state.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/logs/96_post_commit_rust_diff.txt", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/logs/99_driver_receipt.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/manifest_post_handoff.json", "category": "post-report-receipts"},
    ]
    return {
        "schema": "cw-req05-exec-linux-fix-r1-manifest/v1",
        "dispatch_id": DISPATCH_ID, "task_id": TASK_ID, "step_id": STEP_ID,
        "source_verdict_id": SOURCE_VERDICT,
        "source_handoff_event_id": SOURCE_HANDOFF_EVENT,
        "generated_at_utc": now_utc(),
        "identity": dict(IDENTITY),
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
            "gitignored-on-disk": "Matches repository .gitignore; present on disk and mirrored to canonical trust root with identical SHA-256, not in git commit.",
            "post-report-receipts": "Generated after task.report/commit/handoff/lease.release; never mutates manifest.json; hashes recorded in manifest_post_commit.json / manifest_post_handoff.json.",
        },
        "category_counts": counts,
        "files": files,
        "post_report_receipts": planned_receipts,
    }


def apply_code_edit() -> dict:
    src = ROOT / CODE_REL
    before_bytes = src.read_bytes()
    before_sha = hashlib.sha256(before_bytes).hexdigest()
    head_blob = subprocess.run(["git", "show", f"HEAD:{CODE_REL}"], cwd=str(ROOT),
                               capture_output=True, check=True).stdout
    assert before_bytes == head_blob, "worktree cw_daemon.rs already differs from HEAD blob before edit"
    raw = before_bytes.decode("utf-8")
    assert raw.count("\r\n") == 0, "cw_daemon.rs expected pure LF line endings"

    old_block = (
        "    use super::{\n"
        "        assemble_resources_at, classify_startup_recover, format_startup_recover_summary_line,\n"
        "        format_startup_recover_ws_line,\n"
        "    };"
    )
    new_block = (
        "    use super::{\n"
        "        assemble_resources_at, classify_startup_recover, format_startup_recover_summary_line,\n"
        "        format_startup_recover_ws_line, resources_reload_diff_message,\n"
        "    };"
    )
    mod_unix_pos = raw.index("#[cfg(unix)]\nmod unix {")
    use_pos = raw.index("    use super::{\n", mod_unix_pos)
    use_end = raw.index("    };", use_pos) + len("    };")
    scoped_block = raw[use_pos:use_end]
    assert scoped_block == old_block, f"unexpected use block in mod unix: {scoped_block!r}"
    updated = raw[:use_pos] + new_block + raw[use_end:]
    assert updated.count(new_block) == 1, "new block must occur once after edit"
    assert updated.count("\r\n") == 0 and updated.count("\n") == raw.count("\n"), "line ending or line count drift"
    src.write_bytes(updated.encode("utf-8"))

    diff_text = subprocess.run(["git", "diff", "--", CODE_REL], cwd=str(ROOT),
                               capture_output=True, text=True, encoding="utf-8", check=True).stdout
    write_text(LOGS / "cw_daemon_rs-fix.diff", diff_text)
    return {
        "file": CODE_REL,
        "before_sha256": before_sha,
        "after_sha256": sha256(src),
        "line_endings": "LF (unchanged, bare CR count=0)",
        "old_block": old_block, "new_block": new_block,
        "diff_text": diff_text,
    }


def scan_token_leak() -> dict:
    needle = raw_token.encode("utf-8") if raw_token else b""
    hits = []
    if needle:
        for base in (RUN, TRUST):
            if not base.exists():
                continue
            for p in base.rglob("*"):
                if p.is_file() and "__pycache__" not in p.parts:
                    if needle in p.read_bytes():
                        hits.append(str(p))
    assert not hits, f"RAW LEASE TOKEN LEAKED IN FILES: {hits}"
    return {"scanned_roots": [str(RUN), str(TRUST)], "leak_hits": len(hits), "pass": True}


def main() -> int:
    global raw_token, lease_info, contract_claim, manifest_built, s_ev_hash
    rc = 1
    report_req = f"req-req05-lxfix-{TASK_ID}-report-{uuid.uuid4().hex[:10]}"
    try:
        LOGS.mkdir(parents=True, exist_ok=True)
        # 0. Preflight
        head0 = subprocess.run(["git", "rev-parse", "HEAD"], cwd=str(ROOT), capture_output=True,
                               text=True, check=True).stdout.strip()
        br0 = subprocess.run(["git", "branch", "--show-current"], cwd=str(ROOT), capture_output=True,
                             text=True, check=True).stdout.strip()
        tracked_dirty = subprocess.run(["git", "diff", "--name-only"], cwd=str(ROOT), capture_output=True,
                                       text=True, check=True).stdout.strip()
        staged0 = subprocess.run(["git", "diff", "--cached", "--name-only"], cwd=str(ROOT), capture_output=True,
                                 text=True, check=True).stdout.strip()
        assert head0 == BASELINE_HEAD, (head0, BASELINE_HEAD)
        assert br0 == BRANCH, br0
        assert not tracked_dirty, f"unexpected tracked dirty files before start: {tracked_dirty}"
        assert not staged0, f"unexpected staged files before start: {staged0}"

        st0 = rpc("task.status", {"task_id": TASK_ID, "workspace_instance_id": WS_INSTANCE})
        step_map = {s["step_id"]: s for s in st0.get("steps", [])}
        assert step_map[STEP_ID]["status"] in ("pending", "in_progress"), step_map[STEP_ID]["status"]
        assert step_map[STEP_ID]["action"] == "fix_defect"
        ls0 = rpc("lease.status", {"task_id": TASK_ID, "role": LEASE_ROLE})
        assert ls0.get("status") != "active", ls0
        write_json(LOGS / "00_preflight_status.json", {
            "head": head0, "branch": br0, "task_status": st0.get("status"),
            "step": step_map[STEP_ID], "lease_status_before": ls0.get("status"),
            "untracked_kept_untouched": True,
        })

        # 1. task.prompt.compile (dynamic prompt_hash per G3)
        bundle = rpc("task.prompt.compile", {"task_id": TASK_ID})
        prompt_hash = bundle["contract"]["role_contract_prompt_hash"]
        assert bundle["contract"]["task_contract_hash"] == TC_HASH
        assert bundle["contract"]["role_contract_hash"] == RC_HASH
        contract_claim = {"skill_id": "none", "skill_version": "", "prompt_hash": prompt_hash}
        write_json(LOGS / "00_prompt_contract.json",
                   {"contract": bundle["contract"], "contract_claim": contract_claim})
        check_projection_light("00_preflight")

        # 2. agent.register fresh 5-field identity
        reg = rpc("agent.register", {
            "agent_id": IDENTITY["agent_id"],
            "agent_name": "REQ-05 executor Linux E0425 fix_defect (D-REQ05-3DF94E58-EXEC-LINUX-001)",
            "capabilities": ["cw-executor-linux-e0425-remediation"],
            "identity": IDENTITY,
        })
        assert reg.get("status") == "registered" or reg.get("agent_id") == IDENTITY["agent_id"], reg
        write_json(LOGS / "01_register_receipt.json",
                   {k: reg.get(k) for k in FIVE + ("status",)})

        # 3. lease.acquire implementer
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
                      "raw_token_in_evidence": False}
        assert float(lease_info["expires_at"]) > time.time() + 3000, lease_info
        write_json(LOGS / "02_lease_acquire_redacted.json", lease_info)
        RECEIPTS["lease_acquire"] = lease_info
        log(f"LEASE_ACQUIRED lease_id={lease_info['lease_id']} fencing={lease_info['fencing_counter']}")
        verify_own_lease()

        # 4. Claim remediation step explicitly
        check_projection_light("pre_claim")
        claim_req = f"req-req05-lxfix-{TASK_ID}-claim-{uuid.uuid4().hex[:8]}"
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
        check_projection_light("post_claim")
        log(f"CLAIM_OK step={STEP_ID} assignment={assignment_id}")

        # 5. Edit ONLY rust_ext/src/bin/cw_daemon.rs + run static verification
        edits = apply_code_edit()
        write_json(LOGS / "cw_daemon_sha256.json", {k: v for k, v in edits.items() if k not in ("diff_text", "old_block", "new_block")})

        val_script = SCRIPTS / "verify_static_import.py"
        p_val = subprocess.run([sys.executable, str(val_script)], cwd=str(ROOT),
                               capture_output=True, text=True, encoding="utf-8", errors="replace",
                               timeout=120)
        write_text(LOGS / "verify-static-console.txt",
                   f"argv={[sys.executable, str(val_script)]} cwd={ROOT}\nrc={p_val.returncode}\n\n--- stdout ---\n{p_val.stdout}\n--- stderr ---\n{p_val.stderr}\n")
        if p_val.returncode != 0:
            raise RuntimeError(f"verify_static_import.py failed rc={p_val.returncode}: {p_val.stdout[-1500:]} {p_val.stderr[-1500:]}")
        clean_pycache()
        val_data = json.loads((LOGS / "static-verification.json").read_text(encoding="utf-8"))
        log(f"STATIC_VERIFICATION_PASS mod_unix={val_data['mod_unix']['start_line']}-{val_data['mod_unix']['end_line']} def_line={val_data['definition']['line']}")

        # Verify release.yml and other tracked files untouched
        dirty_now = subprocess.run(["git", "diff", "--name-only"], cwd=str(ROOT),
                                   capture_output=True, text=True, check=True).stdout.splitlines()
        assert dirty_now == [CODE_REL], f"unexpected modified tracked files: {dirty_now}"

        md = f"""# REQ-05 fix_defect — Linux cw-daemon E0425 missing import remediation

- dispatch_id: `{DISPATCH_ID}`；task_id: `{TASK_ID}`；fix_defect step_id: `{STEP_ID}`
- source outcome: `adjudicator_returned`；source verdict: `{SOURCE_VERDICT}`；source handoff event: `{SOURCE_HANDOFF_EVENT}`（事件行 id `{SOURCE_HANDOFF_ROW_EVENT_ID}`）
- 基线 HEAD: `{BASELINE_HEAD}`；分支 `{BRANCH}`；本人全新身份 `agent_id={IDENTITY['agent_id']}`，`agent_instance_id={IDENTITY['agent_instance_id']}`，`session_id={IDENTITY['session_id']}`。
- 代码改动文件（已裁决显式白名单，仅此一个代码文件）：`rust_ext/src/bin/cw_daemon.rs`。
  - 裁决原话依据：`evidence/REQ05/20270102-adj-r3-return/adjudicator-return-r3.md` §根因与最小修复「显式允许本次整改白名单包含 `rust_ext/src/bin/cw_daemon.rs`……`release.yml` 本棒无需改动」。
- `.github/workflows/release.yml`、`ci.yml`、`pyproject.toml` 及其余所有代码/配置文件零改动。

## 根因与最小修复

- 顶层私有函数 `fn resources_reload_diff_message` 定义于 `cw_daemon.rs` 第 {val_data['definition']['line']} 行（brace depth=0）。
- `#[cfg(unix)] mod unix` 范围第 {val_data['mod_unix']['start_line']}–{val_data['mod_unix']['end_line']} 行（Rust 注释/字符串掩码后花括号配对定位）；原 `use super::{{...}}`（第 {val_data['import_block']['start_line']} 行起）漏导入该函数，导致 Unix-only `handle_reload` 调用处（第 {val_data['call_sites_inside_mod_unix_lines'][0]} 行）在 Linux 编译报 `error[E0425]: cannot find function resources_reload_diff_message in this scope`。
- 修复：`mod unix` 的 `use super::{{...}}` 列表中加入 `resources_reload_diff_message`（单行 8 空格缩进、总长 70 字符，rustfmt 多行导入打包风格；文件保持纯 LF，行数不变）。子模块经 `super::` 访问父模块私有项合法（文件第 697 行测试模块已有同类导入先例）。
- 修复前/后文件 SHA-256：`{edits['before_sha256']}` → `{edits['after_sha256']}`。

## 验证（真实、不夸大）

1. `git diff` 核验：`numstat` = `1 1`，仅 1 个 hunk 且位于 `#[cfg(unix)] mod unix` 区间内（`mod unix` 外零改动），纯 LF 保留。完整 diff 见 `logs/cw_daemon_rs-fix.diff` 与 `logs/static-verification.json`。
2. 静态符号解析自检脚本 `scripts/verify_static_import.py` PASS：确认顶层 `fn` 定义、`use super` 导入项包含目标符号、调用行位于 `mod unix` 开闭大括号区间内且在 import 之后；结果 JSON 见 `logs/static-verification.json`。
3. 根因对照 CI 日志：`evidence/REQ05/20270102-ci-run-1-820575b1/job-164990312182-linux-amd64-daemon.log` 含 `E0425` 与 `resources_reload_diff_message`（摘录见 `static-verification.json` 的 `ci_log_reference`）。
4. `rustfmt --check` 隔离导入片段检查结果（非阻断）：`returncode={val_data['rustfmt_isolated_snippet_check'].get('returncode')}`（详情见 `static-verification.json`）。

## 同会话恢复留痕（不可变证据）

- 首次尝试 r1 在改码前的锚点唯一性断言处 fail-closed 停止（`use super::{{...}}` 块在 `startup_recover_tests` L461、`mod unix` L1308、`mod windows` L3536 共出现 3 次，脚本未写产品文件），租约已正常 release（`lease_id=L-dd1ef7744ab1afc6`，fencing=12）。
- 本轮续跑先按原字节归档 r1 全部 `logs/` 原件至 `failed-attempts/r1-anchor-nonunique/logs/`（不覆盖、不丢弃），编辑逻辑改为以 `#[cfg(unix)]\nmod unix {{` 起点之后的 `use super::{{...}}` 切片精确锚定（仅替换 `mod unix` 内块，不动 tests/windows 同名块）。
- 按规程同任务恢复规则复用本人 r1 已注册的完全相同五字段身份重新 `agent.register` 并 `lease.acquire`，`task.claim` 幂等恢复确认。

## 未验证项与限制（如实披露）

- 本轮未做完整 Windows 本地重编，也未做 Linux 本地/交叉重编（遵守不装工具链、不强跑跨平台交叉编译约束）。
- 因改动严格位于 `#[cfg(unix)] mod unix` 内部，Windows 编译单元不包含该 `use` 块，Windows 编译行为按 cfg 构造不受影响。
- Linux 真编译验证依赖独立 Reviewer 复审 PASS 后由主理人统一推送并触发 GitHub Actions ubuntu runners 复跑（Executor 未推送、未打 tag、未触发 workflow、未发布）。
- 证据分版：`manifest.json` 对提交前文件分类 `committed` / `gitignored-on-disk`；report/commit/handoff/release 后产生的回执不改写 `manifest.json`，其 SHA-256 记录于 `manifest_post_commit.json` 与 `manifest_post_handoff.json`，并全量镜像到 canonical `C:/git_work/callwarden/{EV_REL}`。
"""
        write_text(RUN / "steps" / "linux-fix-r1-remediation.md", md)

        manifest = build_manifest()
        manifest_built = manifest
        write_json(RUN / "manifest.json", manifest)
        s_ev_hash = "sha256:" + sha256(RUN / "manifest.json")
        mirrored = mirror_evidence()
        for entry in manifest["files"]:
            assert sha256(CANONICAL / entry["path"]) == entry["sha256"], entry["path"]
        assert sha256(TRUST / "manifest.json") == sha256(RUN / "manifest.json")
        log(f"MANIFEST_READY files={len(manifest['files'])} counts={manifest['category_counts']} mirrored_total={len(mirrored)} hash={s_ev_hash}")

        # 6. Publish snapshot + task.report (explicit snapshot_id, NO changes)
        snap, snap_raw = publish_snapshot()
        write_json(LOGS / "10_snapshot_publish.json", snap_raw)

        result_text = (
            f"[{TASK_ID}] fix_defect Linux E0425 FIXED (step {STEP_ID}, source verdict {SOURCE_VERDICT}, "
            f"source handoff {SOURCE_HANDOFF_EVENT}). "
            f"Whitelist-authorized single code file edit ({CODE_REL} ONLY, adjudicator-return-r3.md explicitly "
            "authorizes this file overriding inherited target_file release.yml): added `resources_reload_diff_message` "
            f"to `use super::{{...}}` inside `#[cfg(unix)] mod unix` (line {val_data['import_block']['start_line']} block; "
            "top-level fn defined at line " + str(val_data['definition']['line']) + ", called at line "
            f"{val_data['call_sites_inside_mod_unix_lines'][0]} inside mod unix "
            f"{val_data['mod_unix']['start_line']}-{val_data['mod_unix']['end_line']}). "
            f"File sha256 {edits['before_sha256']} -> {edits['after_sha256']}, pure LF preserved, git diff numstat 1/1 "
            f"(single hunk inside cfg(unix) mod, so Windows build unaffected by cfg construction). "
            f"release.yml, ci.yml, pyproject.toml untouched. Static verification scripts/verify_static_import.py PASS "
            f"(top-level depth-0 fn, brace-paired mod unix range, use import and call-site containment, CI E0425 log cross-check); "
            f"rustfmt isolated snippet check rc={val_data['rustfmt_isolated_snippet_check'].get('returncode')}. "
            f"Evidence {s_ev_rel} hash={s_ev_hash} mirrored to canonical trust root ({len(mirrored)} files). "
            "LIMITATIONS: full Windows and Linux local/cross recompilation NOT run; Linux real build verification "
            "requires GitHub Actions ubuntu runners rerun triggered by lead after independent Reviewer PASS "
            "(no push/tag/workflow trigger/release by Executor). No apply/close/supersede/step.resolve."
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
        step_status_after = next(
            (s.get("status") for s in st_after.get("steps", []) if s.get("step_id") == STEP_ID), None)
        RECEIPTS["report"] = {
            "request_id": report_req, "snapshot_id": snap,
            "evidence_path": s_ev_rel, "evidence_hash": s_ev_hash,
            "response": rep, "task_status_after_report": st_after.get("status"),
            "step_status_after_report": step_status_after,
        }
        write_json(LOGS / "20_report_receipt.json", RECEIPTS["report"])
        log(f"REPORT_OK status_after={st_after.get('status')} step_status={step_status_after}")
        assert step_status_after == "done", f"step not done after report: {step_status_after}"

        # 7. Whitelist git add + commit
        clean_pycache()
        git_add = subprocess.run(
            ["git", "add", "--", CODE_REL, EV_REL],
            cwd=str(ROOT), capture_output=True, text=True, timeout=120)
        assert git_add.returncode == 0, git_add.stderr
        staged = subprocess.run(["git", "diff", "--cached", "--name-only"], cwd=str(ROOT),
                                capture_output=True, text=True, check=True).stdout.splitlines()
        for s in staged:
            assert s == CODE_REL or s.startswith(EV_REL + "/"), f"unexpected staged path: {s}"
            assert "__pycache__" not in s and not s.endswith(".pyc"), s
        assert CODE_REL in staged

        commit_p = subprocess.run(["git", "commit", "-m", COMMIT_MSG], cwd=str(ROOT),
                                  capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=180)
        assert commit_p.returncode == 0, f"git commit rc={commit_p.returncode}: {commit_p.stdout} {commit_p.stderr}"
        commit_sha = subprocess.run(["git", "rev-parse", "HEAD"], cwd=str(ROOT), capture_output=True,
                                    text=True, check=True).stdout.strip()
        parent_sha = subprocess.run(["git", "rev-parse", "HEAD^"], cwd=str(ROOT), capture_output=True,
                                    text=True, check=True).stdout.strip()
        assert parent_sha == BASELINE_HEAD, (parent_sha, BASELINE_HEAD)
        diff_rust = subprocess.run(["git", "diff", f"{BASELINE_HEAD}..HEAD", "--", "rust_ext"], cwd=str(ROOT),
                                   capture_output=True, text=True, encoding="utf-8", errors="replace", check=True).stdout
        write_text(LOGS / "96_post_commit_rust_diff.txt", diff_rust)
        RECEIPTS["commit"] = {"commit": commit_sha, "parent": parent_sha, "message": COMMIT_MSG,
                              "staged_files": staged, "rust_diff": diff_rust}
        log(f"COMMIT_OK {commit_sha} (parent {parent_sha})")

        write_json(RUN / "manifest_post_commit.json", {
            "commit": commit_sha, "parent": parent_sha, "staged_files": staged,
            "manifest_path": s_ev_rel, "manifest_sha256": s_ev_hash,
            "manifest_sha256_unchanged_check": sha256(RUN / "manifest.json") == s_ev_hash.removeprefix("sha256:"),
            "committed_files_verified_in_git": all(
                e["path"] in staged for e in manifest["files"] if e["category"] == "committed"),
            "post_report_receipts_so_far": [
                {"path": f"{EV_REL}/logs/20_report_receipt.json", "sha256": sha256(LOGS / "20_report_receipt.json")},
                {"path": f"{EV_REL}/logs/10_snapshot_publish.json", "sha256": sha256(LOGS / "10_snapshot_publish.json")},
            ],
        })
        mirror_evidence()

        # 8. task.handoff executor_ready_for_review
        ho_req = f"req-req05-lxfix-{TASK_ID}-handoff-{uuid.uuid4().hex[:8]}"
        ho_reason = (
            f"{result_text} | New commit={commit_sha} (parent={parent_sha}); "
            f"post-commit manifest {EV_REL}/manifest_post_commit.json"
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
        log("LINUX_FIX_DRIVER_ERROR " + json.dumps(err, ensure_ascii=False))
        rc = 1
    finally:
        if raw_token:
            try:
                rel = rpc("lease.release", {
                    "task_id": TASK_ID, "role": LEASE_ROLE, "token": raw_token,
                    "identity": IDENTITY,
                    "request_id": f"req-req05-lxfix-lease-release-{uuid.uuid4().hex}"})
                rel_rec = {"lease_id": rel.get("lease_id") or lease_info.get("lease_id"),
                           "fencing_counter": rel.get("fencing_counter", lease_info.get("fencing_counter")),
                           "status": rel.get("status") or "released",
                           "released_at": rel.get("released_at") or now_utc(),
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
                "projection_lifecycle": proj_end.get("lifecycle_status"),
                "projection_workflow": proj_end.get("workflow_status"),
            }
        except Exception as exc:  # noqa: BLE001
            log("FINAL_STATE_ERROR " + type(exc).__name__ + ": " + scrub(str(exc))[:300])
            rc = 1
        try:
            known = {e["path"] for e in manifest_built["files"]} if manifest_built else set()
            known.add(s_ev_rel)
            post_files = []
            for p in sorted(RUN.rglob("*")):
                if p.is_file() and "__pycache__" not in p.parts and not p.name.endswith(".pyc") and p.name != "manifest_post_handoff.json":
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
        try:
            leak = scan_token_leak()
            write_json(TRUST / "logs" / "98_token_leak_scan.json", leak)
            write_json(LOGS / "98_token_leak_scan.json", leak)
            # mirror the leak scan receipt itself too (contains no token)
            shutil.copy2(LOGS / "98_token_leak_scan.json", TRUST / "logs" / "98_token_leak_scan.json")
            log("TOKEN_LEAK_SCAN_PASS")
        except Exception as exc:  # noqa: BLE001
            log("TOKEN_LEAK_SCAN_FAILED " + scrub(str(exc))[:300])
            rc = 1
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
