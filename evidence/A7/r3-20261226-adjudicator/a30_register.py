"""A7 Adjudicator identity registration (r3, fresh independent session).

agent.register is INSERT OR REPLACE; the five-field tuple is fixed here and
reused verbatim by a41 (adjudicator scope handoff) and a50 (reviewer scope
apply/close). No token involved in this script.
"""

import json
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

EV = Path(r"C:/git_work/callwarden/evidence/A7/r3-20261226-adjudicator")

IDENTITY = {
    "agent_id": "wb-adj-a7-r1",
    "agent_instance_id": "inst-wb-adj-a7-r1-20261226",
    "session_id": "sess-wb-adj-a7-r1-20261226-r1",
    "model_id": "custom-local:Xing4.1-Preview",
    "role": "adjudicator",
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_mode": "adjudicator-final-adjudication",
    "runtime_hash": "cw-adjudicator-a7-r3-20261226-v1",
}

client = HttpDaemonRpcClient()
reg = client.call("agent.register", {
    "agent_id": IDENTITY["agent_id"],
    "agent_name": "A7 independent adjudicator r3 (dispatch DISP-A7-20261226-R1-ADJ1)",
    "capabilities": ["cw-adjudicator-a7-r3-final"],
    "identity": IDENTITY,
})
receipt = {
    "dispatch_id": "DISP-A7-20261226-R1-ADJ1",
    "task_id": "T-1798280087759-9ebb7489",
    "identity": {k: IDENTITY[k] for k in ("agent_id", "agent_instance_id", "session_id", "model_id", "role")},
    "model_id_note": "model_id 为宿主 env 自报标识（CODEBUDDY_CURRENT_MODEL_ID）；未冒用其他模型或前棒身份",
    "register": {k: reg.get(k) for k in ("agent_id", "agent_instance_id", "session_id", "role", "status", "model_id")},
}
(EV / "a30_register_receipt.json").write_text(json.dumps(receipt, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print(json.dumps(receipt, ensure_ascii=False))
