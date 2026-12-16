#!/usr/bin/env python3
"""批次集合一致性核验 + 12 新增用例状态核对（脚本生成，绝不手写）。"""
import json

a = json.load(open("nodeids-batchA-next_action_test.json", encoding="utf-8"))
b = json.load(open("nodeids-batchB-task_loop.json", encoding="utf-8"))
a_ids = {t["nodeid"] for t in a["tests"]}
b_all = {t["nodeid"] for t in b["tests"]}
b_na = {n for n in b_all if n.startswith("daemon::task_loop::next_action_test::")}

print("batchA unique:", len(a_ids))
print("batchB total unique:", len(b_all))
print("batchB next_action_test subset:", len(b_na))
print("A == B-subset:", a_ids == b_na)

new12 = [
    "adjudicator_returned_pass_with_completed_remediation_returns_to_reviewer",
    "new_independent_pass_with_same_snapshot_projects_adjudicate",
    "new_independent_pass_with_different_snapshot_projects_adjudicate",
    "second_adjudicator_return_consumes_new_pass_and_returns_to_reviewer",
    "remediation_bound_to_other_verdict_does_not_consume_pass",
    "reviewer_blocked_outcome_remediation_does_not_consume_pass",
    "incomplete_remediation_step_does_not_consume_pass",
    "report_without_handoff_does_not_consume_pass",
    "handoff_for_another_report_does_not_consume_pass",
    "active_non_reviewer_lease_still_waits_despite_consumed_pass",
    "unrelated_task_remediation_does_not_consume_pass",
    "reviewer_blocked_remediation_does_not_shadow_later_pass_adjudicate",
]
full = {t["nodeid"]: t["status"] for t in a["tests"]}
bad = []
for n in new12:
    nid = "daemon::task_loop::next_action_test::" + n
    st = full.get(nid, "MISSING")
    if st != "ok":
        bad.append((nid, st))
    print(nid, "->", st)
print("new12_all_ok:", not bad)

# 落盘核验结果
out = {
    "batchA_unique": len(a_ids),
    "batchB_unique": len(b_all),
    "batchB_next_action_subset": len(b_na),
    "batchA_equals_batchB_subset": a_ids == b_na,
    "new12_all_ok": not bad,
    "new12_bad": bad,
    "new12_statuses": {
        "daemon::task_loop::next_action_test::" + n: full.get(
            "daemon::task_loop::next_action_test::" + n, "MISSING"
        )
        for n in new12
    },
}
with open("set-verification.json", "w", encoding="utf-8") as f:
    json.dump(out, f, ensure_ascii=False, indent=1)
