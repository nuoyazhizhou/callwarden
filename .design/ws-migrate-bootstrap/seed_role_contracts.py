#!/usr/bin/env python3
"""Seed the three legacy role contracts for T-1795331166364-09564dc0 via task.contract_set.

ONLY run after explicit principal approval. Content is the canonical A' three-role
startup template copied verbatim from cli/main.py's default role-contracts builder
(the exact payload task.create sends for newly created cards).
"""
from __future__ import annotations

import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1795331166364-09564dc0"

# Verbatim from cli/main.py default role contracts (cw.aprime.*.startup.v1).
CONTRACTS = [
    {
        "role": "executor",
        "skill_id": "none",
        "skill_version": "",
        "prompt_template_id": "cw.aprime.executor.startup.v1",
        "prompt_hash": "59A459F7786097C671D48FBEEC6E361C12D7A95BDEC4E3722169D68D5D6A73F6",
        "allowed_paths": "task-card scoped paths only",
        "forbidden_paths": "task.apply; task.close; task.supersede; out-of-scope production/schema changes",
        "commands": "task.next_action; task.claim; task.report; task.handoff",
        "acceptance_checks": "one tool/CLI link; tests; evidence manifest/hash; executor_ready_for_review",
        "required_evidence": "implementation plan; test output; negative test; daemon round-trip evidence",
        "handoff_to": "reviewer",
        "independence": "required",
    },
    {
        "role": "reviewer",
        "skill_id": "none",
        "skill_version": "",
        "prompt_template_id": "cw.aprime.reviewer.startup.v1",
        "prompt_hash": "6415033D8F134392DE16FCA130BFB762CB6C70D9F466C770EC18A20FC4CE139E",
        "allowed_paths": "read-only review evidence and structured review handoff",
        "forbidden_paths": "production edits; task.apply; task.close; task.supersede",
        "commands": "task.next_action; task.contract.get; task.handoff",
        "acceptance_checks": "independent verification of scope, diff, tests, evidence, gate and matrix condition",
        "required_evidence": "review record; findings or reviewer_pass evidence manifest/hash",
        "handoff_to": "adjudicator",
        "independence": "required",
    },
    {
        "role": "adjudicator",
        "skill_id": "none",
        "skill_version": "",
        "prompt_template_id": "cw.aprime.adjudicator.startup.v1",
        "prompt_hash": "42A5F1DEFA81008B009058C1BAF5D1A14B3EF4521E291B7B55C19BB473A77C3E",
        "allowed_paths": "final review and protected task finalization within daemon authority",
        "forbidden_paths": "production edits; local SQLite fallback; status forgery",
        "commands": "task.next_action; task.apply; task.close; task.handoff; task.supersede when separately authorized",
        "acceptance_checks": "ACCEPT requires valid reviewer lease/fencing then apply, close and next_action=COMPLETE",
        "required_evidence": "final review; lease/fencing provenance; apply/close/COMPLETE verification",
        "handoff_to": "complete",
        "independence": "required",
    },
]


def main() -> int:
    if "--approved" not in sys.argv:
        print("REFUSING to run: principal approval required (pass --approved)")
        return 3
    client = HttpDaemonRpcClient()
    for contract in CONTRACTS:
        res = client.call("task.contract_set", {
            "task_id": TASK_ID,
            "contract": contract,
        })
        print(json.dumps(res, ensure_ascii=False, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
