"""Adjudicator 独立身份注册（daemon RPC agent.register）。

仅注册本人五字段身份，不取租约、不 claim：
- 裁决交接与 apply/close 分两步按 authorization.lease_role=reviewer 另取租约；
- 注册不产生 token，本脚本无凭据。

身份五字段（全新独立于 executor / reviewer / tester 前三棒）：
  agent_id          = wb-adj-obs003-4ed6f6f4
  agent_instance_id = inst-wb-adj-obs003-4ed6f6f4-20261225
  session_id        = sess-wb-adj-obs003-4ed6f6f4-20261225-b3321ba7
  model_id          = custom-local:Sage-S2.1-Flash（本机 CODEBUDDY_CURRENT_MODEL_ID 实测值）
  role              = adjudicator
"""

import json
import sys

sys.path.insert(0, r"C:\git_work\callwarden")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

AGENT_ID = "wb-adj-obs003-4ed6f6f4"
INSTANCE_ID = "inst-wb-adj-obs003-4ed6f6f4-20261225"
SESSION_ID = "sess-wb-adj-obs003-4ed6f6f4-20261225-b3321ba7"
MODEL_ID = "custom-local:Sage-S2.1-Flash"
ROLE = "adjudicator"

IDENTITY = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "model_id": MODEL_ID,
    "role": ROLE,
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_mode": "adjudicator-independent",
    "runtime_hash": "cw-adj-obs003-v1",
}

client = HttpDaemonRpcClient()
reg = client.call(
    "agent.register",
    {
        "agent_id": AGENT_ID,
        "agent_name": "OBS003-R1 followup independent adjudicator",
        "capabilities": ["cw-adjudicator-obs003"],
        "identity": IDENTITY,
    },
)

# 只回显非敏感字段（注册不产生 token）
safe = {k: reg.get(k) for k in ("agent_id", "agent_instance_id", "session_id", "role", "status")}
print(json.dumps(safe, ensure_ascii=False, indent=2))
