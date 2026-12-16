"""T-1797288387879-2e7ae880 executor task.report 脚本。

前置：workspace.status 取 daemon 权威 snapshot_id；证据哈希对 evidence 目录
与白名单变更文件做确定性复合 sha256。report 成功后任务进入 review 并排
Reviewer assignment；后续 task.handoff 必须复用同一 evidence 三元组。
"""
import hashlib
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1797288387879-2e7ae880"
STEP_ID = "S-1797288387893-2f573434"
AGENT_ID = "wb-executor-t1797288-2e7a"
INSTANCE_ID = "inst-wb-executor-t1797288-2e7a-20261214"
SESSION_ID = "sess-wb-executor-t1797288-2e7a-20261214"
WORKSPACE_INSTANCE = "4baea3ff12c2ea5c"
WORKTREE = Path(r"C:/git_work/cw-t1797288387879")
EVIDENCE_DIR = WORKTREE / "evidence" / TASK_ID
EVIDENCE_PATH_REL = f"evidence/{TASK_ID}"
REQUEST_ID = "report-t1797288387879-2e7ae880-r1"

CHANGED_FILES = [
    "rust_ext/src/daemon/task_loop/next_action.rs",
    "rust_ext/src/daemon/task_loop/next_action_test.rs",
]
# git blob 哈希（基线 499d19cd → 当前工作树），change_audit 归属用
BLOB_BEFORE = {
    "rust_ext/src/daemon/task_loop/next_action.rs": "207976116e7cbc24cb819e450cc2f72c9e4fdddd",
    "rust_ext/src/daemon/task_loop/next_action_test.rs": "1403bed59efce8efcfffa7f43baca8fbf1afb525",
}
BLOB_AFTER = {
    "rust_ext/src/daemon/task_loop/next_action.rs": "ce587467d536201444cad67765e5df600728a968",
    "rust_ext/src/daemon/task_loop/next_action_test.rs": "9728c958fa05f2b8d12dd76208c7ca77eb2a83c8",
}

manifest = sorted(
    (Path(os.environ["USERPROFILE"]) / ".callwarden").glob("http-daemon.*.manifest.json"),
    key=lambda p: p.stat().st_mtime,
    reverse=True,
)[0]
endpoint = json.loads(manifest.read_text(encoding="utf-8"))["endpoint"]
client = HttpDaemonRpcClient(endpoint=endpoint, verify_health=False, validate_manifest=False)

session_dir = Path(os.environ["USERPROFILE"]) / ".callwarden" / "role-sessions" / AGENT_ID
credentials = json.loads((session_dir / "credentials.bin").read_text(encoding="utf-8"))

identity = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_id": "sage-2.1-flash",
    "model_mode": "executor-isolated",
    "system_fingerprint": "",
    "session_id": SESSION_ID,
    "role": "executor",
    "runtime_hash": "cw-executor-senior-engineer-v1",
}

# 1) daemon 权威 snapshot_id（report 与 handoff 必须一致）
# 来源：probe_snapshot.py —— 同 workspace（task_db_workspace_id=1）最近两条
# 'reported' 事件（event_id 24271/24277）均使用 0112b5ba221694a1；registry
# snapshot 仅在 workspace authority 刷新时变更（本卡禁止共享刷新，未刷新）。
# 若 registry 已再变更，report 会以 E_TASK_REPORT_SNAPSHOT_MISMATCH fail-closed
# 拒绝（无副作用），此时重跑 probe 换新值。
snapshot_id = "0112b5ba221694a1"

# 2) 证据复合哈希：evidence 目录全部文件 + 白名单变更文件（排序后逐文件 sha256 复合）
def file_sha256(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()

parts = []
for path in sorted(EVIDENCE_DIR.rglob("*")):
    if path.is_file():
        rel = path.relative_to(WORKTREE).as_posix()
        parts.append(f"{rel}:{file_sha256(path)}")
for rel in CHANGED_FILES:
    parts.append(f"{rel}:{file_sha256(WORKTREE / rel)}")
evidence_hash = "sha256:" + hashlib.sha256("\n".join(parts).encode("utf-8")).hexdigest()

summary = (
    "evaluate_next_action_inner 旧 PASS 消费修复：新增 pass_verdict_has_completed_remediation"
    "（镜像 BLOCK 侧三段持久化事件链检测 + source_outcome=adjudicator_returned 加严），"
    "PASS 臂在投影 ADJUDICATE 前检测旧 PASS 是否已被裁决退回整改闭环完整消费，"
    "闭环完整改投 READY/REVIEW，新独立 PASS 保持 ADJUDICATE。"
    "next_action_test.rs 新增 12 用例（AC1 事件链同型重放/空 source_findings/相同与不同 snapshot/"
    "二次退回/来源缺失错绑/未完成步骤/上报无交接/交接错配/活动租约/无关任务/混合轮次），"
    "next_action_test 64 passed 0 failed（52 既有零回归），task_loop 模块 294 passed 0 failed。"
    "另改 next_action_test.rs（白名单第二文件，change_audit 受 step target_file 限制仅登记主文件）。"
    "AC4：task_collab_lifecycle_apply.rs require_verdict_or_waiver 旧 PASS 放行风险已核实并落证据"
    "（ac4-apply-close-old-pass-risk.md），该文件不在白名单，按卡阻断并单独重规划。"
)

report = client.call("task.report", {
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "summary": summary,
    "evidence_path": EVIDENCE_PATH_REL,
    "evidence_hash": evidence_hash,
    "snapshot_id": snapshot_id,
    "success": True,
    "request_id": REQUEST_ID,
    "changes": [
        {
            "file_path": CHANGED_FILES[0],
            "hash_before": BLOB_BEFORE[CHANGED_FILES[0]],
            "hash_after": BLOB_AFTER[CHANGED_FILES[0]],
            "author": AGENT_ID,
        }
    ],
    "identity": identity,
    "agent_session_id": SESSION_ID,
    "lease_token": credentials["lease_token"],
    "fencing_counter": credentials["fencing_counter"],
})

receipt = {
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "snapshot_id": snapshot_id,
    "evidence_path": EVIDENCE_PATH_REL,
    "evidence_hash": evidence_hash,
    "report_request_id": report.get("request_id", REQUEST_ID),
    "report_response": report,
}
out = Path(__file__).resolve().parent / "report-receipt.json"
out.write_text(json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf-8")
print(json.dumps(receipt, ensure_ascii=False, indent=2))
