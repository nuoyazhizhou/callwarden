"""B5a Adjudicator identity registration (fresh independent session, DSP-B5A-20261226-04).

No lease token involved. Five-field identity is fixed here and reused verbatim by
a41 (adjudicator scope handoff) and a50 (reviewer scope apply/close).
"""

import json
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

EV = Path(r"C:/git_work/callwarden/evidence/B5a/20261226-r1-adjudicator")
TASK_ID = "T-1798334273140-ce92b12e"

IDENTITY = {
    "agent_id": "wb-adj-b5a-ce92b12e-r1",
    "agent_instance_id": "inst-wb-adj-b5a-ce92b12e-r1-20261226",
    "session_id": "sess-wb-adj-b5a-ce92b12e-r1-20261226",
    "model_id": "hy4.1-flash",
    "role": "adjudicator",
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_mode": "adjudicator-final-adjudication",
    "runtime_hash": "cw-adjudicator-b5a-ce92b12e-r1-20261226-v1",
}

client = HttpDaemonRpcClient()
reg = client.call("agent.register", {
    "agent_id": IDENTITY["agent_id"],
    "agent_name": "B5a independent adjudicator (dispatch DSP-B5A-20261226-04)",
    "capabilities": ["cw-adjudicator-b5a-ce92b12e-r1-final"],
    "identity": IDENTITY,
})
receipt = {
    "dispatch_id": "DSP-B5A-20261226-04",
    "task_id": TASK_ID,
    "identity": {k: IDENTITY[k] for k in ("agent_id", "agent_instance_id", "session_id", "model_id", "role")},
    "model_id_note": "model_id 为宿主 env 自报标识 CODEBUDDY_CURRENT_MODEL_ID=hy4.1-flash；未冒用其他模型或前棒身份",
    "register": {k: reg.get(k) for k in ("agent_id", "agent_instance_id", "session_id", "role", "status", "model_id")},
}
(EV / "a30_register_receipt.json").write_text(json.dumps(receipt, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print(json.dumps(receipt, ensure_ascii=False))
