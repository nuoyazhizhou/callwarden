#!/usr/bin/env python3
"""T8 lease acquire with retry (daemon unstable tonight)."""
from __future__ import annotations

import json
import sys
import time

sys.path.insert(0, "C:/git_work")
sys.path.insert(0, "C:/git_work/callwarden-worker/runs/preq-t6-integration")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402
import _t8_gov  # noqa: E402

client = HttpDaemonRpcClient()
ident = _t8_gov.build_identity()
for attempt in range(12):
    try:
        res = client.call("lease.acquire", {
            "task_id": _t8_gov.TASK_ID,
            "role": "executor",
            "identity": ident,
            "ttl_seconds": 3600,
        })
        print(json.dumps(res, ensure_ascii=False, indent=1))
        sys.exit(0)
    except Exception as exc:  # noqa: BLE001
        print(f"attempt {attempt + 1} failed: {exc}", file=sys.stderr)
        time.sleep(15)
print("all attempts failed", file=sys.stderr)
sys.exit(1)
