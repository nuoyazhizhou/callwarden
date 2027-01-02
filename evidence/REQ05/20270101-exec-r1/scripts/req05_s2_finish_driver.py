# -*- coding: utf-8 -*-
"""S2-finisher controlled driver for T-1798817233287-3df94e58 (D-REQ05-3DF94E58-EXEC-002).

Context:
- S1 (S-1798817233349-41ab12c0) already claimed and reported `done` by r2d run.
- S2 (S-1798817233351-41bdb254) already claimed by session
  `sess-dsh-req05-exec-3df94e58-r2-f579a843afc94234` (assignment A-c61c1b38454728b8196403a6),
  payloads applied and s2_validate.py passed; r2d crashed on a local log TypeError afterwards.
- Prior leases released. This script resumes S2 with the EXACT registered five-field identity
  and session that claimed S2 (agent.register is INSERT OR REPLACE with identical tuple).

Steps:
  verify state -> agent.register -> lease.acquire(implementer) ->
  re-verify existing S2 payloads + rerun s2_validate.py ->
  write S2 evidence + manifest -> mirror to canonical trust root -> publish snapshot ->
  task.report(S2) -> whitelist commit -> task.handoff(executor_ready_for_review) ->
  finally lease.release (unique request_id).

Raw lease token never leaves process memory.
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
RUN = ROOT / "evidence" / "REQ05" / "20270101-exec-r1"
SCRIPTS = RUN / "scripts"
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
BRANCH = "alm/req05-T-1798817233287-3df94e58"

# Exact five-field identity registered and used to claim S2 (same holder, resumed).
IDENTITY = {
    "agent_id": "dsh-req05-exec-3df94e58-r2",
    "agent_instance_id": "dsh-req05-exec-3df94e58-r2-inst-20270101",
    "session_id": "sess-dsh-req05-exec-3df94e58-r2-f579a843afc94234",
    "model_id": "Tencent-Hunyuan-Hy",
    "role": "executor",
}
SESSION_ID = IDENTITY["session_id"]
LEASE_ROLE = "implementer"
FIVE = ("agent_id", "agent_instance_id", "session_id", "model_id", "role")

client = HttpDaemonRpcClient()
raw_token = ""
lease_info: dict = {}
contract_claim: dict = {}
RECEIPTS: dict = {
    "dispatch_id": DISPATCH_ID,
    "task_id": TASK_ID,
    "mode": "s2_finisher_resume",
    "identity": {k: IDENTITY[k] for k in FIVE},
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
    print(f"[REQ05 finish {datetime.now(timezone.utc).strftime('%H:%M:%S')}Z] {scrub(str(msg))}", flush=True)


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
        p.setdefault("request_id", f"req-req05-fin-{uuid.uuid4().hex[:12]}")
    resp = client.call(method, p)
    s = scrub(resp)
    if isinstance(resp, dict) and (resp.get("error") or resp.get("status") == "error"):
        raise RuntimeError(f"{method} rejected: {s[:1500]}")
    return resp


def cli(args: list[str], cwd: Path = CANONICAL) -> dict:
    p = subprocess.run([CW_EXE, *args], cwd=str(cwd), capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=240)
    return {"argv": args, "returncode": p.returncode, "stdout": scrub(p.stdout), "stderr": scrub(p.stderr)}


def git(args: list[str]) -> str:
    p = subprocess.run(["git", *args], cwd=str(ROOT), capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=180)
    if p.returncode != 0:
        raise RuntimeError(f"git {' '.join(args)} rc={p.returncode}: {p.stderr[-800:]}")
    return (p.stdout or "").strip()


def run_script(argv: list[str]) -> dict:
    p = subprocess.run(argv, cwd=str(ROOT), capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=600)
    rec = {"argv": argv, "cwd": str(ROOT), "returncode": p.returncode,
           "stdout": scrub(p.stdout), "stderr": scrub(p.stderr)}
    if p.returncode != 0:
        raise RuntimeError(f"script failed rc={p.returncode}: {rec['stdout'][-1500:]} {rec['stderr'][-1000:]}")
    return rec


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
        if p.is_file() and p.name not in ("manifest.json",) and "__pycache__" not in p.parts:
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


def main() -> int:
    global raw_token, lease_info, contract_claim
    rc = 1
    try:
        log(f"START S2 finisher identity={IDENTITY['session_id']}")
        assert git(["branch", "--show-current"]) == BRANCH

        # 0. live state check via RPC task.status (from canonical binding)
        st = rpc("task.status", {"task_id": TASK_ID, "workspace_instance_id": WS_INSTANCE})
        steps = {s["step_id"]: s for s in st["steps"]}
        assert steps[S1]["status"] == "done", steps[S1]
        assert steps[S2]["status"] == "in_progress", steps[S2]
        write_json(LOGS / "finish_00_task_status_pre.json", st)
        ls0 = rpc("lease.status", {"task_id": TASK_ID, "role": LEASE_ROLE})
        assert ls0.get("status") != "active", ls0

        bundle = rpc("task.prompt.compile", {"task_id": TASK_ID})
        prompt_hash = bundle["contract"]["role_contract_prompt_hash"]
        assert prompt_hash == PROMPT_HASH_EXPECTED, prompt_hash
        assert bundle["contract"]["task_contract_hash"] == TC_HASH
        assert bundle["contract"]["role_contract_hash"] == RC_HASH
        contract_claim = {"skill_id": "none", "skill_version": "", "prompt_hash": prompt_hash}
        RECEIPTS["prompt_bundle_contract"] = bundle["contract"]
        write_json(LOGS / "finish_00_prompt_contract.json",
                   {"contract": bundle["contract"], "contract_claim": contract_claim})

        # 1. register exact identity + lease.acquire
        reg = rpc("agent.register", {
            "agent_id": IDENTITY["agent_id"],
            "agent_name": "REQ-05 executor r2 S2 finisher (D-REQ05-3DF94E58-EXEC-002)",
            "capabilities": ["cw-executor-release-assets"],
            "identity": IDENTITY,
        })
        assert reg.get("status") == "registered" or reg.get("agent_id") == IDENTITY["agent_id"], reg
        write_json(LOGS / "finish_01_register_receipt.json",
                   {k: reg.get(k) for k in FIVE + ("status",)})

        lease = rpc("lease.acquire", {
            "task_id": TASK_ID, "role": LEASE_ROLE, "ttl_seconds": 3600,
            "identity": IDENTITY})
        raw_token = lease.get("token") or lease.get("lease_token") or ""
        assert raw_token, f"no token in lease.acquire keys={sorted(lease.keys())}"
        lease_info = {"lease_id": lease.get("lease_id"), "role": lease.get("role"),
                      "scope_requested": LEASE_ROLE,
                      "fencing_counter": lease.get("fencing_counter"),
                      "expires_at": lease.get("expires_at"), "status": "acquired",
                      "token_sha256": hashlib.sha256(raw_token.encode("utf-8")).hexdigest(),
                      "raw_token_in_evidence": False}
        write_json(LOGS / "finish_02_lease_acquire_redacted.json", lease_info)
        log(f"LEASE_ACQUIRED lease_id={lease_info['lease_id']} fencing={lease_info['fencing_counter']}")

        # 2. Re-verify S2 payloads already on disk (do NOT re-apply transformation)
        val = run_script([PY314, str(SCRIPTS / "s2_validate.py")])
        log("S2_VALIDATION " + str(val["stdout"].strip().splitlines()[-3:]))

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

        rel_path = ROOT / ".github" / "workflows" / "release.yml"
        doc_path = ROOT / "docs" / "daemon-release-assets.md"
        val_json = json.loads((LOGS / "s2-validation.json").read_text(encoding="utf-8"))
        ext_sha = sha256(SCRIPTS / "extracted_verify_daemon_assets.py")

        s2_md = f"""# S2 Implement — REQ-05 / AC-05 daemon 资产分发渠道

- dispatch_id: `{DISPATCH_ID}`；task_id: `{TASK_ID}`；step_id: `{S2}`
- 候选树分支 `{BRANCH}`；claim 后仅写入白名单产品路径 2 个：
  `.github/workflows/release.yml`、新文档 `docs/daemon-release-assets.md`（另写本证据目录）。
- 产品改动摘要（新 release.yml sha256 `{sha256(rel_path)}`）：
  - 新增 `build-daemon-assets` job：windows-amd64 / linux-amd64 / linux-arm64 矩阵，复用
    `python release/build.py --rust` 生成 `cw-daemon(.exe)`，重命名资产并生成 `<asset>.sha256`；
    所有 `uses:` 沿用既有 40-hex SHA pin（0 mutable tag）。
  - `github-release`：`needs` 加 `build-daemon-assets`、`permissions: contents: write`、
    下载 `daemon-*` artifact、fail-closed 校验资产齐全与 sha256 匹配并写 `SHA-256SUMS`、
    上传 daemon 资产与清单（与 `dist/*` wheel/sdist 并存），release body 增加安装指引与 macOS 收口声明。
  - 新文档 `docs/daemon-release-assets.md`：下载 → 校验 sha256 → 放置
    `~/.callwarden/runtime/current/` / PATH / `rust_ext/target/release/` / `CW_DAEMON_BIN` →
    `cw daemon ping` 验证，与 REQ-02 launcher 引导对齐。

## 验证（真实命令与输出见 `logs/s2-validation-console.log`、`logs/s2-validation.json`）

- YAML 解析：`yaml.safe_load` PASS；结构断言（5 jobs、3 平台矩阵、pinned actions、release files/body）PASS。
- CI 守卫复刻：`.github/workflows/` 全域 needle 命中 0；负例注入 `macos-latest` 检出 1（守卫有效）。
- 精确内联脚本提取：`scripts/extracted_verify_daemon_assets.py` sha256 `{ext_sha}`，compile PASS。
- 正例：三平台模拟资产打包 + sha256 旁车 + 生成 `SHA-256SUMS`，rc=0，3/3 复算匹配。
- 负例 3 项全 PASS（fail-closed）：缺 linux-arm64 资产、windows-amd64 校验和不匹配、linux-amd64 空文件。
- 本地放置 + daemon ping：`_find_daemon_binary(CW_DAEMON_BIN=...)` 解析命中模拟放置文件；
  `cw.exe daemon ping` rc=0、status=ok（对既有本机活 daemon 的 HTTP RPC；未执行放置的 64 KiB 样本文件本身）。

## 未验证项与限制（如实披露）

- 远端 GitHub Actions 真机干跑未触发（无远端 CI 派发授权）；本轮为「本地结构 + 精确内联脚本仿真干跑」，
  不声称真机通过；macOS 资产不存在且不得假称已发布。
- 模拟 Windows 资产取本机已安装 runtime daemon 二进制前 64 KiB 样本，非 CI 新编译产物。

## 驱动失败恢复与分版说明（不可变证据纪律）

- r2a（cwd 注入候选树 fail-closed）、r2b（lease.status instance 断言）、r2c（租约持有期 READY 断言 +
  release 固定 request_id）、r2d（S2 claim 后日志 str+list TypeError）四次失败原件分别保存在
  `logs/failed-r2a`、`logs/failed-r2b`、`logs/failed-r2c` 及当前证据目录归档副本，均未被覆盖。
- S1 已由 r2d 正式 claim+report 为 `done`（report request_id=`req-req05-r2-{TASK_ID}-S1-report`，
  snapshot_id=`49e4fbefbe248568`，manifest_S1.json sha256=
  `sha256:578729ca64199dd273df87b55dd37c003a628dfc10b2845127c5cfa237d49385`），本轮未重领/重报 S1。
- S2 原 claim assignment=`A-c61c1b38454728b8196403a6`（session `{SESSION_ID}`），本轮按同身份同会话恢复收尾。

## 结构化 finding（owner_route=planner, blocking）

见 `steps/REQ05-scope-conflict-finding.json`（sha256 `{finding_sha}`）：卡片三平台字面要求与
commit `81852a62` macOS 收口裁决及 `ci.yml` 防回归守卫冲突；Executor 实现受支持平台
（Windows + Linux）并在文档声明 macOS 收口 / AC-05 替代渠道路径，升级 Reviewer 与主理人裁决。
"""
        write_text(RUN / "steps" / "S2-implement.md", s2_md)

        manifest = build_manifest({
            "step": "S2", "action": "implement",
            "release_yml_sha256": sha256(rel_path),
            "doc_sha256": sha256(doc_path),
            "validation_scope": val_json["scope"],
            "blocking_finding": {"id": finding["id"], "owner_route": "planner",
                                 "blocking": True, "sha256": finding_sha},
        })
        write_json(RUN / "manifest.json", manifest)
        for p in RUN.rglob("__pycache__"):
            shutil.rmtree(p, ignore_errors=True)
        mirrored = mirror_evidence()
        s2_ev_rel = "evidence/REQ05/20270101-exec-r1/manifest.json"
        s2_ev_hash = "sha256:" + sha256(CANONICAL / s2_ev_rel)

        snap, snap_raw = publish_snapshot()
        write_json(LOGS / "finish_s2_snapshot_publish.json", snap_raw)

        s2_result = (
            f"[{TASK_ID}] S2 implement PASS on supported platforms (Windows amd64 + Linux x86_64/arm64) "
            f"with declared macOS alternative channel; evidence {s2_ev_rel} sha256={s2_ev_hash} "
            f"({len(mirrored)} mirrored files). release.yml + build-daemon-assets job (3 platform daemon "
            "assets + .sha256 sidecars, all actions SHA pinned) + github-release fail-closed verification "
            "and SHA-256SUMS + docs/daemon-release-assets.md (download/verify/place/cw daemon ping). "
            "Verification: yaml.safe_load PASS; structure assertions PASS; guard needle 0 hits (negative "
            "probe detects injected needle); exact inline verify script positives 3/3 and negatives 3/3 "
            "all pass; simulated placement resolution + real `cw daemon ping` rc=0 status=ok against live "
            "local daemon. LIMITATION: local structure + script simulation dry-run only, remote GitHub "
            "Actions CI not triggered; simulated Windows asset is a 64 KiB sample and placed file itself "
            "was not executed. STRUCTURED FINDING (owner_route=planner, blocking, id=REQ05-SCOPE-MACOS-81852A62): "
            "card literal '3 platforms incl. macOS' conflicts with commit 81852a62 macOS retirement and "
            ".github/workflows/ci.yml:510-542 no-macos-artifacts-guard; AC-05 served via declared "
            "alternative channel; no macOS asset published; escalate to Reviewer/Planner for A/B/C decision."
        )
        s2_req = f"req-req05-r2-{TASK_ID}-S2-report-fin1"
        r2 = rpc("task.report", {
            "task_id": TASK_ID, "step_id": S2, "agent_session_id": SESSION_ID,
            "identity": IDENTITY, "workspace_instance_id": WS_INSTANCE,
            "snapshot_id": snap, "summary": s2_result, "result": s2_result, "success": True,
            "evidence_path": s2_ev_rel, "evidence_hash": s2_ev_hash,
            "contract_claim": contract_claim, "request_id": s2_req,
            "lease_token": raw_token, "fencing_counter": lease_info["fencing_counter"],
        })
        st_after = rpc("task.status", {"task_id": TASK_ID, "workspace_instance_id": WS_INSTANCE})
        RECEIPTS["S2_report"] = {"step_id": S2, "request_id": s2_req, "snapshot_id": snap,
                                 "evidence_path": s2_ev_rel, "evidence_hash": s2_ev_hash,
                                 "response": r2}
        write_json(LOGS / "finish_20_S2_report_receipt.json", RECEIPTS["S2_report"])
        log(f"REPORT_OK S2 status_after={st_after.get('status')}")
        assert st_after.get("status") == "review", st_after.get("status")

        # Commit whitelist (hunk-level explicit paths only)
        git(["add", "--", ".github/workflows/release.yml", "docs/daemon-release-assets.md",
             "evidence/REQ05/20270101-exec-r1"])
        staged = git(["diff", "--cached", "--name-only"]).splitlines()
        for s in staged:
            assert s in (".github/workflows/release.yml", "docs/daemon-release-assets.md") \
                or s.startswith("evidence/REQ05/20270101-exec-r1/"), f"unexpected staged path: {s}"
        assert ".github/workflows/release.yml" in staged and "docs/daemon-release-assets.md" in staged
        msg = f"[{TASK_ID}] REQ-05 daemon release assets (Windows/Linux) + SHA-256SUMS + install guide"
        git(["commit", "-m", msg])
        commit_sha = git(["rev-parse", "HEAD"])
        post = {"commit": commit_sha, "tree": git(["rev-parse", "HEAD^{tree}"]), "staged": staged,
                "task_report_evidence": {"path": s2_ev_rel, "hash": s2_ev_hash},
                "s2_report_request_id": s2_req, "snapshot_id": snap}
        post_sha = write_json(RUN / "manifest_post_commit.json", post)
        mirror_evidence()
        RECEIPTS["commit"] = {"commit": commit_sha, "staged_count": len(staged)}
        log(f"COMMIT_OK {commit_sha}")

        # Handoff executor_ready_for_review -> reviewer
        ho_req = f"req-req05-r2-{TASK_ID}-handoff-fin1"
        ho = rpc("task.handoff", {
            "task_id": TASK_ID, "from_role": "executor",
            "outcome": "executor_ready_for_review", "next_role": "reviewer",
            "next_action": "review_current_step",
            "reason": s2_result + f" | post-commit manifest: evidence/REQ05/20270101-exec-r1/manifest_post_commit.json (sha256:{post_sha})",
            "independence_requirement": "required",
            "request_id": ho_req,
            "step_id": S2,
            "report_request_id": s2_req,
            "evidence_path": s2_ev_rel,
            "evidence_hash": s2_ev_hash,
            "lease_token": raw_token,
            "fencing_counter": lease_info["fencing_counter"],
            "identity": IDENTITY,
        })
        RECEIPTS["handoff"] = {"request_id": ho_req, "response": ho}
        write_json(LOGS / "finish_90_handoff_receipt.json", RECEIPTS["handoff"])
        log(f"HANDOFF_OK response={json.dumps(ho)[:300]}")
        RECEIPTS["status"] = "ok"
        rc = 0
    except Exception as exc:  # noqa: BLE001 fail-closed
        err = {"type": type(exc).__name__, "message": scrub(str(exc))[:3000],
               "generated_at_utc": now_utc()}
        write_json(LOGS / "finish_99_error.json", err)
        RECEIPTS["status"] = "error"
        RECEIPTS["error"] = err
        log("FINISHER_ERROR " + json.dumps(err, ensure_ascii=False))
        rc = 1
    finally:
        if raw_token:
            try:
                rel = rpc("lease.release", {
                    "task_id": TASK_ID, "role": LEASE_ROLE, "token": raw_token,
                    "identity": IDENTITY,
                    "request_id": f"req-req05-fin-{TASK_ID}-lease-release-{uuid.uuid4().hex[:8]}"})
                rel_rec = {"lease_id": rel.get("lease_id") or lease_info.get("lease_id"),
                           "fencing_counter": rel.get("fencing_counter", lease_info.get("fencing_counter")),
                           "status": rel.get("status") or "released",
                           "released_at": rel.get("released_at") or now_utc(),
                           "token_sha256": lease_info.get("token_sha256"),
                           "raw_token_in_evidence": False}
                write_json(LOGS / "finish_92_lease_release_redacted.json", rel_rec)
                RECEIPTS["lease_release"] = rel_rec
                log(f"LEASE_RELEASED lease_id={rel_rec['lease_id']} status={rel_rec['status']}")
            except Exception as exc:  # noqa: BLE001
                write_json(LOGS / "finish_93_lease_release_error.json", {
                    "error": {"type": type(exc).__name__, "message": scrub(str(exc))[:600]},
                    "lease_id": lease_info.get("lease_id")})
                log("LEASE_RELEASE_ERROR " + type(exc).__name__)
                rc = 1
        try:
            st_end = rpc("task.status", {"task_id": TASK_ID, "workspace_instance_id": WS_INSTANCE})
            write_json(LOGS / "finish_95_task_status_final.json", st_end)
            RECEIPTS["task_status_final"] = {k: st_end.get(k) for k in (
                "status", "lifecycle_status", "workflow_status")}
        except Exception as exc:  # noqa: BLE001
            log("FINAL_STATUS_ERROR " + type(exc).__name__)
        try:
            mirror_evidence()
        except Exception as exc:  # noqa: BLE001
            log("FINAL_MIRROR_ERROR " + type(exc).__name__)
        write_json(TRUST / "logs" / "finish_99_driver_receipt.json", RECEIPTS)
        write_json(LOGS / "finish_99_driver_receipt.json", RECEIPTS)
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
