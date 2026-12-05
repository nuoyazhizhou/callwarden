"""Phase 4 验收取证：注册 tester 身份到共享 daemon（只做注册，不碰任务数据）。"""
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

client = HttpDaemonRpcClient()
result = client.call("agent.register", {
    "agent_id": "callwarden-alm-tester-tester01",
    "agent_name": "纪有据（callwarden-alm-tester）",
    "agent_instance_id": "callwarden-alm-tester-tester01",
    "session_id": "sess-tester-roofix-alm01-20261128",
    "role": "tester",
    "capabilities": ["acceptance-evidence", "phase4-verification"],
})
print("register result:", result)
