"""OBS003-R1 后续 Executor 单一受控治理进程。

严格在同一进程内完成：agent.register → lease.acquire → task.claim →
白名单文件落地 → 正向/负向测试 → snapshot.publish → task.report（两步）→
finally lease.release。真实租约 token 仅驻本进程内存，绝不出参、不落盘、不回显。
"""

import difflib
import hashlib
import json
import os
import subprocess
import sys
import uuid
from pathlib import Path

sys.path.insert(0, r"C:\git_work\callwarden")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1797386768943-4ed6f6f4"
STEP_FIX = "S-1797386768955-4f9435d4"
STEP_TEST = "S-1797386768955-4f9582a4"
TARGET_REL = "tests/test_architecture_doc.py"

AGENT_ID = "wb-exec-obs003-4ed6f6f4"
INSTANCE_ID = "inst-wb-exec-obs003-4ed6f6f4-20261225"
SESSION_ID = "sess-wb-exec-obs003-4ed6f6f4-20261225-7f3a9c"
MODEL_ID = "Tencent Hunyuan Hy"
ROLE = "executor"
LEASE_ROLE = "implementer"
WORKSPACE_INSTANCE_ID = "4baea3ff12c2ea5c"
DB_PATH = "C:/Users/wanpi/.callwarden/callwarden.db"

CANONICAL = Path(r"C:/git_work/callwarden")
CANDIDATE = Path(r"C:/Users/wanpi/.codex/worktrees/obs003-4ed6f6f4/callwarden")
EV = Path(r"C:/Users/wanpi/obs003-4ed6f6f4/evidence/T-1797386768943-4ed6f6f4/executor")
TARGET = CANDIDATE / TARGET_REL

IDENTITY = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "model_id": MODEL_ID,
    "role": ROLE,
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_mode": "executor-independent",
    "runtime_hash": "cw-executor-obs003-v1",
}

CONTRACT_CLAIM = {
    "skill_id": "none",
    "skill_version": "",
    "prompt_hash": "59A459F7786097C671D48FBEEC6E361C12D7A95BDEC4E3722169D68D5D6A73F6",
}


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    return sha256_bytes(path.read_bytes())


def run_logged(cmd, cwd, log_path, env=None):
    run_env = os.environ.copy()
    if env:
        run_env.update(env)
    proc = subprocess.run(
        cmd, cwd=str(cwd), env=run_env, capture_output=True, text=True, encoding="utf-8", errors="replace"
    )
    content = (
        f"CMD: {' '.join(cmd)}\nCWD: {cwd}\n"
        f"--- STDOUT ---\n{proc.stdout}--- STDERR ---\n{proc.stderr}"
        f"EXIT_CODE: {proc.returncode}\n"
    )
    log_path.write_text(content, encoding="utf-8")
    return proc.returncode, content


def publish_snapshot():
    proc = subprocess.run(
        ["cw", "daemon", "publish", WORKSPACE_INSTANCE_ID, DB_PATH],
        cwd=str(CANONICAL), capture_output=True, text=True, encoding="utf-8", errors="replace",
    )
    if proc.returncode != 0:
        raise RuntimeError(f"snapshot.publish failed rc={proc.returncode}: {proc.stdout} {proc.stderr}")
    parsed = json.loads(proc.stdout)
    sid = parsed.get("snapshot_id", "")
    assert sid, f"snapshot.publish 未返回 snapshot_id: {parsed}"
    return sid, parsed


def write_manifest():
    files = []
    for p in sorted(EV.iterdir()):
        if not p.is_file():
            continue
        if p.name in ("08_claim_report_receipt.json", "09_evidence_manifest.json"):
            continue
        files.append({"name": p.name, "size": p.stat().st_size, "sha256": sha256_file(p)})
    manifest = {
        "dispatch_id": "REQ15-OBS003-R1-FOLLOWUP-4ed6f6f4",
        "task_id": TASK_ID,
        "step_ids": [STEP_FIX, STEP_TEST],
        "identity": {k: IDENTITY[k] for k in ("agent_id", "agent_instance_id", "session_id", "model_id", "role")},
        "candidate_tree": str(CANDIDATE),
        "target_file": TARGET_REL,
        "target_sha256": sha256_file(TARGET),
        "facts": {
            "mcp_server_py_decorator_count": 0,
            "server_tools_ast_decorated_count": 257,
            "architecture_doc_declared_mcp_tools": 243,
            "architecture_doc_category_table_mcp_sum": 243,
            "drift_observation": "docs/architecture.md 243 vs server/tools/*.py AST 257（14 个工具历史漂移）；单文件白名单禁止改文档，故如实记录而非放宽断言",
            "secondary_drift_observation": "docs/architecture.md 主分类段落声明 87 个顶层 CLI 命令，21 主分类表 CLI 列逐行求和为 85；本卡目标仅 MCP 工具数",
        },
        "files": files,
    }
    mp = EV / "09_evidence_manifest.json"
    mp.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return mp, sha256_file(mp), manifest


client = HttpDaemonRpcClient()
token = None
fencing = -1
lease_id = ""
receipt = {
    "dispatch_id": "REQ15-OBS003-R1-FOLLOWUP-4ed6f6f4",
    "task_id": TASK_ID,
    "identity": {k: IDENTITY[k] for k in ("agent_id", "agent_instance_id", "session_id", "model_id", "role")},
}

try:
    reg = client.call("agent.register", {
        "agent_id": AGENT_ID,
        "agent_name": "OBS003-R1 followup independent executor",
        "capabilities": ["cw-executor-obs003"],
        "identity": IDENTITY,
    })
    receipt["register"] = {k: reg.get(k) for k in ("agent_id", "agent_instance_id", "session_id", "role", "status")}
    print("REGISTER:", receipt["register"], flush=True)

    lease = client.call("lease.acquire", {
        "task_id": TASK_ID,
        "role": LEASE_ROLE,
        "ttl_seconds": 7200,
        "identity": IDENTITY,
    })
    token = lease.get("token", "")
    assert token, f"lease.acquire 未返回 token（已脱敏）: {[k for k in lease.keys()]}"
    fencing = lease.get("fencing_counter", -1)
    lease_id = lease.get("lease_id", "")
    receipt["lease_acquire"] = {
        "lease_id": lease_id, "role": lease.get("role"),
        "fencing_counter": fencing, "expires_at": lease.get("expires_at"),
    }
    print("LEASE_ACQUIRED:", receipt["lease_acquire"], flush=True)

    claim0 = client.call("task.claim", {
        "task_id": TASK_ID,
        "agent_session_id": SESSION_ID,
        "identity": IDENTITY,
        "lease_token": token,
        "fencing_counter": fencing,
        "contract_claim": CONTRACT_CLAIM,
    })
    assert claim0.get("step_id") == STEP_FIX, f"claim 步骤不符: {claim0}"
    receipt["claim_step0"] = {k: claim0.get(k) for k in ("task_id", "step_id", "step_index", "status", "action", "target_file", "request_id")}
    print("CLAIM_STEP0:", receipt["claim_step0"], flush=True)

    before_bytes = TARGET.read_bytes()
    staged_bytes = (EV / "04_staged_test_architecture_doc.py").read_bytes()
    assert staged_bytes != before_bytes
    TARGET.write_bytes(staged_bytes)
    after_bytes = TARGET.read_bytes()
    assert after_bytes == staged_bytes
    hash_before, hash_after = sha256_bytes(before_bytes), sha256_bytes(after_bytes)
    diff_text = "".join(
        difflib.unified_diff(
            before_bytes.decode("utf-8").splitlines(True),
            after_bytes.decode("utf-8").splitlines(True),
            fromfile=f"a/{TARGET_REL}",
            tofile=f"b/{TARGET_REL}",
        )
    )
    changes = [{
        "file_path": TARGET_REL,
        "hash_before": hash_before,
        "hash_after": hash_after,
        "diff": diff_text,
        "author": AGENT_ID,
    }]
    receipt["file_change"] = {"file_path": TARGET_REL, "hash_before": hash_before, "hash_after": hash_after}

    pytest_env = {"PYTHONPATH": "C:/git_work", "CW_TEST_MODE": "1"}
    pos_rc, _ = run_logged(
        ["C:/Python314/python.exe", "-m", "pytest", "tests/test_architecture_doc.py", "-q", "--import-mode=importlib"],
        CANDIDATE, EV / "06_positive_pytest.log", pytest_env,
    )
    assert pos_rc == 0, f"正向 pytest 失败 rc={pos_rc}"
    neg_rc, _ = run_logged(
        ["C:/Python314/python.exe", str(EV / "05b_negative_red_probe.py")],
        CANDIDATE, EV / "07_negative_mutation_red.log", pytest_env,
    )
    assert neg_rc != 0 and "ALL_NEGATIVE_CASES_RED: 5/5" in (EV / "07_negative_mutation_red.log").read_text(encoding="utf-8"), (
        f"负向样例未真实转红 rc={neg_rc}"
    )
    print("POSITIVE_AND_NEGATIVE_VERIFIED", flush=True)

    snap0, snap0_raw = publish_snapshot()
    manifest_path, manifest_hash, manifest = write_manifest()
    receipt["snapshot_step0"] = snap0
    receipt["evidence_manifest_path"] = str(manifest_path)
    receipt["evidence_manifest_hash"] = manifest_hash

    req0 = f"req-obs003-4ed6f6f4-s0-{uuid.uuid4().hex[:12]}"
    report0 = client.call("task.report", {
        "task_id": TASK_ID,
        "step_id": STEP_FIX,
        "summary": (
            f"[{TASK_ID}] 步骤#0 fix：tests/test_architecture_doc.py 弱存在性工具数断言替换为严格结构化声明比对"
            "（5 处声明 ↔ 21 主分类表 MCP 列求和、行号/分类数严格核对），补 3 条负向样例测试；"
            "正向 21 passed，负向 5/5 真实转红。观察：docs/architecture.md 243 vs 代码 257 漂移（14）未越界修改。"
        ),
        "success": True,
        "identity": IDENTITY,
        "agent_session_id": SESSION_ID,
        "lease_token": token,
        "fencing_counter": fencing,
        "contract_claim": CONTRACT_CLAIM,
        "snapshot_id": snap0,
        "evidence_path": str(manifest_path),
        "evidence_hash": manifest_hash,
        "changes": changes,
        "request_id": req0,
    })
    receipt["report_step0"] = {
        "request_id": report0.get("request_id") or req0,
        "status": report0.get("status"),
        "snapshot_id": snap0,
    }
    print("REPORT_STEP0:", receipt["report_step0"], flush=True)

    renewed = client.call("lease.renew", {
        "task_id": TASK_ID,
        "role": LEASE_ROLE,
        "token": token,
        "identity": IDENTITY,
        "ttl_seconds": 7200,
    })
    fencing = renewed.get("fencing_counter", fencing)
    receipt["lease_renew"] = {
        "lease_id": renewed.get("lease_id", lease_id),
        "fencing_counter": fencing,
        "expires_at": renewed.get("expires_at"),
    }

    claim1 = client.call("task.claim", {
        "task_id": TASK_ID,
        "agent_session_id": SESSION_ID,
        "identity": IDENTITY,
        "lease_token": token,
        "fencing_counter": fencing,
        "contract_claim": CONTRACT_CLAIM,
    })
    assert claim1.get("step_id") == STEP_TEST, f"claim 步骤#1 不符: {claim1}"
    receipt["claim_step1"] = {k: claim1.get(k) for k in ("task_id", "step_id", "step_index", "status", "action", "target_file", "request_id")}
    print("CLAIM_STEP1:", receipt["claim_step1"], flush=True)

    snap1, snap1_raw = publish_snapshot()
    receipt["snapshot_step1"] = snap1
    req1 = f"req-obs003-4ed6f6f4-s1-{uuid.uuid4().hex[:12]}"
    report1 = client.call("task.report", {
        "task_id": TASK_ID,
        "step_id": STEP_TEST,
        "summary": (
            f"[{TASK_ID}] 步骤#1 test：正向 PYTHONPATH=C:/git_work CW_TEST_MODE=1 "
            "C:/Python314/python.exe -m pytest tests/test_architecture_doc.py -q --import-mode=importlib "
            "= 21 passed（基线 18 passed，零新增失败）；负向样例 5/5 AssertionError 真实转红；"
            "证据清单 09_evidence_manifest.json 及 SHA-256 已绑定。观察：243 vs 257 漂移另立文档卡。"
        ),
        "success": True,
        "identity": IDENTITY,
        "agent_session_id": SESSION_ID,
        "lease_token": token,
        "fencing_counter": fencing,
        "contract_claim": CONTRACT_CLAIM,
        "snapshot_id": snap1,
        "evidence_path": str(manifest_path),
        "evidence_hash": manifest_hash,
        "changes": changes,
        "request_id": req1,
    })
    receipt["report_step1"] = {
        "request_id": report1.get("request_id") or req1,
        "status": report1.get("status"),
        "snapshot_id": snap1,
    }
    print("REPORT_STEP1:", receipt["report_step1"], flush=True)

    final_status = client.call("task.status", {"task_id": TASK_ID})
    gov = final_status.get("governance", {})
    receipt["final_projection"] = {
        "lifecycle_status": gov.get("lifecycle_status"),
        "workflow_status": gov.get("workflow_status"),
        "current_role": gov.get("current_role"),
        "next_role": gov.get("next_role"),
        "next_action": gov.get("next_action"),
        "review": gov.get("review"),
        "steps": [{"step_id": s["step_id"], "status": s["status"], "action": s["action"]} for s in final_status.get("steps", [])],
    }
    print("FINAL_PROJECTION:", receipt["final_projection"], flush=True)
except Exception as exc:
    receipt["error"] = f"{type(exc).__name__}: {exc}"
    print("CONTROLLER_ERROR:", receipt["error"], flush=True)
    raise
finally:
    if token:
        try:
            rel = client.call("lease.release", {
                "task_id": TASK_ID,
                "role": LEASE_ROLE,
                "token": token,
                "identity": IDENTITY,
            })
            receipt["lease_release"] = {
                "lease_id": lease_id,
                "status": rel.get("status", "released"),
                "released": True,
            }
        except Exception as exc:
            receipt["lease_release"] = {"lease_id": lease_id, "released": False, "error": f"{type(exc).__name__}: {exc}"}
        print("LEASE_RELEASE:", receipt["lease_release"], flush=True)
    (EV / "08_claim_report_receipt.json").write_text(
        json.dumps(receipt, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
