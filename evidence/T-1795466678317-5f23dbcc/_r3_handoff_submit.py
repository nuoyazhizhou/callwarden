# -*- coding: utf-8 -*-
"""Reviewer r3 structured handoff (reviewer_pass -> adjudicator) for
T-1795466678317-5f23dbcc fix_defect S-0d21409aa12e0c6e6323e474,
binding verdict V-434f3a8266bfa97fdca69cd0."""
import json

from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK = "T-1795466678317-5f23dbcc"
STEP = "S-0d21409aa12e0c6e6323e474"
IDENTITY = {
    "agent_id": "reviewer-loopforge-r3",
    "agent_instance_id": "reviewer-loopforge-r3",
    "session_id": "sess-reviewer-loopforge-r3-20261203",
    "model_id": "workbuddy",
    "role": "reviewer",
}
LEASE_TOKEN = "a76d231bd3763910ca70ff8b35d71d0d5821d1ee722bf3bf6606c6351b5bc510"
FENCING = 5

params = {
    "task_id": TASK,
    "step_id": STEP,
    "from_role": "reviewer",
    "outcome": "reviewer_pass",
    "next_role": "adjudicator",
    "next_action": "提交裁决",
    "reason": (
        "复评 PASS（verdict V-434f3a8266bfa97fdca69cd0）：上轮 F1/F2 blocker 已整改关闭"
        "（migration_v62 双 catalog 补 key；step2-evidence 补 104fc14 触碰披露且台账修正句"
        "经三态实测属实）；超范围 db/db_tasks.py 6 行（task_gate_reject 限流改按 target "
        "rework_count）经实证裁定保留——基线 66c959b 上"
        " test_gate_reject_defaults_target_and_rework_limit 失败（KeyError: 'error'），"
        "递增/返回均在 target，与 Rust 权威路径 f3b04f8 及 8878bec ledger note 三方对齐，"
        "修正后 13P。附 3 条非阻塞 findings（相邻 install.py 4 key 归属"
        " T-1796110066832；「13 项全绿」陈旧断言；台账表述滞后已提前达成）。"
    ),
    "independence_requirement": "required",
    "request_id": "req-reviewer-loopforge-r3-20261203-h1",
    "report_request_id": "req-04844003ea65",
    "evidence_path": "docs/evidence/T-1795466678317-5f23dbcc-step2-evidence.json",
    "evidence_hash": "ec23106431377ed02c888bafca35d979fb7f21f9b1d175c7f6b2ac42e7f77753",
    "lease_token": LEASE_TOKEN,
    "fencing_counter": FENCING,
    "agent_session_id": IDENTITY["session_id"],
    "identity": IDENTITY,
}

cli = HttpDaemonRpcClient()
res = cli.call("task.handoff", params)
print(json.dumps(res, ensure_ascii=False, indent=1))
