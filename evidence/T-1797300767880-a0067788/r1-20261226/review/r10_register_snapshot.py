"""T-1797300767880-a0067788 reviewer (wb-rev-t1797300767880-ho-r1) stage-1:
register identity -> re-publish snapshot (fresh snapshot_id) -> capture prompt bundle.
No lease token here; token is acquired JIT in stage-2 script.
"""

import json
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1797300767880-a0067788"
WS_INST = "4baea3ff12c2ea5c"
CANONICAL = r"C:/git_work/callwarden"
DB_PATH = r"C:/Users/wanpi/.callwarden/callwarden.db"

AGENT_ID = "wb-rev-t1797300767880-ho-r1"
INSTANCE_ID = "inst-wb-rev-t1797300767880-ho-r1-20261226"
SESSION_ID = "sess-wb-rev-t1797300767880-ho-r1-20261226-c7d2"
MODEL_ID = "sage-2.1-flash"
ROLE = "reviewer"

IDENTITY = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "model_id": MODEL_ID,
    "role": ROLE,
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_mode": "reviewer-audit",
    "runtime_hash": "cw-reviewer-t1797300767880-ho-r1-20261226-v1",
}

EV = Path(r"C:/git_work/callwarden/evidence/T-1797300767880-a0067788/r1-20261226/review")

client = HttpDaemonRpcClient()

# 1) register reviewer identity (fresh, one-time; INSERT OR REPLACE)
reg = client.call("agent.register", {"identity": IDENTITY})
print("REGISTER:", json.dumps({k: reg.get(k) for k in ("status", "agent_id", "agent_instance_id", "session_id", "role", "model_id")}, ensure_ascii=False))
(EV / "raw" / "r01_register_receipt.json").write_text(json.dumps(reg, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

# 2) re-publish snapshot (must not reuse executor's fe25cf2f5934d91a)
pub = subprocess.run(
    ["python", "cw.py", "daemon", "publish", WS_INST, DB_PATH],
    cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace")
print("PUBLISH rc:", pub.returncode)
print(pub.stdout.strip()[-800:])
if pub.stderr.strip():
    print("PUBLISH stderr:", pub.stderr.strip()[-400:])
(EV / "raw" / "r02_snapshot_publish.txt").write_text(
    "rc=" + str(pub.returncode) + "\n--- stdout ---\n" + pub.stdout + "\n--- stderr ---\n" + pub.stderr,
    encoding="utf-8")

# 3) capture role prompt bundle (read-only, role contract verification)
prompt = subprocess.run(
    ["cw", "task", "prompt", TASK_ID, "--format", "llm"],
    cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace")
print("PROMPT rc:", prompt.returncode, "bytes:", len(prompt.stdout))
(EV / "raw" / "r03_prompt_bundle.txt").write_text(prompt.stdout, encoding="utf-8")
