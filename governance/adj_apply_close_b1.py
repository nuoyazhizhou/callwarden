"""T-1798280087755-42563be8 adjudicator apply/close（reviewer 作用域 lease）。

handoff adjudicator_accepted 已持久化后：task.apply -> task.close（均按 reviewer
作用域 lease 校验，identity.role=adjudicator），随后 lease.release(role=reviewer)。
"""
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1798280087755-42563be8"
AGENT_ID = "wb-adj-b1-42563be8-r1"
INSTANCE_ID = "inst-wb-adj-b1-42563be8-20261226"
SESSION_ID = "sess-wb-adj-b1-42563be8-20261226-r1"
MODEL_ID = "sage-2.1-flash"
LEASE_TOKEN = "b1cf1d7b3005a26d549574d07f2e27efe78c581819ee3c9612deab222ec640e1"
FENCING_COUNTER = 6

manifest = sorted(
    (Path(os.environ["USERPROFILE"]) / ".callwarden").glob("http-daemon.*.manifest.json"),
    key=lambda p: p.stat().st_mtime,
    reverse=True,
)[0]
endpoint = json.loads(manifest.read_text(encoding="utf-8"))["endpoint"]
client = HttpDaemonRpcClient(endpoint=endpoint, verify_health=False, validate_manifest=False)

identity = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_id": MODEL_ID,
    "model_mode": "adjudicator-independent",
    "system_fingerprint": "",
    "session_id": SESSION_ID,
    "role": "adjudicator",
    "runtime_hash": "cw-adjudicator-independent-v1",
}

apply_res = client.call("task.apply", {
    "task_id": TASK_ID,
    "identity": identity,
    "lease_token": LEASE_TOKEN,
    "fencing_counter": FENCING_COUNTER,
    "reviewer": AGENT_ID,
})
print("APPLY:", json.dumps(apply_res, ensure_ascii=False, indent=2))

close_res = client.call("task.close", {
    "task_id": TASK_ID,
    "identity": identity,
    "lease_token": LEASE_TOKEN,
    "fencing_counter": FENCING_COUNTER,
})
print("CLOSE:", json.dumps(close_res, ensure_ascii=False, indent=2))

release = client.call("lease.release", {
    "task_id": TASK_ID,
    "role": "reviewer",
    "token": LEASE_TOKEN,
    "identity": identity,
})
print("RELEASE_REVIEWER:", json.dumps(release, ensure_ascii=False)[:400])
