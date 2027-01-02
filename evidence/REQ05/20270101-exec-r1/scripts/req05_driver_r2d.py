# -*- coding: utf-8 -*-
"""Controlled single-process governance driver for REQ-05 / AC-05 (r2d cwd+lease.status+waiting+release-reqid patch).

D-REQ05-3DF94E58-EXEC-002 / T-1798817233287-3df94e58 / two steps:
  S-1798817233349-41ab12c0 (audit) -> S-1798817233351-41bdb254 (implement)

Lease discipline: agent.register -> lease.acquire(implementer) -> claim S1 ->
report S1 -> claim S2 -> apply whitelisted payloads -> report S2 -> handoff ->
finally lease.release. All in ONE process with the same registered identity.
Raw lease token never leaves process memory (scrubbed from all logs/evidence).
"""
from __future__ import annotations

import hashlib
import json
import os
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
SCRIPTS = ROOT / "evidence" / "REQ05" / "20270101-exec-r1" / "scripts"
RUN = ROOT / "evidence" / "REQ05" / "20270101-exec-r1"
TRUST = CANONICAL / "evidence" / "REQ05" / "20270101-exec-r1"
LOGS = RUN / "logs"
CW_EXE = r"C:\Users\wanpi\AppData\Roaming\Python\Python314\Scripts\cw.exe"
PY314 = r"C:\Python314\python.exe"
DB_PATH = r"C:/Users/wanpi/.callwarden/callwarden.db"

DISPATCH_ID = "D-REQ05-3DF94E58-EXEC-002"
TASK_ID = "T-1798817233287-3df94e58"
S1 = "S-1798817233349-41ab12c0"
S2 = "S-1798817233351-41bdb254"
WS_ID = 1
WS_INSTANCE = "4baea3ff12c2ea5c"
TC_ID = "TC-T-1798817233287-3df94e58"
TC_REV = 1
TC_HASH = "sha256:5bef31fda2e007120ba446e2e21da93f194ce45967860dcfbfd7cee283ffcc2a"
RCR_ID = "rcr-T-1798817233287-3df94e58-executor-r1"
RC_HASH = "sha256:e438cfdd08ac14866f409e71685743dc03e04603df01718c86b8fed0d5a6b5a1"
PROMPT_HASH_EXPECTED = "sha256:705520c23d40aafb3d509b167381291daba41b06377c26871c3938d3b24efbed"
BASELINE = "555dd1daed04ce47016c28ef14fa450edbecebf2"
BRANCH = "alm/req05-T-1798817233287-3df94e58"

AGENT_ID = "dsh-req05-exec-3df94e58-r2"
INSTANCE_ID = "dsh-req05-exec-3df94e58-r2-inst-20270101"
SESSION_ID = "sess-dsh-req05-exec-3df94e58-r2-" + uuid.uuid4().hex[:16]
MODEL_ID = "Tencent-Hunyuan-Hy"
ROLE = "executor"
LEASE_ROLE = "implementer"
FIVE = ("agent_id", "agent_instance_id", "session_id", "model_id", "role")
IDENTITY = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "model_id": MODEL_ID,
    "role": ROLE,
}

client = HttpDaemonRpcClient()
raw_token = ""
lease_info: dict = {}
contract_claim: dict = {}
RECEIPTS: dict = {"dispatch_id": DISPATCH_ID, "task_id": TASK_ID,
                  "identity": {k: IDENTITY[k] for k in FIVE}}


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
    print(f"[REQ05 r2 {datetime.now(timezone.utc).strftime('%H:%M:%S')}Z] {scrub(str(msg))}", flush=True)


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
        p.setdefault("request_id", f"req-req05-r2-{uuid.uuid4().hex[:12]}")
    resp = client.call(method, p)
    s = scrub(resp)
    if isinstance(resp, dict) and (resp.get("error") or resp.get("status") == "error"):
        raise RuntimeError(f"{method} rejected: {s[:1500]}")
    return resp


def cli_projection() -> dict:
    p = subprocess.run([CW_EXE, "task", "governance-projection", TASK_ID, "--json"],
                       cwd=str(CANONICAL), capture_output=True, text=True, encoding="utf-8", errors="replace")
    if p.returncode != 0:
        raise RuntimeError(f"governance-projection rc={p.returncode}: {p.stderr[-800:]}")
    return json.loads(p.stdout)


def read_projection() -> dict:
    return rpc("task.next_action", {"task_id": TASK_ID, "workspace_instance_id": WS_INSTANCE})


def pre_write_projection(expected_step: str, expected_action: str, *, own_lease_active: bool = False) -> dict:
    """Live CLI governance projection re-read before every governance write."""
    p = cli_projection()
    g = p["governance"]
    assert p["task_id"] == TASK_ID
    assert p["step_id"] == expected_step, (p["step_id"], expected_step)
    assert g["task_contract"]["hash"] == TC_HASH, g["task_contract"]
    assert g["role_contract"]["hash"] == RC_HASH, g["role_contract"]
    assert g["role_contract"]["revision_id"] == RCR_ID, g["role_contract"]
    assert g["authorization"]["lease_role"] == LEASE_ROLE, g["authorization"]
    if own_lease_active:
        assert (g["decision"], g["action"]) in (("READY", "CLAIM"), ("WAITING", "WAIT")), (g["decision"], g["action"])
    else:
        assert g["decision"] == "READY" and g["action"] == "CLAIM", (g["decision"], g["action"])
    assert p["current_step"]["action"] == expected_action, p["current_step"]
    write_json(LOGS / f"projection_pre_{expected_step}.json", p)
    return p


def publish_snapshot() -> tuple[str, dict]:
    p = subprocess.run([CW_EXE, "daemon", "publish", WS_INSTANCE, DB_PATH],
                       cwd=str(CANONICAL), capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=180)
    if p.returncode != 0:
        raise RuntimeError(f"snapshot.publish rc={p.returncode}: {(p.stdout + p.stderr)[-800:]}")
    parsed = json.loads(p.stdout)
    snap = str(parsed.get("snapshot_id") or "").lower()
    assert re.fullmatch(r"[0-9a-f]{16}", snap), parsed
    assert parsed.get("workspace_instance_id") == WS_INSTANCE, parsed
    return snap, parsed


def verify_own_lease() -> dict:
    ls = rpc("lease.status", {"task_id": TASK_ID, "role": LEASE_ROLE})
    assert ls.get("status") == "active", ls
    assert ls.get("lease_id") == lease_info["lease_id"], (ls, lease_info)
    assert ls.get("fencing_counter") == lease_info["fencing_counter"], (ls, lease_info)
    for field in ("agent_id", "session_id", "model_id"):
        assert ls.get(field) == IDENTITY[field], (field, ls)
    if ls.get("agent_instance_id"):  # daemon legacy_identity_v1 lease.status may omit instance
        assert ls.get("agent_instance_id") == INSTANCE_ID, ls
    assert float(ls["expires_at"]) > time.time(), ls
    return ls


def claim_step(step_id: str, tag: str) -> dict:
    pre_write_projection(step_id, "audit" if tag == "S1" else "implement", own_lease_active=True)
    req = f"req-req05-r2-{TASK_ID}-{tag}-claim"
    claim = rpc("task.claim", {
        "task_id": TASK_ID, "agent_session_id": SESSION_ID, "identity": IDENTITY,
        "lease_token": raw_token, "fencing_counter": lease_info["fencing_counter"],
        "contract_claim": contract_claim, "request_id": req,
    })
    proj = read_projection()
    asg_res = cli(["task", "assignment-status", TASK_ID, "--step-id", step_id, "--json"])
    assert asg_res["returncode"] == 0, asg_res
    rows = json.loads(asg_res["stdout"]).get("assignments") or []
    own = [r for r in rows if r.get("step_id") == step_id and r.get("status") == "claimed"
           and r.get("holder_session_id") == SESSION_ID]
    assert own, (step_id, rows)
    assert proj.get("step_id") == step_id, (proj.get("step_id"), step_id)
    rec = {"step_id": step_id, "request_id": req, "assignment_id": own[0].get("assignment_id"),
           "response": claim, "own_assignment": own[0],
           "projection_after_claim": {k: proj.get(k) for k in (
               "lifecycle_status", "workflow_status", "step_id", "decision", "action", "next_action")}}
    write_json(LOGS / f"{tag}_claim_receipt.json", rec)
    log(f"CLAIM_OK {tag} step={step_id} assignment={own[0].get('assignment_id')} event={claim.get('event_id')}")
    return rec


def cli(args: list[str]) -> dict:
    p = subprocess.run([CW_EXE, *args], cwd=str(CANONICAL), capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=240)
    return {"argv": args, "returncode": p.returncode, "stdout": scrub(p.stdout), "stderr": scrub(p.stderr)}


def report_step(step_id: str, tag: str, result: str, evidence_rel: str, evidence_hash: str) -> dict:
    pre_write_projection(step_id, "audit" if tag == "S1" else "implement", own_lease_active=True)
    snap, snap_raw = publish_snapshot()
    write_json(LOGS / f"{tag}_snapshot_publish.json", snap_raw)
    req = f"req-req05-r2-{TASK_ID}-{tag}-report"
    params = {
        "task_id": TASK_ID, "step_id": step_id, "agent_session_id": SESSION_ID,
        "identity": IDENTITY, "workspace_instance_id": WS_INSTANCE,
        "snapshot_id": snap, "summary": result, "result": result, "success": True,
        "evidence_path": evidence_rel, "evidence_hash": evidence_hash,
        "contract_claim": contract_claim, "request_id": req,
        "lease_token": raw_token, "fencing_counter": lease_info["fencing_counter"],
    }
    resp = rpc("task.report", params)
    proj = read_projection()
    rec = {"step_id": step_id, "request_id": req, "snapshot_id": snap,
           "evidence_path": evidence_rel, "evidence_hash": evidence_hash,
           "response": resp,
           "projection_after_report": {k: proj.get(k) for k in (
               "lifecycle_status", "workflow_status", "current_role", "next_role",
               "next_action", "decision", "action", "step_id", "review")}}
    write_json(LOGS / f"{tag}_report_receipt.json", rec)
    log(f"REPORT_OK {tag} snapshot={snap} event={resp.get('event_id')} "
        f"next_step={rec['projection_after_report']['step_id']}")
    return rec


def mirror_evidence() -> list[str]:
    """Mirror candidate evidence dir to daemon trust root (mirror only, no other root files)."""
    if TRUST.exists():
        shutil.rmtree(TRUST)
    shutil.copytree(RUN, TRUST)
    mirrored = []
    for p in sorted(RUN.rglob("*")):
        if p.is_file():
            rel = p.relative_to(ROOT).as_posix()
            assert rel.startswith("evidence/REQ05/20270101-exec-r1/"), rel
            t = CANONICAL / rel
            assert t.is_file() and sha256(t) == sha256(p), rel
            mirrored.append(rel)
    return mirrored


def build_manifest(extra: dict | None = None) -> dict:
    files = []
    for p in sorted(RUN.rglob("*")):
        if p.is_file() and p.name != "manifest.json":
            files.append({"path": p.relative_to(ROOT).as_posix(), "sha256": sha256(p), "bytes": p.stat().st_size})
    return {
        "schema": "cw-req05-exec-r1-manifest/v1",
        "dispatch_id": DISPATCH_ID, "task_id": TASK_ID,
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
        "files": files,
        "extra": extra or {},
    }


def run_script(argv: list[str], cwd: Path = ROOT) -> dict:
    p = subprocess.run(argv, cwd=str(cwd), capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=600)
    rec = {"argv": argv, "cwd": str(cwd), "returncode": p.returncode,
           "stdout": scrub(p.stdout), "stderr": scrub(p.stderr)}
    if p.returncode != 0:
        raise RuntimeError(f"script failed rc={p.returncode}: {rec['stdout'][-1000:]} {rec['stderr'][-1000:]}")
    return rec


def git(args: list[str]) -> str:
    p = subprocess.run(["git", *args], cwd=str(ROOT), capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=180)
    if p.returncode != 0:
        raise RuntimeError(f"git {' '.join(args)} rc={p.returncode}: {p.stderr[-800:]}")
    return (p.stdout or "").strip()


def commit_candidate() -> dict:
    whitelist = [
        ".github/workflows/release.yml",
        "docs/daemon-release-assets.md",
        "evidence/REQ05/20270101-exec-r1",
    ]
    git(["add", "--", *whitelist])
    staged = git(["diff", "--cached", "--name-only"]).splitlines()
    allowed = set(whitelist)
    for s in staged:
        assert s == ".github/workflows/release.yml" or s == "docs/daemon-release-assets.md" \
            or s.startswith("evidence/REQ05/20270101-exec-r1/"), f"unexpected staged path: {s}"
    assert set(staged) >= {".github/workflows/release.yml", "docs/daemon-release-assets.md"}, staged
    msg = f"[{TASK_ID}] REQ-05 daemon release assets (Windows/Linux) + SHA-256SUMS + install guide"
    git(["commit", "-m", msg])
    sha = git(["rev-parse", "HEAD"])
    assert TASK_ID in git(["log", "-1", "--format=%B"])
    return {"commit": sha, "subject": msg, "staged": staged,
            "tree": git(["rev-parse", "HEAD^{tree}"]),
            "show_stat": git(["show", "--stat", "--format=", "HEAD"])}


def main() -> int:
    global raw_token, lease_info, contract_claim
    try:
        log(f"START dispatch={DISPATCH_ID} identity={AGENT_ID}/{INSTANCE_ID}")
        assert git(["rev-parse", "HEAD"]) == BASELINE
        assert git(["branch", "--show-current"]) == BRANCH

        # 0. live pre-flight projection + dynamic prompt hash (G3)
        pre0 = cli_projection()
        assert pre0["step_id"] == S1 and pre0["decision"] == "READY"
        bundle = rpc("task.prompt.compile", {"task_id": TASK_ID})
        prompt_hash = bundle["contract"]["role_contract_prompt_hash"]
        assert prompt_hash == PROMPT_HASH_EXPECTED, prompt_hash
        assert bundle["contract"]["task_contract_hash"] == TC_HASH
        assert bundle["contract"]["role_contract_hash"] == RC_HASH
        contract_claim = {"skill_id": "none", "skill_version": "",
                          "prompt_hash": prompt_hash}
        RECEIPTS["prompt_bundle_contract"] = bundle["contract"]
        write_json(LOGS / "00_prompt_contract.json", {"contract": bundle["contract"],
                                                      "contract_claim": contract_claim})
        write_json(LOGS / "00_preflight_projection.json", pre0)

        # 1. register + lease.acquire(implementer), same process
        reg = rpc("agent.register", {
            "agent_id": AGENT_ID,
            "agent_name": "REQ-05 executor r2 (D-REQ05-3DF94E58-EXEC-002)",
            "capabilities": ["cw-executor-release-assets"],
            "identity": IDENTITY,
        })
        RECEIPTS["register"] = {k: reg.get(k) for k in FIVE + ("status",)}
        write_json(LOGS / "01_register_receipt.json", RECEIPTS["register"])
        assert RECEIPTS["register"]["session_id"] == SESSION_ID
        lease = rpc("lease.acquire", {
            "task_id": TASK_ID, "role": LEASE_ROLE, "ttl_seconds": 3600,
            "identity": IDENTITY})
        raw_token = lease.get("token") or lease.get("lease_token") or ""
        assert raw_token, f"lease.acquire returned no token keys={sorted(lease.keys())}"
        lease_info = {"lease_id": lease.get("lease_id"), "role": lease.get("role"),
                      "scope_requested": LEASE_ROLE,
                      "fencing_counter": lease.get("fencing_counter"),
                      "expires_at": lease.get("expires_at"), "status": "acquired",
                      "token_sha256": hashlib.sha256(raw_token.encode("utf-8")).hexdigest(),
                      "raw_token_in_evidence": False}
        verify_own_lease()
        write_json(LOGS / "02_lease_acquire_redacted.json", lease_info)
        log(f"LEASE_ACQUIRED lease_id={lease_info['lease_id']} fencing={lease_info['fencing_counter']}")

        # 2. S1 (audit)
        c1 = claim_step(S1, "S1")
        a1 = run_script([PY314, str(SCRIPTS / "s1_audit.py")])
        log("S1_AUDIT " + a1["stdout"].strip())
        s1_md = RUN / "steps" / "S1-audit.md"
        s1_manifest = build_manifest({"step": "S1", "action": "audit",
                                      "baseline": BASELINE, "audit_files": 12})
        s1_manifest_path = RUN / "manifest_S1.json"
        write_json(s1_manifest_path, s1_manifest)
        mirrored = mirror_evidence()
        s1_ev_rel = "evidence/REQ05/20270101-exec-r1/manifest_S1.json"
        s1_ev_hash = "sha256:" + sha256(CANONICAL / s1_ev_rel)
        s1_result = (
            f"[{TASK_ID}] S1 audit PASS (read-only): 12 files SHA-256 + 20 line anchors recorded in "
            f"{s1_ev_rel} (sha256={s1_ev_hash}); evaluated release.yml 10-95 (ubuntu/windows wheels + "
            "Linux sdist, PyPI/npm/GitHub Release dist/* only, no daemon binary/sha256), release/build.py "
            "107-125 (--rust builds cw-daemon), cli/main.py 13858-13981 (run_daemon_mode/_find_cw_daemon_binary), "
            "server/daemon_autostart.py 826-884 (_find_daemon_binary). "
            "BLOCKING scope conflict (owner_route=planner): commit 81852a62 retired macOS (Python static "
            "SQLite + Rust bundled SQLite dual-instance WAL corruption, CI run 39923719831; evidence "
            "docs/testing/ci_malformed_bisect_evidence.md §十三/§十四), and .github/workflows/ci.yml:510-542 "
            "no-macos-artifacts-guard forbids macos runner strings in .github/workflows/. Card literal "
            "'macOS matrix + 3-platform assets' would fail this guard; not an implementation defect. "
            "AC-05 permits 'declared alternative channel'; S2 implements Windows/Linux daemon assets "
            "and declares macOS retirement, escalating the conflict to planner/user."
        )
        r1 = report_step(S1, "S1", s1_result, s1_ev_rel, s1_ev_hash)
        assert r1["projection_after_report"]["step_id"] == S2, r1["projection_after_report"]
        RECEIPTS["S1"] = {"claim": c1, "report": r1, "evidence_path": s1_ev_rel,
                          "evidence_hash": s1_ev_hash, "mirrored_files": len(mirrored)}

        # 3. S2 (implement) — apply whitelisted payloads only AFTER claim
        c2 = claim_step(S2, "S2")
        sys.path.insert(0, str(SCRIPTS))
        import s2_payloads  # noqa: E402
        base_rel = ".github/workflows/release.yml"
        changed_yml, yml_meta = s2_payloads.build_release_yml(ROOT)
        (ROOT / base_rel).write_text(changed_yml, encoding="utf-8")
        (ROOT / "docs" / "daemon-release-assets.md").write_text(s2_payloads.DAEMON_DOC, encoding="utf-8")
        v2 = run_script([PY314, str(SCRIPTS / "s2_validate.py")])
        log("S2_VALIDATION " + v2["stdout"].strip().splitlines()[-3:])

        # Structured finding (owner_route=planner, blocking) + S2 step evidence
        finding = {
            "id": "REQ05-SCOPE-MACOS-81852A62", "severity": "block",
            "scope": "governance", "finding_type": "architecture_scope_conflict",
            "introduced_by_change": False,
            "call_chain": "release.yml build-daemon-assets -> release/build.py::_reject_macos_build; "
                          "ci.yml no-macos-artifacts-guard",
            "impact_radius": "AC-05 三平台字面验收 vs 仓库 macOS 收口裁决",
            "root_cause": "卡片 REQ-05/AC-05 按 F9 要求三平台 daemon 资产，但 commit 81852a62 已裁决收口 macOS，"
                          "并由 ci.yml:510-542 防回归守卫禁止 workflows 目录出现 macos runner",
            "reproduction": "在 .github/workflows/release.yml 加入 macos-latest 矩阵 -> "
                            "no-macos-artifacts-guard 命中 needle 并 exit 1；darwin 上 release/build.py --rust "
                            "经 _reject_macos_build fail-closed；证据 docs/testing/ci_malformed_bisect_evidence.md "
                            "§十三/§十四，CI run 39923719831",
            "impact": "不能按卡片字面发布 macOS daemon 资产；AC-05 改走「声明的替代渠道」路径",
            "minimal_fix": "内部 Planner/主理人修订卡范围或提请用户裁决：A) 接受 Windows+Linux + macOS 收口声明"
                           "（当前实现）；B) 撤销 81852a62 并同步修 ci.yml 守卫、build.py、version.toml、"
                           "SQLite 双实例根因后另立 macOS 资产卡；C) 非 workflows 外部构建渠道（仍需先解根因）",
            "owner_route": "planner", "blocking": True,
            "acceptance": "Reviewer/主理人确认 A/B/C 路线；未确认前不得声称 macOS 资产已发布或 AC-05 三平台全绿",
        }
        finding_sha = write_json(RUN / "steps" / "REQ05-scope-conflict-finding.json", finding)
        s2_md = f"""# S2 Implement — REQ-05 / AC-05 daemon 资产分发渠道

- dispatch_id: `{DISPATCH_ID}`；task_id: `{TASK_ID}`；step_id: `{S2}`
- 候选树分支 `{BRANCH}`，基线 `{BASELINE}`；claim 后仅写入白名单产品路径 2 个：
  `.github/workflows/release.yml`、新文档 `docs/daemon-release-assets.md`（另写本证据目录）。
- 产品改动摘要（基线 release.yml sha256 `{yml_meta['baseline_sha256']}` → 新 `{sha256(ROOT / base_rel)}`）：
  - 新增 `build-daemon-assets` job：windows-amd64 / linux-amd64 / linux-arm64 矩阵，复用
    `python release/build.py --rust` 生成 `cw-daemon(.exe)`，重命名资产并生成 `<asset>.sha256`；
    所有 `uses:` 沿用既有 40-hex SHA pin（0 mutable tag）。
  - `github-release`：`needs` 加 `build-daemon-assets`、`permissions: contents: write`、
    下载 `daemon-*` artifact、fail-closed 校验三平台资产齐全与 sha256 匹配并写 `SHA-256SUMS`、
    上传 daemon 资产与清单（与 `dist/*` wheel/sdist 并存），release body 增加安装指引与 macOS 收口声明。
  - 新文档 `docs/daemon-release-assets.md`：下载 → 校验 sha256 → 放置
    `~/.callwarden/runtime/current/` / PATH / `rust_ext/target/release/` / `CW_DAEMON_BIN` →
    `cw daemon ping` 验证，与 REQ-02 launcher 引导对齐。

## 验证（真实命令与输出见 `logs/s2-validation-console.log`、`logs/s2-validation.json`）

- YAML 解析：`yaml.safe_load` PASS；结构断言（5 jobs、3 平台矩阵、pinned actions、release files/body）PASS。
- CI 守卫复刻：`.github/workflows/` 全域 needle 命中 0；负例注入 `macos-latest` 检出 1（守卫有效）。
- 精确内联脚本提取：`scripts/extracted_verify_daemon_assets.py` sha256
  `{sha256(SCRIPTS / 'extracted_verify_daemon_assets.py')}`，compile PASS。
- 正例：三平台模拟资产打包 + sha256 旁车 + 生成 `SHA-256SUMS`，rc=0，3/3 复算匹配。
- 负例 3 项全 PASS（fail-closed）：缺 linux-arm64 资产、windows-amd64 校验和不匹配、linux-amd64 空文件。
- 本地放置 + daemon ping：`logs/sim-release/placement/` 放置模拟资产（Windows 资产取本机已安装 runtime
  daemon 二进制前 64 KiB 样本，非 CI 新编译产物），`_find_daemon_binary(CW_DAEMON_BIN=...)` 解析命中；
  `cw.exe daemon ping` rc=0、status=ok（对既有本机活 daemon 的 HTTP RPC；未执行放置文件本身）。
- **未验证项**：远端 GitHub Actions 真机干跑未触发（无远端 CI 派发授权）；本轮为
  「本地结构 + 精确内联脚本仿真干跑」，不声称真机通过；macOS 资产不存在且不得假称已发布。

## 结构化 finding（owner_route=planner, blocking）

见 `steps/REQ05-scope-conflict-finding.json`（sha256 `{finding_sha}`）：卡片三平台字面要求与
commit `81852a62` macOS 收口裁决及 `ci.yml` 防回归守卫冲突；Executor 按主理人预检要求实现受支持平台
（Windows + Linux）并在文档声明 macOS 收口 / AC-05 替代渠道路径，升级 Reviewer 与主理人裁决。
"""
        write_text(RUN / "steps" / "S2-implement.md", s2_md)

        # Final manifest + mirror BEFORE report S2 (evidence gate reads trust root)
        manifest = build_manifest({"step": "S2", "action": "implement",
                                   "release_yml_sha256": sha256(ROOT / base_rel),
                                   "doc_sha256": sha256(ROOT / "docs" / "daemon-release-assets.md"),
                                   "validation": json.loads((RUN / "logs" / "s2-validation.json").read_text(encoding="utf-8"))["scope"],
                                   "blocking_finding": {"id": finding["id"], "owner_route": "planner",
                                                        "blocking": True, "sha256": finding_sha}})
        write_json(RUN / "manifest.json", manifest)
        mirrored = mirror_evidence()
        s2_ev_rel = "evidence/REQ05/20270101-exec-r1/manifest.json"
        s2_ev_hash = "sha256:" + sha256(CANONICAL / s2_ev_rel)
        s2_result = (
            f"[{TASK_ID}] S2 implement PASS on supported platforms (Windows amd64 + Linux x86_64/arm64) "
            f"with declared macOS alternative channel; evidence {s2_ev_rel} sha256={s2_ev_hash} "
            f"({len(mirrored)} mirrored files). release.yml + build-daemon-assets job (3-platform daemon "
            "assets + .sha256 sidecars, all actions SHA pinned) + github-release fail-closed verification "
            "and SHA-256SUMS + docs/daemon-release-assets.md (download/verify/place/cw daemon ping). "
            "Verification: yaml.safe_load PASS; structure assertions PASS; guard needle 0 hits (negative "
            "probe detects injected needle); exact inline verify script positives 3/3 and negatives 3/3 "
            "all pass; simulated placement + real `cw daemon ping` rc=0 status=ok against live local daemon. "
            "LIMITATION: local structure + script simulation dry-run only, remote GitHub Actions CI not "
            "triggered; simulated Windows asset is a 64 KiB sample, not a newly compiled CI binary. "
            "STRUCTURED FINDING (owner_route=planner, blocking, id=REQ05-SCOPE-MACOS-81852A62): card "
            "literal '3 platforms incl. macOS' conflicts with commit 81852a62 macOS retirement and "
            ".github/workflows/ci.yml:510-542 no-macos-artifacts-guard; AC-05 served via declared "
            "alternative channel; no macOS asset published; escalate to Reviewer/Planner for A/B/C decision."
        )
        r2 = report_step(S2, "S2", s2_result, s2_ev_rel, s2_ev_hash)
        assert r2["projection_after_report"]["lifecycle_status"] == "review", r2["projection_after_report"]
        RECEIPTS["S2"] = {"claim": c2, "report": r2, "evidence_path": s2_ev_rel,
                          "evidence_hash": s2_ev_hash, "mirrored_files": len(mirrored)}

        # 4. hunk-level commit after report, then incremental post-commit manifest
        commit = commit_candidate()
        RECEIPTS["commit"] = commit
        post = {"post_commit_manifest": True, "commit": commit["commit"],
                "tree": commit["tree"], "staged": commit["staged"],
                "task_report_evidence": {"path": s2_ev_rel, "hash": s2_ev_hash}}
        post_sha = write_json(RUN / "manifest_post_commit.json", post)
        mirror_evidence()
        log(f"COMMIT_OK {commit['commit']} staged={len(commit['staged'])}")

        # 5. handoff (review_pending), live re-read before write
        ho_proj = cli_projection()
        assert ho_proj["lifecycle_status"] == "review" and ho_proj["decision"] in ("READY", "WAITING"), ho_proj
        ho_req = f"req-req05-r2-{TASK_ID}-handoff-r1"
        ho = rpc("task.handoff", {
            "task_id": TASK_ID, "from_role": "executor",
            "outcome": "executor_ready_for_review", "next_role": "reviewer",
            "next_action": "review_current_step",
            "reason": s2_result,
            "independence_requirement": "required",
            "request_id": ho_req,
            "step_id": S2,
            "report_request_id": r2["request_id"],
            "evidence_path": s2_ev_rel,
            "evidence_hash": s2_ev_hash,
            "lease_token": raw_token,
            "fencing_counter": lease_info["fencing_counter"],
            "identity": IDENTITY,
        })
        post_ho = read_projection()
        assert post_ho.get("lifecycle_status") == "review" or "review" in str(post_ho.get("workflow_status")), post_ho
        RECEIPTS["handoff"] = {"request_id": ho_req, "response": ho,
                               "projection_after": {k: post_ho.get(k) for k in (
                                   "lifecycle_status", "workflow_status", "current_role", "next_role",
                                   "next_action", "decision", "action", "review")}}
        write_json(LOGS / "90_handoff_receipt.json", RECEIPTS["handoff"])
        write_json(LOGS / "91_projection_after_handoff.json", post_ho)
        log(f"HANDOFF_OK event={ho.get('event_id')} request_id={ho_req}")

        RECEIPTS["post_commit_manifest"] = {"path": "evidence/REQ05/20270101-exec-r1/manifest_post_commit.json",
                                           "sha256": "sha256:" + post_sha}
        RECEIPTS["status"] = "ok"
        rc = 0
    except Exception as exc:  # noqa: BLE001 fail-closed, preserve originals
        err = {"type": type(exc).__name__, "message": scrub(str(exc))[:3000],
               "generated_at_utc": now_utc()}
        write_json(LOGS / "99_driver_error.json", err)
        RECEIPTS["status"] = "error"
        RECEIPTS["error"] = err
        log("DRIVER_ERROR " + json.dumps(err, ensure_ascii=False))
        rc = 1
    finally:
        if raw_token:
            try:
                rel = rpc("lease.release", {
                    "task_id": TASK_ID, "role": LEASE_ROLE, "token": raw_token,
                    "identity": IDENTITY,
                    "request_id": f"req-req05-r2d-{TASK_ID}-lease-release-{uuid.uuid4().hex[:8]}"})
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
                log("LEASE_RELEASE_ERROR " + type(exc).__name__)
                rc = 1
        try:
            final = read_projection()
            write_json(LOGS / "95_projection_final.json", final)
            RECEIPTS["projection_final"] = {k: final.get(k) for k in (
                "lifecycle_status", "workflow_status", "current_role", "next_role",
                "next_action", "decision", "action", "step_id", "review")}
        except Exception as exc:  # noqa: BLE001
            log("FINAL_PROJECTION_ERROR " + type(exc).__name__)
            rc = 1
        try:
            mirror_evidence()
        except Exception as exc:  # noqa: BLE001
            log("FINAL_MIRROR_ERROR " + type(exc).__name__)
            rc = 1
        write_json(TRUST / "logs" / "99_driver_receipt.json", RECEIPTS)
        write_json(RUN / "logs" / "99_driver_receipt.json", RECEIPTS)
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
