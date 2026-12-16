"""Submit OBS-001 task.report through the daemon RPC face.

Keeps evidence_path/evidence_hash, which the thin MCP wrapper does not expose.
No credentials or lease tokens are written to disk.
"""
from __future__ import annotations

import hashlib
import json
import sys
import uuid
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

HERE = Path(__file__).resolve().parent
EVIDENCE = HERE.parent / "evidence-summary.md"

result_text = EVIDENCE.read_text(encoding="utf-8")
evidence_hash = "sha256:" + hashlib.sha256(EVIDENCE.read_bytes()).hexdigest()

params = {
    "task_id": "T-1797319854579-97f1d64c",
    "step_id": "S-1797319854589-98961ef0",
    "result": result_text,
    "success": True,
    "identity": {
        "agent_id": "workbuddy-obs001-executor-20261214",
        "agent_instance_id": "workbuddy-obs001-executor-inst-20261214",
        "session_id": "sess-20261214-obs001-executor-01",
        "model_id": "tencent-hunyuan-hy",
        "role": "executor",
    },
    "agent_session_id": "sess-20261214-obs001-executor-01",
    "snapshot_id": "0112b5ba221694a1",
    "evidence_path": EVIDENCE.as_posix(),
    "evidence_hash": evidence_hash,
    "request_id": f"req-{uuid.uuid4().hex[:12]}",
}
client = HttpDaemonRpcClient()
response = client.call("task.report", params)
print(json.dumps({"request_id": params["request_id"], "response": response}, ensure_ascii=False, indent=2))
