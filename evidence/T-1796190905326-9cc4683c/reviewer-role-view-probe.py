#!/usr/bin/env python3
"""Reviewer blind role-view probe for T-1796190905326-9cc4683c (closefix-rev-r1)."""
import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

client = HttpDaemonRpcClient()
res = client.call("get_role_view", {"task_id": "T-1796190905326-9cc4683c", "role": "reviewer"})
print(json.dumps(res, ensure_ascii=False, indent=1))
