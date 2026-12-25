# -*- coding: utf-8 -*-
"""G4-STREAM-BARRIER Adjudicator（裴定论）独立身份注册。

只注册，不碰任务数据。与 executor（wb-executor-g4-611d28a2 系）、
reviewer（wb-reviewer-g4-611d28a2 系）、tester（树外验收，daemon 无 G4 tester
注册行）五元组零重叠。raw token 全程不落盘（本脚本不产生任何 lease）。
"""
import json
import os
import secrets
import sys

for _p in (r"C:/git_work", r"C:/git_work/callwarden"):
    if _p not in sys.path:
        sys.path.insert(0, _p)

from server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_ID = "wb-adj-g4-611d28a2"
AGENT_INSTANCE_ID = "inst-wb-adj-g4-611d28a2-20261222"
SESSION_ID = "sess-wb-adj-g4-611d28a2-20261222-" + secrets.token_hex(4)
MODEL_ID = "workbuddy"
ROLE = "adjudicator"

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "identity-register.json")


def main() -> int:
    client = HttpDaemonRpcClient()
    payload = {
        "agent_id": AGENT_ID,
        "agent_name": AGENT_ID,
        "agent_instance_id": AGENT_INSTANCE_ID,
        "session_id": SESSION_ID,
        "role": ROLE,
        "capabilities": ["g4-stream-barrier-adjudication"],
        "identity": {
            "agent_id": AGENT_ID,
            "session_id": SESSION_ID,
            "model_id": MODEL_ID,
            "role": ROLE,
            "agent_instance_id": AGENT_INSTANCE_ID,
        },
    }
    try:
        res = client.call("agent.register", payload)
        receipt = {"ok": True, "identity": payload, "result": res}
    except Exception as exc:  # noqa: BLE001
        receipt = {"ok": False, "identity": payload, "error": repr(exc)}
    with open(OUT, "w", encoding="utf-8") as fh:
        json.dump(receipt, fh, ensure_ascii=False, indent=2, default=str)
    print(json.dumps(receipt, ensure_ascii=False, indent=2, default=str))
    return 0 if receipt["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
