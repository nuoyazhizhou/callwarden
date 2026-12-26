"""A5 task.report for T-1798254669712-9c7367bc (fix step -> review).

Flow: fresh snapshot.publish -> task.report with evidence pin + identity/lease
+ changes（白名单单文件）-> 投影留痕。
"""
import hashlib
import json
import os
import subprocess
import sys
import uuid
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1798254669712-9c7367bc"
STEP_ID = "S-1798254737171-e8bebb68"
AGENT_ID = "wb-exec-t1798254-r1"
INSTANCE_ID = "inst-wb-exec-t1798254-r1-20261225"
SESSION_ID = "sess-wb-exec-t1798254-r1-20261225"
MODEL_ID = "sage-2.1-flash"
ROLE = "executor"
WORKSPACE_INSTANCE_ID = "4baea3ff12c2ea5c"
DB_PATH = "C:/Users/wanpi/.callwarden/callwarden.db"
CANONICAL = Path(r"C:/git_work/callwarden")
DECLARED_EVIDENCE = "evidence/A5/v1/manifest.json"

IDENTITY = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "model_id": MODEL_ID,
    "role": ROLE,
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_mode": "executor-implementer",
    "runtime_hash": "cw-executor-implementer-v1",
}
CONTRACT_CLAIM = {
    "skill_id": "cw-executor-senior-engineer",
    "skill_version": "1",
    "prompt_hash": "sha256:705520c23d40aafb3d509b167381291daba41b06377c26871c3938d3b24efbed",
}

HASH_BEFORE = "fe531a11fee855c1cf924e6366452f6e43ef1e481b49eb987e6ec199a4d3854b"
HASH_AFTER = "eb4f1786e265e8359dc7edeb691278399b59b2040d5c5a244ed583d7cd4582a8"


def sha256_file(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def publish_snapshot():
    proc = subprocess.run(
        [sys.executable, str(CANONICAL / "cw.py"), "daemon", "publish", WORKSPACE_INSTANCE_ID, DB_PATH],
        cwd=str(CANONICAL), capture_output=True, text=True, encoding="utf-8", errors="replace",
    )
    if proc.returncode != 0:
        raise RuntimeError(f"snapshot.publish failed rc={proc.returncode}: {proc.stdout} {proc.stderr}")
    parsed = json.loads(proc.stdout)
    sid = parsed.get("snapshot_id", "")
    assert sid, f"snapshot.publish returned no snapshot_id: {parsed}"
    return sid, parsed


def main():
    client = HttpDaemonRpcClient()
    cred = json.loads(
        (Path(os.environ["USERPROFILE"]) / ".callwarden" / "role-sessions" / AGENT_ID / "credentials.bin")
        .read_text(encoding="utf-8")
    )
    token = cred["lease_token"]
    fencing = cred["fencing_counter"]

    manifest_path = CANONICAL / DECLARED_EVIDENCE
    assert manifest_path.exists(), f"declared evidence missing: {manifest_path}"
    evidence_hash = sha256_file(manifest_path)
    print("EVIDENCE:", DECLARED_EVIDENCE, evidence_hash, flush=True)

    snap, snap_raw = publish_snapshot()
    print("SNAPSHOT:", snap, flush=True)

    summary = (
        f"[{TASK_ID}] A5 修复完成：route_matrix 两条硬编码 248 的测试替换为以独立矩阵为唯一期望来源。"
        "根因：52c7073c 同步矩阵/mirror 257→258（task_handoff）时漏改测试断言，基线 05f1a7f6 即红"
        "（baseline-red：test_coverage_is_248 left=258 right=248、test_meta_tools_length left=Some(258) right=Some(248)，"
        "3 passed/2 failed rc=101）。修复：test_coverage_matches_matrix（计数==tools==total_tools、mirror 重复名、"
        "名称集合双向相等、逐名元数据六元组、validate_coverage 兜底）+ test_meta_tools_matches_matrix"
        "（/v1/meta/tools 行数锚定矩阵 total、逐行逐字段比对、矩阵每名必须出现）；期望值运行时读"
        " tool_migration_matrix.json，CARGO_MANIFEST_DIR 锚定同树同版。范围：仅非生成 #[cfg(test)] 手写区"
        "（+181/−6，单文件），生成区+运行代码前 418 行逐字节同基线；生成器只重写 marker 区间，不触发重规划条款。"
        "验证（候选树 C:/git_work/cw-a5-t1798254669712，commit 6e836db7926dcae383eaf9e871888b4a01fa55a6）："
        "最终正向 5 passed/0 failed rc=0（专属 CARGO_TARGET_DIR 冷构建 5m52s，positive-run3-final-cargo-test.log）；"
        "负向注入四类全检出（_negative_injections.py）：A 漏项 257!=258、B 重复 259!=258、"
        "C 错误 RPC task.handoff.wrong 逐字段失配、D 同数异名 task_handoff2（计数 258 不变）被名称集合差集检出——"
        "证明非长度自证。门禁：gen_route_matrix.py --check CHECK OK（258）；verify_route_matrix.py 七门禁全过。"
        "事件留痕：positive-run2 因共享 target 陈旧产物（D 注入二进制 + mtime freshness 误判）作废"
        "（incident-stale-artifact.json），候选树源文件从未被污染。"
        f"证据：evidence/A5/v1/manifest.json（sha256={evidence_hash}），含代码 SHA、命令原始输出、"
        "正负例、diff.patch、事件说明、回滚与脱敏回执（无裸 token）。仅交付隔离候选及证据，"
        "不合并/不推送/不部署/不作共享刷新。交独立 Reviewer。"
    )

    req = f"req-a5-t1798254-report-{uuid.uuid4().hex[:12]}"
    report = client.call("task.report", {
        "task_id": TASK_ID,
        "step_id": STEP_ID,
        "summary": summary,
        "success": True,
        "identity": IDENTITY,
        "agent_session_id": SESSION_ID,
        "lease_token": token,
        "fencing_counter": fencing,
        "contract_claim": CONTRACT_CLAIM,
        "snapshot_id": snap,
        "evidence_path": DECLARED_EVIDENCE,
        "evidence_hash": evidence_hash,
        "changes": [{
            "file_path": "rust_ext/src/daemon/route_matrix.rs",
            "hash_before": HASH_BEFORE,
            "hash_after": HASH_AFTER,
            "diff": "仅 #[cfg(test)] 手写区：删 test_coverage_is_248/test_meta_tools_length（硬编码 248），"
                    "新增 test_coverage_matches_matrix/test_meta_tools_matches_matrix（读独立矩阵，"
                    "计数/名称/元数据/重复/漏项/同数异名全核对）；生成区与运行代码逐字节未动。"
                    "完整 diff 见 evidence/A5/v1/diff.patch（+181/−6）。",
        }],
        "request_id": req,
    })
    receipt = {
        "task_id": TASK_ID,
        "step_id": STEP_ID,
        "generated_at_utc": datetime.now(timezone.utc).isoformat(),
        "snapshot_id": snap,
        "snapshot_publish_raw": snap_raw,
        "declared_evidence_path": DECLARED_EVIDENCE,
        "evidence_hash": evidence_hash,
        "request_id": report.get("request_id") or req,
        "report": report,
    }
    (CANONICAL / "evidence-archive" / TASK_ID / "v1").mkdir(parents=True, exist_ok=True)
    (CANONICAL / "evidence-archive" / TASK_ID / "v1" / "30_report_receipt.json").write_text(
        json.dumps(receipt, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print("REPORT_RECEIPT:", json.dumps(receipt, ensure_ascii=False)[:1500], flush=True)

    proj = client.call("task.next_action", {
        "task_id": TASK_ID,
        "workspace_instance_id": WORKSPACE_INSTANCE_ID,
    })
    (CANONICAL / "evidence-archive" / TASK_ID / "v1" / "31_projection_after_report.json").write_text(
        json.dumps(proj, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print("PROJECTION_AFTER_REPORT:", json.dumps({
        k: proj.get(k) for k in ("task_id", "lifecycle_status", "workflow_status", "current_role",
                                 "next_role", "next_action", "decision", "action", "step_id", "blocking_reasons")
    }, ensure_ascii=False), flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
