# -*- coding: utf-8 -*-
"""Single-process controlled fix_defect driver for T-1798817233287-3df94e58
dispatch D-REQ05-3DF94E58-EXEC-DISP-001 (user plan A: decouple PyPI/npm from GitHub Release).

Flow: preflight -> task.prompt.compile -> agent.register -> lease.acquire(implementer)
-> task.claim(remediation_step_id) -> edit whitelisted files + local validation
-> build manifest.json + mirror to canonical trust root -> cw daemon publish (snapshot_id)
-> task.report (explicit snapshot_id, NO changes) -> whitelist git add + commit
-> task.handoff(executor_ready_for_review) -> finally lease.release + final readbacks.

Raw lease token stays in process memory only; scrubbed from every output/file.
Never calls apply / close / supersede / step.resolve / SQL / push / remote workflow dispatch.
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
EV_REL = "evidence/REQ05/20270102-exec-disp-r1"
RUN = ROOT / "evidence" / "REQ05" / "20270102-exec-disp-r1"
SCRIPTS = RUN / "scripts"
TRUST = CANONICAL / "evidence" / "REQ05" / "20270102-exec-disp-r1"
LOGS = RUN / "logs"
CW_EXE = r"C:\Users\wanpi\AppData\Roaming\Python\Python314\Scripts\cw.exe"
DB_PATH = r"C:/Users/wanpi/.callwarden/callwarden.db"

DISPATCH_ID = "D-REQ05-3DF94E58-EXEC-DISP-001"
TASK_ID = "T-1798817233287-3df94e58"
STEP_ID = "S-aa05cb515b47fdd42e146c3e"
SOURCE_VERDICT = "V-00299e1c2000c0092e80a9c2"
SOURCE_HANDOFF_EVENT = "he-7ec0476fd60a902379031d0e"
WS_ID = 1
WS_INSTANCE = "4baea3ff12c2ea5c"
TC_ID = "TC-T-1798817233287-3df94e58"
TC_REV = 1
TC_HASH = "sha256:5bef31fda2e007120ba446e2e21da93f194ce45967860dcfbfd7cee283ffcc2a"
RCR_ID = "rcr-T-1798817233287-3df94e58-executor-r1"
RC_HASH = "sha256:e438cfdd08ac14866f409e71685743dc03e04603df01718c86b8fed0d5a6b5a1"
PROMPT_HASH_EXPECTED = "sha256:705520c23d40aafb3d509b167381291daba41b06377c26871c3938d3b24efbed"
BRANCH = "alm/req05-T-1798817233287-3df94e58"
BASELINE_HEAD = "704fe48f43d0dfc32c79f65a3d701c3746affbf5"
COMMIT_MSG = f"[{TASK_ID}] release: add workflow_dispatch release_tag and publish_registries decoupling"
LEASE_ROLE = "implementer"
FIVE = ("agent_id", "agent_instance_id", "session_id", "model_id", "role")

IDENTITY = {
    "agent_id": "dsh-req05-exec-3df94e58-disp",
    "agent_instance_id": "dsh-req05-exec-3df94e58-disp-inst-a1dd5e466605",
    "session_id": "sess-dsh-req05-exec-3df94e58-disp-5e6c784da29b4912a1bbf9fd61afaf95",
    "model_id": "deepseek-harness",
    "role": "executor",
}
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
    "mode": "exec_disp_r1_single_process",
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
    print(f"[REQ05 disp {datetime.now(timezone.utc).strftime('%H:%M:%S')}Z] {scrub(str(msg))}", flush=True)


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
    if method not in ("task.next_action", "task.prompt.compile", "lease.status", "task.status", "task.events"):
        p.setdefault("request_id", f"req-req05-disp-{uuid.uuid4().hex[:12]}")
    resp = client.call(method, p)
    if isinstance(resp, dict) and (resp.get("error") or resp.get("status") == "error"):
        raise RuntimeError(f"{method} rejected: {scrub(resp)[:2000]}")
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


def check_projection(tag: str) -> dict:
    """In-lease projection check: ONLY task_id + contract hashes/revision_id (never decision/review.state)."""
    p = cli_projection()
    g = p.get("governance") or p
    tc = g.get("task_contract") or {}
    rc = g.get("role_contract") or {}
    assert p.get("task_id") == TASK_ID or g.get("task_id") == TASK_ID, (tag, p.get("task_id"))
    if tc.get("hash"):
        assert tc["hash"] == TC_HASH, (tag, tc)
    if rc.get("hash"):
        assert rc["hash"] == RC_HASH, (tag, rc)
    if rc.get("revision_id"):
        assert rc["revision_id"] == RCR_ID, (tag, rc)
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
    for p in sorted(RUN.rglob("*")):
        if p.is_file() and p.name != "manifest.json" and "__pycache__" not in p.parts and not p.name.endswith(".pyc"):
            rel = p.relative_to(ROOT).as_posix()
            files.append({"path": rel, "sha256": sha256(p), "bytes": p.stat().st_size,
                          "category": "committed"})
    planned_receipts = [
        {"path": f"{EV_REL}/logs/10_snapshot_publish.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/logs/20_report_receipt.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/manifest_post_commit.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/logs/90_handoff_receipt.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/logs/92_lease_release_redacted.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/logs/95_final_state.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/logs/99_driver_receipt.json", "category": "post-report-receipts"},
        {"path": f"{EV_REL}/manifest_post_handoff.json", "category": "post-report-receipts"},
    ]
    return {
        "schema": "cw-req05-exec-disp-r1-manifest/v1",
        "dispatch_id": DISPATCH_ID, "task_id": TASK_ID, "step_id": STEP_ID,
        "source_verdict_id": SOURCE_VERDICT,
        "source_handoff_event_id": SOURCE_HANDOFF_EVENT,
        "generated_at_utc": now_utc(),
        "identity": {k: IDENTITY[k] for k in FIVE},
        "lease": {"lease_id": lease_info.get("lease_id"),
                  "fencing_counter": lease_info.get("fencing_counter"),
                  "scope": LEASE_ROLE, "raw_token_in_evidence": False},
        "authority": {"workspace_id": WS_ID, "workspace_instance_id": WS_INSTANCE,
                      "task_contract": {"id": TC_ID, "revision": TC_REV, "hash": TC_HASH},
                      "role_contract": {"revision_id": RCR_ID, "hash": RC_HASH},
                      "contract_claim": contract_claim},
        "category_definitions": {
            "committed": "Staged and committed in the remediation commit.",
            "post-report-receipts": "Generated after task.report/commit/handoff/lease.release; hashes in manifest_post_commit.json / manifest_post_handoff.json; never mutates manifest.json.",
        },
        "files": files,
        "post_report_receipts": planned_receipts,
    }


def compute_edits(base_rel_blob: str, doc_raw: str) -> tuple[str, str]:
    head_text = base_rel_blob.replace("\r\n", "\n").replace("\n", "\r\n")
    rel_raw = head_text
    assert rel_raw.count("\n") == rel_raw.count("\r\n"), "baseline reconstructed release.yml not pure CRLF"

    old_wd = "  workflow_dispatch:\r\n"
    new_wd = (
        "  workflow_dispatch:\r\n"
        "    inputs:\r\n"
        "      release_tag:\r\n"
        "        description: 'workflow_dispatch 创建 GitHub Release 使用的 tag（为空则取 ref_name）；tag push 忽略此项'\r\n"
        "        required: false\r\n"
        "        type: string\r\n"
        "        default: ''\r\n"
        "      publish_registries:\r\n"
        "        description: '手动触发时是否同时发布 PyPI/npm（默认 false 仅发 GitHub Release；tag push 始终发布）'\r\n"
        "        required: false\r\n"
        "        type: boolean\r\n"
        "        default: false\r\n"
    )
    assert rel_raw.count(old_wd) == 1, rel_raw.count(old_wd)
    rel_raw = rel_raw.replace(old_wd, new_wd, 1)

    old_if = "        if: startsWith(github.ref, 'refs/tags/v') || github.event_name == 'workflow_dispatch'\r\n"
    new_if = "        if: startsWith(github.ref, 'refs/tags/v') || inputs.publish_registries\r\n"
    assert rel_raw.count(old_if) == 3, rel_raw.count(old_if)  # PyPI, npm, and Create Release share the baseline condition
    # Replace only the two registry publish steps (the other occurrence is Create Release)
    rel_raw = rel_raw.replace(
        "      - name: Publish to PyPI\r\n" + old_if,
        "      - name: Publish to PyPI\r\n" + new_if, 1)
    rel_raw = rel_raw.replace(
        "      - name: Publish to npm\r\n" + old_if,
        "      - name: Publish to npm\r\n" + new_if, 1)
    assert rel_raw.count(old_if) == 1, "Create Release if must remain unchanged"
    assert rel_raw.count(new_if) == 2

    old_with = "        with:\r\n          files: |\r\n"
    new_with = "        with:\r\n          tag_name: ${{ inputs.release_tag || github.ref_name }}\r\n          files: |\r\n"
    assert rel_raw.count(old_with) == 1, rel_raw.count(old_with)
    rel_raw = rel_raw.replace(old_with, new_with, 1)
    assert rel_raw.count("\n") == rel_raw.count("\r\n"), "bare LF after release.yml edit"

    assert doc_raw.count("\n") == doc_raw.count("\r\n"), "doc must be pure CRLF before edit"
    doc_anchor = "- 不得用未通过 sha256 校验的资产覆盖 `~/.callwarden/runtime/current/` 中的既有 daemon。\r\n"
    doc_add = (
        doc_anchor
        + "- 手动触发 `workflow_dispatch` 支持两个输入参数：`release_tag`（可选 string，指定 GitHub Release 使用的 tag，留空回退 `github.ref_name`；tag push 忽略此项）与\r\n"
        "  `publish_registries`（可选 boolean，默认 `false`）。默认 `publish_registries=false` 时，`Publish to PyPI` 与 `Publish to npm` 上传步骤跳过（两个 job 本身仍成功，`github-release` 正常执行，"
        "`dist/*` 仍来自 `build-wheels` 构建产物），仅发布 GitHub Release；设为 `true` 时同时发布注册表。tag push（`refs/tags/v*`）始终发布 PyPI/npm 并创建 GitHub Release。\r\n"
    )
    assert doc_raw.count(doc_anchor) == 1
    doc_raw = doc_raw.replace(doc_anchor, doc_add, 1)
    assert doc_raw.count("\n") == doc_raw.count("\r\n"), "bare LF after doc edit"
    return rel_raw, doc_raw


def apply_product_edits() -> dict:
    rel_p = ROOT / ".github" / "workflows" / "release.yml"
    doc_p = ROOT / "docs" / "daemon-release-assets.md"
    before_rel_sha = sha256(rel_p)
    before_doc_sha = sha256(doc_p)
    base_rel_blob = subprocess.run(
        ["git", "show", f"{BASELINE_HEAD}:.github/workflows/release.yml"],
        cwd=str(ROOT), capture_output=True, check=True,
    ).stdout.decode("utf-8")
    rel_new, doc_new = compute_edits(base_rel_blob, doc_p.read_bytes().decode("utf-8"))
    rel_p.write_bytes(rel_new.encode("utf-8"))
    doc_p.write_bytes(doc_new.encode("utf-8"))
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
    report_req = f"req-req05-disp-{TASK_ID}-report-{uuid.uuid4().hex[:10]}"
    s_ev_rel = f"{EV_REL}/manifest.json"
    s_ev_hash = ""
    manifest: dict = {}
    try:
        LOGS.mkdir(parents=True, exist_ok=True)
        head0 = subprocess.run(["git", "rev-parse", "HEAD"], cwd=str(ROOT), capture_output=True,
                               text=True, check=True).stdout.strip()
        br0 = subprocess.run(["git", "branch", "--show-current"], cwd=str(ROOT), capture_output=True,
                             text=True, check=True).stdout.strip()
        tracked_dirty = subprocess.run(["git", "diff", "--name-only"], cwd=str(ROOT), capture_output=True,
                                       text=True, check=True).stdout.strip()
        staged0 = subprocess.run(["git", "diff", "--cached", "--name-only"], cwd=str(ROOT),
                                 capture_output=True, text=True, check=True).stdout.strip()
        assert head0 == BASELINE_HEAD, (head0, BASELINE_HEAD)
        assert br0 == BRANCH, br0
        assert not tracked_dirty, f"unexpected tracked dirty files: {tracked_dirty}"
        assert not staged0, f"unexpected pre-staged files: {staged0}"

        st0 = rpc("task.status", {"task_id": TASK_ID, "workspace_instance_id": WS_INSTANCE})
        step_map = {s["step_id"]: s for s in st0.get("steps", [])}
        assert step_map[STEP_ID]["status"] == "pending", step_map[STEP_ID]["status"]
        assert step_map[STEP_ID]["action"] == "fix_defect"
        ls0 = rpc("lease.status", {"task_id": TASK_ID, "role": LEASE_ROLE})
        assert ls0.get("status") != "active", ls0
        check_projection("00_preflight")

        bundle = rpc("task.prompt.compile", {"task_id": TASK_ID})
        prompt_hash = bundle["contract"]["role_contract_prompt_hash"]
        assert prompt_hash == PROMPT_HASH_EXPECTED, prompt_hash
        assert bundle["contract"]["task_contract_hash"] == TC_HASH
        assert bundle["contract"]["role_contract_hash"] == RC_HASH
        assert bundle["contract"]["role_contract_revision_id"] == RCR_ID
        contract_claim = {"skill_id": "none", "skill_version": "", "prompt_hash": prompt_hash}
        write_json(LOGS / "00_prompt_contract.json",
                   {"contract": bundle["contract"], "contract_claim": contract_claim})

        reg = rpc("agent.register", {
            "agent_id": IDENTITY["agent_id"],
            "agent_name": "REQ-05 executor dispatch decoupling fix_defect (D-REQ05-3DF94E58-EXEC-DISP-001)",
            "capabilities": ["cw-executor-release-dispatch-decoupling"],
            "identity": IDENTITY,
        })
        assert reg.get("status") == "registered" or reg.get("agent_id") == IDENTITY["agent_id"], reg
        write_json(LOGS / "01_register_receipt.json", {k: reg.get(k) for k in FIVE + ("status",)})

        lease = rpc("lease.acquire", {
            "task_id": TASK_ID, "role": LEASE_ROLE, "ttl_seconds": 3600, "identity": IDENTITY})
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

        check_projection("pre_claim")
        claim_req = f"req-req05-disp-{TASK_ID}-claim-{uuid.uuid4().hex[:8]}"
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
        write_json(LOGS / "03_claim_receipt.json", {"request_id": claim_req, "response": claim})
        assert claim.get("step_id", STEP_ID) == STEP_ID, claim
        assignment_id = claim.get("assignment_id")
        asg_res = cli(["task", "assignment-status", TASK_ID, "--step-id", STEP_ID, "--json"])
        if asg_res["returncode"] == 0:
            rows = json.loads(asg_res["stdout"]).get("assignments") or []
            own = [r for r in rows if r.get("step_id") == STEP_ID and r.get("status") == "claimed"
                   and r.get("holder_session_id") == SESSION_ID]
            if own:
                assignment_id = assignment_id or own[0].get("assignment_id")
                write_json(LOGS / "03_assignment_row.json", own[0])
        RECEIPTS["claim"] = {"request_id": claim_req, "assignment_id": assignment_id, "response": claim}
        log(f"CLAIM_OK step={STEP_ID} assignment={assignment_id}")

        edits = apply_product_edits()
        write_text(LOGS / "release-doc-disp.diff", edits["diff_text"])
        write_json(LOGS / "release-doc-sha256.json",
                   {"release_before_worktree_sha256": edits["release_before_worktree_sha256"],
                    "release_after_sha256": edits["release_after_sha256"]})
        log(f"EDITS_APPLIED release_sha={edits['release_after_sha256']}")

        val_script = SCRIPTS / "disp_validate.py"
        p_val = subprocess.run([sys.executable, str(val_script)], cwd=str(ROOT),
                               capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=600)
        write_text(LOGS / "disp-validation-console.txt",
                   f"argv={[sys.executable, str(val_script)]} cwd={ROOT}\nrc={p_val.returncode}\n\n--- stdout ---\n{p_val.stdout}\n--- stderr ---\n{p_val.stderr}\n")
        for pc in RUN.rglob("__pycache__"):
            shutil.rmtree(pc, ignore_errors=True)
        if p_val.returncode != 0:
            raise RuntimeError(f"disp_validate.py failed rc={p_val.returncode}: {p_val.stdout[-2000:]} {p_val.stderr[-1500:]}")
        val_data = json.loads((LOGS / "validation-artifacts" / "disp-validation.json").read_text(encoding="utf-8"))
        log("DISP_VALIDATION_PASS")

        neg_pass = sum(1 for n in val_data["negatives"] if n["passed"])
        md = f"""# REQ-05 fix_defect 整改（方案 A：解耦 PyPI/npm 首发与 GitHub Release 验证）

- dispatch_id: `{DISPATCH_ID}`；task_id: `{TASK_ID}`；step_id: `{STEP_ID}`
- source_verdict_id: `{SOURCE_VERDICT}`；source_handoff_event_id: `{SOURCE_HANDOFF_EVENT}`（`adjudicator_returned`，Finding ADJ-R2-1 `owner_route=executor`）
- 基线 HEAD: `{BASELINE_HEAD}`；分支 `{BRANCH}`；本人全新身份 `agent_id={IDENTITY['agent_id']}`，`agent_instance_id={IDENTITY['agent_instance_id']}`。
- 改动白名单：`.github/workflows/release.yml`、`docs/daemon-release-assets.md`（仅 §6 补一条手动 dispatch 参数说明）及本证据目录。
- `release.yml` 纯 CRLF 保留（bare LF=0），SHA-256 `{edits['release_after_sha256']}`。

## 实现内容

1. `on.workflow_dispatch.inputs` 新增 `release_tag`（string，required=false，default=''）与 `publish_registries`（boolean，required=false，default=false）。
2. 仅给上传步骤加守卫（job 级无 `if`，不引入 `always()`）：
   - `Publish to PyPI` / `Publish to npm`：`if: startsWith(github.ref, 'refs/tags/v') || inputs.publish_registries`。
   - 默认手动 dispatch（`publish_registries=false`）时两个上传步骤 skipped，而 `publish-pypi` 与 `build-npm` job 本身仍 success，`github-release`（`needs: [publish-pypi, build-npm, build-daemon-assets]`）不被连带 skip。
   - `dist/*` 由 `github-release` 直接从 `build-wheels` 上传的 `wheels-*` artifact 下载得到，不依赖 PyPI 上传，因此 Release 资产完整且非伪造；`build-wheels` 与 `build-daemon-assets` 未改。
3. `Create Release` `if` 保持不变，`with` 新增 `tag_name: ${{{{ inputs.release_tag || github.ref_name }}}}`：tag push 回退 `github.ref_name`（行为不变），分支手动 dispatch 用 `release_tag` 指定 tag（空则回退 `ref_name`）。
4. `Verify daemon assets and write SHA-256SUMS`（`newline="\\n"`、`lstrip("*")`）逐字未变；无 macOS runner。

## 验证（全部本地通过）

- `yaml.safe_load`（`on`/`True` 兼容）与全部结构断言、7 个 `uses:` 全 40-hex SHA pin、guard needle `macos-latest|macos-1[0-9]` 0 命中（负探针检出 `macos-latest` 与 `macos-14`）。
- 表达式真值矩阵 5 场景全部 PASS：tag push（无 inputs / 显式 false）→ PyPI/npm/Release 全 true、`tag_name=v0.3.28`；dispatch `publish_registries=false` → PyPI/npm step false、Release true、`tag_name=release_tag`（空 tag 回退 `ref_name` 亦验证）；dispatch `publish_registries=true` → PyPI/npm true。
- 内联 Python 与完整 Git Bash Verify `run` 块回归：2 组正例（`-t` 旁车+Linux 旁车、原始默认 `*` 旁车）rc=0 且 `SHA-256SUMS` 原始字节 CR=0/LF=3、`sha256sum -c --status` 通过；{neg_pass}/{len(val_data['negatives'])} 负例全部 inline rc=1、完整 Git Bash rc≠0、`::error::` 且无 Traceback。

## 边界与限制

- 未推送分支/tag、未触发远端 workflow_dispatch、未发布远端 Release；AC-05 真实远端发布与 Tester 下载/校验/放置/`daemon ping` 验收由后续获准链路执行。
- Finding ADJ-R2-2（`owner_route=planner`：PyPI/npm 外部 404 与版本号偏差）按要求只复查、不改代码；未触碰 `pyproject.toml`/`package.json`/`ci.yml`。
"""
        write_text(RUN / "steps" / "exec-disp-remediation.md", md)

        manifest = build_manifest()
        write_json(RUN / "manifest.json", manifest)
        s_ev_hash = "sha256:" + sha256(RUN / "manifest.json")
        mirrored = mirror_evidence()
        for entry in manifest["files"]:
            assert sha256(CANONICAL / entry["path"]) == entry["sha256"], entry["path"]
        assert sha256(TRUST / "manifest.json") == sha256(RUN / "manifest.json")
        log(f"MANIFEST_READY files={len(manifest['files'])} mirrored={len(mirrored)} hash={s_ev_hash}")

        snap, snap_raw = publish_snapshot()
        write_json(LOGS / "10_snapshot_publish.json", snap_raw)

        result_text = (
            f"[{TASK_ID}] fix_defect dispatch decoupling FIXED (step {STEP_ID}, source verdict {SOURCE_VERDICT}, "
            f"source handoff {SOURCE_HANDOFF_EVENT}, Finding ADJ-R2-1 owner_route=executor). "
            "on.workflow_dispatch.inputs added release_tag (string, required=false, default='') and publish_registries "
            "(boolean, required=false, default=false). Only upload steps gated: Publish to PyPI and Publish to npm if="
            f"{val_data['structure']['pypi_if']}; job-level if absent on publish-pypi/build-npm/github-release (no always()), "
            "so skipped upload steps leave publish-pypi and build-npm jobs success and github-release (needs 3 jobs unchanged) "
            "runs; dist/* in github-release is downloaded from build-wheels wheels-* artifacts (build-wheels and build-daemon-assets "
            "jobs unchanged vs 704fe48f). Create Release if unchanged, with.tag_name="
            f"{val_data['structure']['tag_name']}. Verify daemon assets inline Python and full run block byte-identical to "
            f"baseline (newline='\\n' and lstrip('*') preserved). release.yml pure CRLF (bare_lf=0, sha256={edits['release_after_sha256']}). "
            "Verification: yaml.safe_load (on/True compatible) + structure + 7 uses all 40-hex SHA + macOS guard needle 0 hits "
            "(negative probe detected macos-latest & macos-14) PASS; expression truth matrix 5/5 PASS (tag push publishes "
            "PyPI/npm + Release tag_name=v0.3.28; dispatch publish_registries=false skips only PyPI/npm steps, Release runs "
            "with release_tag and falls back to ref_name when empty; dispatch publish_registries=true publishes registries); "
            f"real Git Bash inline + full Verify run regression 2 positives CR=0/LF=3 sha256sum -c --status OK and {neg_pass}/9 "
            "negatives all fail-closed with ::error:: and no Traceback. docs/daemon-release-assets.md §6 one bullet added for "
            f"release_tag/publish_registries. Evidence {s_ev_rel} hash={s_ev_hash} ({len(mirrored)} files mirrored to canonical). "
            "LIMITATIONS: remote push / workflow_dispatch / GitHub Release NOT triggered in this step; AC-05 real remote release "
            "and Tester download/check/ping verification remain for subsequent authorized stages; Finding ADJ-R2-2 "
            "(owner_route=planner, registry 404 and version skew) reviewed only, pyproject.toml/package.json/ci.yml untouched. "
            "No apply/close/supersede/step.resolve."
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
        assert RECEIPTS["report"]["step_status_after_report"] == "done", st_after
        assert st_after.get("status") == "review", f"task status after report={st_after.get('status')}"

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
        assert ".github/workflows/release.yml" in staged and "docs/daemon-release-assets.md" in staged

        commit_p = subprocess.run(["git", "commit", "-m", COMMIT_MSG], cwd=str(ROOT),
                                  capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=120)
        assert commit_p.returncode == 0, f"git commit rc={commit_p.returncode}: {commit_p.stdout} {commit_p.stderr}"
        commit_sha = subprocess.run(["git", "rev-parse", "HEAD"], cwd=str(ROOT), capture_output=True,
                                    text=True, check=True).stdout.strip()
        parent_sha = subprocess.run(["git", "rev-parse", "HEAD^"], cwd=str(ROOT), capture_output=True,
                                    text=True, check=True).stdout.strip()
        assert parent_sha == BASELINE_HEAD, (parent_sha, BASELINE_HEAD)
        diff_range = subprocess.run(
            ["git", "diff", f"{BASELINE_HEAD}..HEAD", "--", ".github/workflows/release.yml", "docs/daemon-release-assets.md"],
            cwd=str(ROOT), capture_output=True, text=True, encoding="utf-8", errors="replace", check=True).stdout
        write_text(LOGS / "post-commit-704fe48f..HEAD.diff", diff_range)
        RECEIPTS["commit"] = {"commit": commit_sha, "parent": parent_sha, "message": COMMIT_MSG, "staged_files": staged}
        log(f"COMMIT_OK {commit_sha} (parent {parent_sha})")

        write_json(RUN / "manifest_post_commit.json", {
            "commit": commit_sha, "parent": parent_sha, "staged_files": staged,
            "manifest_path": s_ev_rel, "manifest_sha256": s_ev_hash,
            "manifest_sha256_unchanged_check": sha256(RUN / "manifest.json") == s_ev_hash.removeprefix("sha256:"),
        })
        mirror_evidence()

        ho_req = f"req-req05-disp-{TASK_ID}-handoff-{uuid.uuid4().hex[:8]}"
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
        err = {"type": type(exc).__name__, "message": scrub(str(exc))[:3000], "generated_at_utc": now_utc()}
        write_json(LOGS / "99_driver_error.json", err)
        RECEIPTS["status"] = "error"
        RECEIPTS["error"] = err
        log("DISP_DRIVER_ERROR " + json.dumps(err, ensure_ascii=False))
        rc = 1
    finally:
        if raw_token:
            try:
                rel = rpc("lease.release", {
                    "task_id": TASK_ID, "role": LEASE_ROLE, "token": raw_token,
                    "identity": IDENTITY,
                    "request_id": f"req-req05-disp-lease-release-{uuid.uuid4().hex}"})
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
            g_end = proj_end.get("governance") or proj_end
            final_state = {
                "lease_status_readback": {k: ls_end.get(k) for k in
                                          ("status", "lease_id", "fencing_counter", "agent_id", "session_id", "expires_at", "released_at")},
                "task_status": {k: st_end.get(k) for k in ("status", "lifecycle_status", "workflow_status")},
                "steps": [{"step_id": s.get("step_id"), "action": s.get("action"), "status": s.get("status")}
                          for s in st_end.get("steps", [])],
                "governance_projection_summary": {k: g_end.get(k) for k in
                                                   ("decision", "action", "next_role", "step_id", "state", "review")},
                "manifest_sha256_still_matches_report": (
                    sha256(TRUST / "manifest.json") == sha256(RUN / "manifest.json")
                    if (TRUST / "manifest.json").is_file() and (RUN / "manifest.json").is_file() else None),
            }
            write_json(LOGS / "95_final_state.json", final_state)
            RECEIPTS["final_state"] = final_state
            log(f"FINAL_STATE task_status={final_state['task_status']} lease={ls_end.get('status')} decision={g_end.get('decision')} action={g_end.get('action')}")
        except Exception as exc:  # noqa: BLE001
            log("FINAL_STATE_ERROR " + type(exc).__name__ + ": " + scrub(str(exc))[:300])
            rc = 1
        try:
            known = {e["path"] for e in manifest.get("files", [])}
            known.add(s_ev_rel)
            post_files = []
            for p in sorted(RUN.rglob("*")):
                if p.is_file() and "__pycache__" not in p.parts and not p.name.endswith(".pyc") and p.name != "manifest_post_handoff.json":
                    rel_p = p.relative_to(ROOT).as_posix()
                    if rel_p not in known:
                        post_files.append({"path": rel_p, "sha256": sha256(p), "category": "post-report-receipts"})
            write_json(RUN / "manifest_post_handoff.json", {
                "manifest_path": s_ev_rel,
                "manifest_sha256": s_ev_hash,
                "manifest_sha256_unchanged": (
                    sha256(RUN / "manifest.json") == s_ev_hash.removeprefix("sha256:") if s_ev_hash else None),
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
        if raw_token:
            leaks = []
            for base in (RUN, TRUST):
                if base.is_dir():
                    for p in base.rglob("*"):
                        if p.is_file() and raw_token.encode("utf-8") in p.read_bytes():
                            leaks.append(str(p))
            if leaks:
                log("CRITICAL_TOKEN_LEAK_DETECTED " + repr(leaks))
                rc = 2
            else:
                log("TOKEN_LEAK_SELF_CHECK_OK files_scanned_clean")
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
