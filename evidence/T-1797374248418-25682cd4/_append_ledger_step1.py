# -*- coding: utf-8 -*-
"""向共享 commit ledger 追加 P3-F step1 条目（读-改-写，纯增量）。"""
import json
import sys
from pathlib import Path

LEDGER = Path(r"C:/git_work/callwarden/cw_task_commit_ledger.json")
KEY = "t1797374248418_p3f_20261215_step1"

entry = {
    "task_id": "T-1797374248418-25682cd4",
    "commit_id": "3f0ed4fa7c3b767a854215ee2376482da948b80c",
    "status": "isolated_candidate_not_in_master",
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
        "（步骤0 勘误 5b4aa326 之上），隔离候选，未合并/推送/安装/重启/部署；"
        "共享刷新暂缓（留痕）；候选 diff 仅 docs/reports/P3-F-codex-command-ab.md。"
    ),
    "recorded_by": "wb-p3f-executor-20261215 / wb-p3f-executor-inst-20261215 / wb-p3f-executor-sess-20261215-7c41d9a2",
    "recorded_at": "2026-12-15",
}

raw = LEDGER.read_text(encoding="utf-8")
d = json.loads(raw)
if KEY in d:
    print("ALREADY_PRESENT", KEY)
    sys.exit(0)
before_keys = set(d.keys())
d[KEY] = entry
LEDGER.write_text(json.dumps(d, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

# 回读校验：本键落地 + 其他键原样保留
d2 = json.loads(LEDGER.read_text(encoding="utf-8"))
assert KEY in d2, "key missing after write"
assert set(d2.keys()) == before_keys | {KEY}, "other keys changed!"
print("APPENDED", KEY)
print("entries_total:", len(d2))
