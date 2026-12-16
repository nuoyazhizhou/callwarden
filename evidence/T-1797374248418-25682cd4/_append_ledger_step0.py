# -*- coding: utf-8 -*-
"""向 cw_task_commit_ledger.json 追加 P3-F step0 台账条目（幂等：key 已存在则拒绝）。"""
import json

p = r'C:\git_work\callwarden\cw_task_commit_ledger.json'
with open(p, encoding='utf-8') as f:
    raw = f.read()

d = json.loads(raw)
key = 't1797374248418_p3f_20261215_step0'
if key in d:
    raise SystemExit('key already exists: ' + key)
d[key] = {
    "task_id": "T-1797374248418-25682cd4",
    "commit_id": "5b4aa32655e035400256ff1033a01389d03ccb7c",
    "status": "isolated_candidate_not_in_master",
    "scope": "P3-F step0 (S-1797374248433-2656f3c8): docs/reports/P3-E-codex-context-ab.md 读层口径勘误——温读 8.36%/−91.6% 跨轮误用更正为全程同分母（冷读 95,372B + 温读 15,983B = 111,355B vs 朴素基线 191,080B，省 79,725B −41.72%）；§3.3 明确末轮输入为代理量、cached 为 input 子集、缓存顺序与样本量限制因果解释；修复悬空引用「见 3.4」。原测量数值与 P3-E 证据原件/manifest/原提交均不动。",
    "report_request_id": "req-24383c2df924",
    "evidence_path": "C:/Users/wanpi/.codex/visualizations/2026/12/09/01a25a3e-2bb8-7f72-8c0d-c1d197dc56c8/P3-C/lead-followup/parallel-160c2c0b/P3-E/evidence/T-1797329714013-2c0b266c/usage-recompute.json",
    "evidence_sha256": "89cf78223d62042c95d7c915214e1b5f21c55d5f61002d5b1929b4707b6b5050",
    "base_commit": "5995cee33c7eab9a5469db4bb022daeadc372302",
    "note": "message 内嵌 task_id；独立 worktree cw-p3f-t1797374248418 detached HEAD @ 5995cee3，隔离候选，未合并/推送/安装/重启/部署；共享刷新暂缓（留痕）；候选 diff 仅 docs/reports/P3-E-codex-context-ab.md。",
    "recorded_by": "wb-p3f-executor-20261215 / wb-p3f-executor-inst-20261215 / wb-p3f-executor-sess-20261215-7c41d9a2",
    "recorded_at": "2026-12-15"
}

with open(p, 'w', encoding='utf-8', newline='') as f:
    json.dump(d, f, ensure_ascii=False, indent=2)
    f.write('\n')
print('appended', key)
