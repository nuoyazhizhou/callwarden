"""T-1797300767880-a0067788 adjudicator (wb-adj-t1797300767880-ho-r1) stage-1:
register identity (INSERT OR REPLACE) -> capture role prompt bundle -> capture
authoritative projection. No lease token here; token is acquired JIT in stage-2.

Independent session: sess-wb-adj-t1797300767880-ho-r1-20261226-25da.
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

AGENT_ID = "wb-adj-t1797300767880-ho-r1"
INSTANCE_ID = "inst-wb-adj-t1797300767880-ho-r1-20261226"
SESSION_ID = "sess-wb-adj-t1797300767880-ho-r1-20261226-25da"
MODEL_ID = "sage-2.1-flash"
ROLE = "adjudicator"

IDENTITY = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "model_id": MODEL_ID,
    "role": ROLE,
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_mode": "adjudicator-final-adjudication",
    "runtime_hash": "cw-adjudicator-t1797300767880-ho-r1-20261226-v1",
}

EV = Path(r"C:/git_work/callwarden/evidence/T-1797300767880-a0067788/r3-20261226-adjudicator")
(EV / "raw").mkdir(parents=True, exist_ok=True)

client = HttpDaemonRpcClient()

# 1) register adjudicator identity (fresh, one-time; INSERT OR REPLACE)
reg = client.call("agent.register", {"identity": IDENTITY})
print("REGISTER:", json.dumps({k: reg.get(k) for k in (
    "status", "agent_id", "agent_instance_id", "session_id", "role", "model_id")}, ensure_ascii=False))
(EV / "raw" / "a01_register_receipt.json").write_text(
    json.dumps(reg, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

# 2) capture role prompt bundle (read-only; registered_agents for independence check)
prompt = subprocess.run(
    ["cw", "task", "prompt", TASK_ID, "--format", "llm"],
    cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace")
print("PROMPT rc:", prompt.returncode, "bytes:", len(prompt.stdout))
(EV / "raw" / "a02_prompt_bundle.txt").write_text(prompt.stdout, encoding="utf-8")

# 3) capture authoritative projection (mutation recheck baseline)
proj = subprocess.run(
    ["cw", "task", "next-action", TASK_ID, "--workspace-instance-id", WS_INST, "--json"],
    cwd=CANONICAL, capture_output=True, text=True, encoding="utf-8", errors="replace")
print("PROJECTION rc:", proj.returncode)
if proj.returncode == 0:
    p = json.loads(proj.stdout)
    print("PROJECTION:", p.get("lifecycle_status"), p.get("workflow_status"),
          p.get("decision"), p.get("action"),
          "review.state=", (p.get("review") or {}).get("state"),
          "verdict_id=", (p.get("review") or {}).get("verdict_id"))
(EV / "raw" / "a03_projection_initial.json").write_text(
    "rc=" + str(proj.returncode) + "\n" + proj.stdout + "\n--- stderr ---\n" + proj.stderr,
    encoding="utf-8")
