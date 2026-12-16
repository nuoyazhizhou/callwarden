# Tester identity registration for T-1797389700468-db582ca4 (R3 re-verification).
# Fresh five-field identity, role=tester. Writes receipt next to this script.
import json
import os
import sys

for _p in (r"C:/git_work", r"C:/git_work/callwarden"):
    if _p not in sys.path:
        sys.path.insert(0, _p)

from server.daemon_client import HttpDaemonRpcClient  # noqa: E402

IDENT = {
    "agent_id": "workbuddy-r3-tester-20261215",
    "agent_instance_id": "workbuddy-r3-tester-inst-20261215",
    "session_id": "sess-r3-tester-20261215-01",
    "model_id": "Sage-S2.1-Flash",
    "role": "tester",
}

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "identity-register.json")


def main() -> int:
    client = HttpDaemonRpcClient.get_instance()
    try:
        res = client.call(
            "agent.register",
            {
                "agent_id": IDENT["agent_id"],
                "agent_name": IDENT["agent_id"],
                "capabilities": [],
                "identity": {
                    "agent_id": IDENT["agent_id"],
                    "session_id": IDENT["session_id"],
                    "model_id": IDENT["model_id"],
                    "role": IDENT["role"],
                    "agent_instance_id": IDENT["agent_instance_id"],
                },
            },
        )
        receipt = {"ok": True, "identity": IDENT, "result": res}
    except Exception as exc:  # noqa: BLE001
        receipt = {"ok": False, "identity": IDENT, "error": repr(exc)}
    with open(OUT, "w", encoding="utf-8") as fh:
        json.dump(receipt, fh, ensure_ascii=False, indent=2, default=str)
    print(json.dumps(receipt, ensure_ascii=False, indent=2, default=str))
    return 0 if receipt["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
