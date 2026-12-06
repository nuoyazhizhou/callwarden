# -*- coding: utf-8 -*-
"""CG-A3 台账闭环：verified_status 更新为 closed（只改本卡条目字段）。"""
import json
import os

LEDGER = os.path.join(
    os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(
        os.path.abspath(__file__))))), "cw_task_commit_ledger.json")

ENTRY_KEY = "t1796108999469_cga3_delivery_20261206"

with open(LEDGER, "r", encoding="utf-8") as f:
    data = json.load(f)

entry = data[ENTRY_KEY]
entry["verified_status"] = (
    "closed; 2/2 steps done; reviewer verdict V-a30f111f0e14b1325a6a43c5 "
    "(blind_first_pass/pass, snapshot 30d2f6e660a70026, 5 clause pass + 2 finding); "
    "handoff 链 event 22566/22567/22570; adjudicator accepted; apply/close "
    "以 reviewer-role lease fencing=2 完成"
)
entry["adjudicator"] = "trae-adjudicator / inst-1793414579172-adj / sess-1793414579172-adj"

with open(LEDGER, "w", encoding="utf-8") as f:
    json.dump(data, f, ensure_ascii=False, indent=2)
    f.write("\n")
print("ledger closed update done")
