# -*- coding: utf-8 -*-
"""P3-F 收尾：step0 状态 isolated_candidate_not_in_master -> integrated，
追加 step1 条目（executor 的 _append_ledger_step1.py 未执行，评审 🟡-1 指出台账缺 step1）。
读-改-写，纯增量，回读校验其他键原样保留。"""
import json
import sys
from pathlib import Path

LEDGER = Path(r"C:/git_work/callwarden/cw_task_commit_ledger.json")
MERGE_SHA = "779e91a7"  # 短 sha，完整 sha 由调用方以环境变量 MERGE_FULL 覆盖
import os
MERGE_FULL = os.environ.get("MERGE_FULL", MERGE_SHA)
VERDICT = "V-74f9bf5c06b652e5faef49d4"

K0 = "t1797374248418_p3f_20261215_step0"
K1 = "t1797374248418_p3f_20261215_step1"

raw = LEDGER.read_text(encoding="utf-8")
d = json.loads(raw)
before_keys = set(d.keys())

# --- step0：状态更新 ---
assert K0 in d, "step0 entry missing"
e0 = d[K0]
assert e0["commit_id"].startswith("5b4aa326"), e0["commit_id"]
if e0.get("status") != "integrated":
    e0["status"] = "integrated"
    e0["note"] = (
        e0.get("note", "").rstrip()
        + f"；2026-12-16 用户指示收尾，已合并回 master（merge {MERGE_FULL}，"
          f"Reviewer PASS {VERDICT}），状态 isolated_candidate_not_in_master -> integrated。"
    )

# --- step1：追加条目 ---
if K1 in d:
    print("ALREADY_PRESENT", K1)
else:
    d[K1] = {
        "task_id": "T-1797374248418-25682cd4",
        "commit_id": "3f0ed4fa7c3b767a854215ee2376482da948b80c",
        "status": "integrated",
        "scope": (
            "P3-F step1 (S-1797374248434-26588558): docs/reports/P3-F-codex-command-ab.md 新增——"
            "同基线四角色受控实验（8 份全新 Codex 只读会话，A/B 交替先手，gpt-5.6-terra/high/258400/"
            "read-only/never 实记 8/8 一致，提示词逐字落地 8/8）：主指标累计 input 合计 −23.7%"
            "（adjudicator −70.3% / reviewer −33.5% / executor −22.3% / planner +84.1% 负收益如实交付）；"
            "未缓存量 −0.1%（节省主要来自缓存与轮数：响应 35→26）；失败调用 14→1（−92.9%）、"
            "actions 探索 12→4（−66.7%）；末轮输入 −0.1%（代理量）。AC3 评分 7/8 通过"
            "（唯一回归 planner-A「下一棒：Planner」错答+仅读 gap 一个动作）；"
            "回执核验 8/8 无虚报；报告含有边界启用建议与缓存/n=1 限制声明，不换算实付金额。"
        ),
        "report_request_id": "req-a40411e53405",
        "evidence_path": (
            "C:/Users/wanpi/.codex/visualizations/2026/12/09/01a25a3e-2bb8-7f72-8c0d-c1d197dc56c8/"
            "P3-C/lead-followup/context-followup-5995cee3/P3-F/evidence/T-1797374248418-25682cd4/"
            "usage-recompute.json"
        ),
        "evidence_sha256": "7e19c223fc47ea9d5e51f55d6b19027372d4a2e896158e727a3e70ece8cdf939",
        "base_commit": "5995cee33c7eab9a5469db4bb022daeadc372302",
        "note": (
            "message 内嵌 task_id；独立 worktree cw-p3f-t1797374248418 detached HEAD"
            "（步骤0 勘误 5b4aa326 之上），隔离候选；2026-12-16 用户指示收尾，"
            f"已合并回 master（merge {MERGE_FULL}，Reviewer PASS {VERDICT}），"
            "worktree 已回收；共享刷新按隔离候选先例暂缓（留痕）；"
            "候选 diff 仅 docs/reports/P3-F-codex-command-ab.md。"
        ),
        "recorded_by": "wb-p3f-executor-20261215 / wb-p3f-executor-inst-20261215 / wb-p3f-executor-sess-20261215-7c41d9a2（补登：主理人收尾）",
        "recorded_at": "2026-12-16",
    }

LEDGER.write_text(json.dumps(d, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

# 回读校验
d2 = json.loads(LEDGER.read_text(encoding="utf-8"))
assert K0 in d2 and d2[K0]["status"] == "integrated"
assert K1 in d2 and d2[K1]["commit_id"].startswith("3f0ed4fa")
assert set(d2.keys()) == before_keys | {K1}, "other keys changed!"
print("OK step0->integrated; step1 appended")
print("entries_total:", len(d2))
