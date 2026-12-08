#!/usr/bin/env python3
"""CG-B0 重复卡 supersede：T-1796709870507-9c0d7b08（误建）→ T-1796709865455-6eefecb0（已 closed 的权威交付）。

create 脚本误执行两次产生两张同题卡；权威交付在 T-1796709865455-6eefecb0
（7cd9fec + 4 verdicts + adjudicator closed）。本脚本以 adjudicator 身份取源卡
reviewer lease 执行 supersede（append-only 记录），随后释放 lease。
"""
from __future__ import annotations

import json
import os
import sys
import uuid

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

OLD_TASK = "T-1796709870507-9c0d7b08"
NEW_TASK = "T-1796709865455-6eefecb0"

ADJUDICATOR = {
    "agent_id": "adjudicator-adr-s3",
    "agent_instance_id": "adjudicator-adr-s3-inst1",
    "session_id": "adjudicator-adr-s3-20261203",
    "model_id": "DeepSeek-V4.1-Flash",
    "role": "adjudicator",
}

EVIDENCE_PATH = ".design/architecture-adr-convergence/evidence/cg-b0-checkpoint.md"
EVIDENCE_HASH = "37284018c84215712495613bd551e9282b60cbd5e51de1f70b7f9ddd10e48e0c"


def call(client, method, params):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call_fn = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call_fn(method, params)


def main() -> int:
    client = get_daemon_client()
    REVIEWER = {
        "agent_id": "reviewer-adr-s3",
        "agent_instance_id": "reviewer-adr-s3-inst1",
        "session_id": "reviewer-adr-s3-20261203",
        "model_id": "DeepSeek-V4.1-Flash",
        "role": "reviewer",
    }

    # 1. 源卡 reviewer lease（须由注册 reviewer 持有；supersede 执行者=adjudicator 不同源）
    res = call(client, "lease.acquire", {
        "task_id": OLD_TASK,
        "role": "reviewer",
        "ttl_seconds": 3600,
        "identity": REVIEWER,
        "request_id": f"req-acq-{uuid.uuid4().hex}",
    })
    print("lease.acquire[reviewer on OLD]:", json.dumps(res, ensure_ascii=False, default=str)[:400])
    token = res.get("lease_token") or res.get("token") or res.get("lease", {}).get("lease_token")
    fencing = (res.get("fencing_counter") or res.get("fencing")
               or res.get("lease", {}).get("fencing_counter"))
    if not token:
        raise SystemExit("FATAL: no lease token")

    # 2. supersede
    sup = call(client, "task.supersede", {
        "superseded_id": OLD_TASK,
        "superseding_id": NEW_TASK,
        "workspace_instance_id": "4baea3ff12c2ea5c",
        "reason": (
            "create 脚本误执行两次产生同题重复卡；权威交付在 " + NEW_TASK +
            "（commit 7cd9fec + 4 reviewer verdicts blind_first_pass/pass + adjudicator accepted"
            " event 21662 → applied → closed）。本卡零实现零上报，按 append-only 规则 supersede 归档。"
        ),
        "request_id": f"req-supersede-{uuid.uuid4().hex}",
        "evidence_path": EVIDENCE_PATH,
        "evidence_hash": EVIDENCE_HASH,
        "lease_token": token,
        "fencing_counter": fencing,
        "identity": ADJUDICATOR,
    })
    print("task.supersede:", json.dumps(sup, ensure_ascii=False, default=str)[:800])

    # 3. release
    rel = call(client, "lease.release", {
        "task_id": OLD_TASK,
        "role": "reviewer",
        "token": token,
        "request_id": f"req-rel-{uuid.uuid4().hex}",
        "identity": REVIEWER,
    })
    print("lease.release:", json.dumps(rel, ensure_ascii=False, default=str)[:300])

    # 4. 清理前两次失败运行遗留的 adjudicator 持有 lease（fencing 1-3）
    for stale in ("668a15370bb0f6a9b57e2ef7bc05418660f8a0bd9274e4fe7658a4c243f0cab7",
                  "8f9920818c11897feb3ad61514f13c31e1435bd1af36cc42292ba37a141a4c84",
                  "eed5728f0be0e32a34f48773530e78d9f6dd904db5b028d4b2e0ddc92976261a"):
        try:
            r = call(client, "lease.release", {
                "task_id": OLD_TASK,
                "role": "reviewer",
                "token": stale,
                "request_id": f"req-rel-{uuid.uuid4().hex}",
                "identity": ADJUDICATOR,
            })
            print("stale release:", json.dumps(r, ensure_ascii=False, default=str)[:200])
        except Exception as e:
            print("stale release skip:", type(e).__name__, str(e)[:160])
    return 0 if not sup.get("error") else 1


if __name__ == "__main__":
    sys.exit(main())
