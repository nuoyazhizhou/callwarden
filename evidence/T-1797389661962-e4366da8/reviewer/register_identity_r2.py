# -*- coding: utf-8 -*-
"""R4 Reviewer（第二棒重派，blind_first_pass）独立身份注册。

全新四元组（与失败首棒 wb-review-r4-e4366da8、executor、tester、adjudicator
零重叠）。只注册，不碰任务数据。原始响应落盘 identity-register-r2.json。
"""
import json
import os
import secrets
import sys

for _p in (r"C:/git_work", r"C:/git_work/callwarden"):
    if _p not in sys.path:
        sys.path.insert(0, _p)

from server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_ID = "wb-review-r4-e4366da8-r2"
AGENT_INSTANCE_ID = "inst-wb-review-r4-e4366da8-r2-20261225"
SESSION_ID = "sess-wb-review-r4-e4366da8-r2-20261225-" + secrets.token_hex(4)
MODEL_ID = "kinfra-office-agent"
ROLE = "reviewer"

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "identity-register-r2.json")


def main() -> int:
    client = HttpDaemonRpcClient()
    payload = {
        "agent_id": AGENT_ID,
        "agent_name": AGENT_ID,
        "agent_instance_id": AGENT_INSTANCE_ID,
        "session_id": SESSION_ID,
        "role": ROLE,
        "capabilities": ["cw-reviewer-independent"],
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
