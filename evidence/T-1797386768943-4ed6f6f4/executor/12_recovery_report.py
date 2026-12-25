"""恢复棒：同身份受控进程完成步骤#1 report（R1 证据相对路径约定）。

第一次进程已在步骤#0 report 成功后于步骤#1 report 因 E_REVIEW_EVIDENCE_PATH_INVALID
被 daemon 拒绝（绝对路径不被 R1 读约定接受），并已 finally 释放租约。
本进程按证据分版不可变纪律新建 v2 增量清单，把树外主本证据逐字节复制到
任务绑定 workspace 可信根 c:/git_work/callwarden 下的相对路径，然后现场重发
snapshot.publish，以相对路径引用证据完成步骤#1 report，并再次释放租约。
"""

import hashlib
import json
import shutil
import subprocess
import sys
import uuid
from pathlib import Path

sys.path.insert(0, r"C:\git_work\callwarden")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1797386768943-4ed6f6f4"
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
CANON_EV = CANONICAL / "evidence" / TASK_ID / "executor"
CANON_REL_DIR = f"evidence/{TASK_ID}/executor"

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


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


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
    return sid


def build_v2_manifest():
    prev = EV / "09_evidence_manifest.json"
    assert prev.is_file()
    files = []
    for p in sorted(EV.iterdir()):
        if not p.is_file():
            continue
        if p.name in ("10_recovery_receipt.json", "11_evidence_manifest_v2.json"):
            continue
        files.append({"name": p.name, "size": p.stat().st_size, "sha256": sha256_file(p)})
    manifest = {
        "version": 2,
        "dispatch_id": "REQ15-OBS003-R1-FOLLOWUP-4ed6f6f4",
        "task_id": TASK_ID,
        "step_ids": ["S-1797386768955-4f9435d4", STEP_TEST],
        "previous_manifest": {"name": prev.name, "sha256": sha256_file(prev)},
        "attempt1_rejection": "E_REVIEW_EVIDENCE_PATH_INVALID（绝对路径；已按 R1 读约定改用可信根下相对路径，证据分版不覆盖）",
        "identity": {k: IDENTITY[k] for k in ("agent_id", "agent_instance_id", "session_id", "model_id", "role")},
        "candidate_tree": str(CANDIDATE),
        "target_file": TARGET_REL,
        "target_sha256": sha256_file(CANDIDATE / TARGET_REL),
        "facts": {
            "mcp_server_py_decorator_count": 0,
            "server_tools_ast_decorated_count": 257,
            "architecture_doc_declared_mcp_tools": 243,
            "architecture_doc_category_table_mcp_sum": 243,
            "drift_observation": "docs/architecture.md 243 vs server/tools/*.py AST 257（14 个工具历史漂移）；单文件白名单禁止改文档，故如实记录而非放宽断言",
            "secondary_drift_observation": "docs/architecture.md 主分类段落声明 87 个顶层 CLI 命令，21 主分类表 CLI 列逐行求和为 85；本卡目标仅 MCP 工具数",
        },
        "tree_outside_master_dir": str(EV),
        "canonical_readable_copy_dir": CANON_REL_DIR,
        "files": files,
    }
    mp = EV / "11_evidence_manifest_v2.json"
    mp.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return mp, sha256_file(mp), manifest


client = HttpDaemonRpcClient()
token = None
fencing = -1
lease_id = ""
receipt = {
    "dispatch_id": "REQ15-OBS003-R1-FOLLOWUP-4ed6f6f4",
    "task_id": TASK_ID,
    "step_id": STEP_TEST,
    "identity": {k: IDENTITY[k] for k in ("agent_id", "agent_instance_id", "session_id", "model_id", "role")},
    "attempt1_report_step0_request_id": "req-obs003-4ed6f6f4-s0-799052587d6a",
    "attempt1_error": "E_REVIEW_EVIDENCE_PATH_INVALID（绝对路径；已按 R1 读约定恢复）",
}

try:
    reg = client.call("agent.register", {
        "agent_id": AGENT_ID,
        "agent_name": "OBS003-R1 followup independent executor",
        "capabilities": ["cw-executor-obs003"],
        "identity": IDENTITY,
    })
    receipt["register"] = {k: reg.get(k) for k in ("agent_id", "agent_instance_id", "session_id", "role", "status")}

    lease = client.call("lease.acquire", {
        "task_id": TASK_ID,
        "role": LEASE_ROLE,
        "ttl_seconds": 7200,
        "identity": IDENTITY,
    })
    token = lease.get("token", "")
    assert token, "lease.acquire 未返回 token（已脱敏）"
    fencing = lease.get("fencing_counter", -1)
    lease_id = lease.get("lease_id", "")
    receipt["lease_acquire"] = {
        "lease_id": lease_id, "role": lease.get("role"),
        "fencing_counter": fencing, "expires_at": lease.get("expires_at"),
    }
    print("LEASE_ACQUIRED:", receipt["lease_acquire"], flush=True)

    manifest_v2, manifest_hash, manifest = build_v2_manifest()
    CANON_EV.mkdir(parents=True, exist_ok=True)
    for src in sorted(EV.iterdir()):
        if not src.is_file() or src.name == "10_recovery_receipt.json":
            continue
        dst = CANON_EV / src.name
        shutil.copyfile(src, dst)
        assert sha256_file(dst) == sha256_file(src), f"可信根副本哈希不一致: {src.name}"
    canon_manifest = CANON_EV / manifest_v2.name
    assert sha256_file(canon_manifest) == manifest_hash
    evidence_rel = f"{CANON_REL_DIR}/{manifest_v2.name}"
    receipt["evidence_manifest"] = {
        "path": evidence_rel,
        "sha256": manifest_hash,
        "tree_outside_master": str(manifest_v2),
        "canonical_copy": str(canon_manifest),
        "copied_files": len(list(CANON_EV.iterdir())),
    }
    print("EVIDENCE_READY:", receipt["evidence_manifest"], flush=True)

    snap = publish_snapshot()
    receipt["snapshot_step1"] = snap
    print("SNAPSHOT:", snap, flush=True)

    target_hash = sha256_file(CANDIDATE / TARGET_REL)
    changes = [{
        "file_path": TARGET_REL,
        "hash_before": "c9a6fc39c433ac13efa79a39695c2baffcd6a091ee509ebaf3603d9f3bc75436",
        "hash_after": target_hash,
        "diff": (EV / "04_staged_diff.patch").read_text(encoding="utf-8"),
        "author": AGENT_ID,
    }]
    req1 = f"req-obs003-4ed6f6f4-s1-{uuid.uuid4().hex[:12]}"
    report1 = client.call("task.report", {
        "task_id": TASK_ID,
        "step_id": STEP_TEST,
        "summary": (
            f"[{TASK_ID}] 步骤#1 test：正向 PYTHONPATH=C:/git_work CW_TEST_MODE=1 "
            "C:/Python314/python.exe -m pytest tests/test_architecture_doc.py -q --import-mode=importlib "
            "= 21 passed（基线 18 passed，零新增失败）；负向样例 5/5 AssertionError 真实转红；"
            "证据清单 v2 相对路径绑定于可信根 c:/git_work/callwarden 下。观察：docs/architecture.md 243 vs 代码 257 漂移（14）及 CLI 87 vs 85 漂移另立文档卡。"
        ),
        "success": True,
        "identity": IDENTITY,
        "agent_session_id": SESSION_ID,
        "lease_token": token,
        "fencing_counter": fencing,
        "contract_claim": CONTRACT_CLAIM,
        "snapshot_id": snap,
        "evidence_path": evidence_rel,
        "evidence_hash": manifest_hash,
        "changes": changes,
        "request_id": req1,
    })
    receipt["report_step1"] = {
        "request_id": report1.get("request_id") or req1,
        "status": report1.get("status"),
        "snapshot_id": snap,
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
        "steps": [{"step_id": s["step_id"], "status": s["status"], "action": s["action"]}
                  for s in final_status.get("steps", [])],
    }
    print("FINAL_PROJECTION:", receipt["final_projection"], flush=True)
except Exception as exc:
    receipt["error"] = f"{type(exc).__name__}: {exc}"
    print("RECOVERY_ERROR:", receipt["error"], flush=True)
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
                "lease_id": lease_id, "status": rel.get("status", "released"), "released": True,
            }
        except Exception as exc:
            receipt["lease_release"] = {"lease_id": lease_id, "released": False, "error": f"{type(exc).__name__}: {exc}"}
        print("LEASE_RELEASE:", receipt["lease_release"], flush=True)
    (EV / "10_recovery_receipt.json").write_text(
        json.dumps(receipt, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    copy_receipt = CANON_EV / "10_recovery_receipt.json"
    if copy_receipt.exists():
        shutil.copyfile(EV / "10_recovery_receipt.json", copy_receipt)
