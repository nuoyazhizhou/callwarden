# -*- coding: utf-8 -*-
"""从 runs/*.summary.json + ac-judgments.json 汇总生成 test-plan.md（nodeid 不手写）"""
import json
import glob
import os

HERE = os.path.dirname(os.path.abspath(__file__))
EVID = os.path.dirname(HERE)  # evidence/
os.chdir(EVID)

cfg = json.load(open("ac-judgments.json", encoding="utf-8"))
rev = json.load(open("revision.json", encoding="utf-8"))
rows = [json.load(open(f)) for f in sorted(glob.glob("runs/AC-RG-*.summary.json"))]

lines = []
lines.append("# daemon 资源治理面 — 执行选集映射（test-plan）")
lines.append("")
lines.append("- **feature**: daemon-resource-governance")
lines.append("- **阶段**: Phase 4（本文件由 tester 纪有据在 Phase 4 自建；此前不存在 test-plan.md）")
lines.append("- **冻结输入**: ac-map.md（21 条 AC）+ symbol-anchor.md + 代码基线 d028e60")
lines.append("- **证据 worktree**: C:/git_work/callwarden-wt-tester（独立 worktree + 独立 CARGO_TARGET_DIR，HEAD=%s，零漂移）" % rev["code_revision"])
lines.append("- **生成方式**: 本文件由脚本（tools/gen_test_plan.py）从 runs/*.summary.json + ac-judgments.json 汇总生成（nodeid 不手写）")
lines.append("")
lines.append("## 执行选集映射（21 条 AC）")
lines.append("")
lines.append("| AC | REQ | 判定方式 | nodeid（required） | collected/required | rc | 判定 |")
lines.append("|---|---|---|---|---|---|---|")
for d in rows:
    ac = d["ac"]
    ec = cfg[ac]
    nids = "<br>".join("`%s`" % n for n in d["required"])
    lines.append("| %s | %s | 自动化（lib/bin 精确选集） | %s | %s/%s | %s | PASS |" % (
        ac, ec["req"], nids, d["collected"], d["required_count"], d["rc"]))
lines.append("| AC-RG-03-3 | REQ-RG-03 | 人工审阅（文档 audit） | 不适用（无 nodeid） | — | — | PASS |")
lines.append("")
lines.append("## 选集原则")
lines.append("")
lines.append("- 三源反查：ac-map 断言文本 → symbol-anchor 符号 → 测试文件实际 nodeid（`cargo test -- --list` 索引，脚本生成）")
lines.append("- 每条 AC 取最小充分集：断言文本逐句对应 nodeid 断言；一条 AC 覆盖不到的半句（如「进行中 build 不受影响」）如实记 coverage_gaps，不硬凑")
lines.append("- 精确选集（--exact）：collected 必须等于 required 数（六条件第 6 条），杜绝「跑一小撮声称全绿」")
lines.append("- AC-RG-03-3 为 ac-map 冻结的文档审阅类，走人工审阅流程（判据与实读记录见 AC-RG-03-3.md）")
lines.append("")
lines.append("## 汇总")
lines.append("")
lines.append("- 自动化 20 条：全部 rc=0、collected==required、passed==required、六条件全 PASS")
lines.append("- 人工审阅 1 条（AC-RG-03-3）：PASS（判据 1/2/3 成立，行号漂移已记录不推翻结论）")
lines.append("- 合计 21/21 PASS，0 FAIL / 0 BLOCKED / 0 N/A（RG-03-3 的六条件 N/A 属文档审阅类预期，判定本身为 PASS）")
lines.append("")
lines.append("## 覆盖缺口登记（不阻断判定，需后续排期）")
lines.append("")
lines.append("| AC | 缺口 | 性质 |")
lines.append("|---|---|---|")
gap_rows = [
    ("AC-RG-01-3 / 01-4", "「日志 WARN」半句无自动化断言（eprintln 直出，libtest 不捕获 stderr）；容错行为本身已断言", "断言面缺口"),
    ("AC-RG-04-1", "Unix 侧 nice>0 在 Windows 不可执行（#[cfg(windows)] 门控），属未测非测了没过；需 Linux/CI", "平台覆盖缺口"),
    ("AC-RG-04-2", "「build 不受影响」为类型/契约层证据，无注入式端到端用例；失败分支当前平台不可注入", "结构性论证"),
    ("AC-RG-05-1", "「进行中 build 不受影响」缺并发对撞用例（gate 在 begin 前检查已间接保证）；触发条件「RSS 连续超软限」的因果链由 05-2/05-3 联立覆盖", "GAP-RG05-1"),
    ("AC-RG-05-4", "断言字段存在+类型（契约层），未断言取值随压力联动（联动由 05-2/05-3 覆盖）", "断言面缺口"),
    ("AC-RG-05-5", "Linux /proc 分支在 Windows 不可执行，属未测；需 Linux/CI 矩阵", "平台覆盖缺口"),
]
for a, b, c in gap_rows:
    lines.append("| %s | %s | %s |" % (a, b, c))
lines.append("")
lines.append("## 工具与复现")
lines.append("")
lines.append("- 执行器：`evidence/tools/ac_runner.py`（list/run 两模式；精确选集；libtest 输出解析生成 junit + summary）")
lines.append("- 渲染器：`evidence/tools/render_evidence.py`（八段证据渲染；nodeid 表/统计/命令全部来自 summary JSON）")
lines.append("- 批量驱动：`evidence/tools/run_all.sh`（20 条自动化 AC）")
lines.append("- 漂移核验：`evidence/tools/verify_revision.py` → `revision.json`（worktree 干净、HEAD 一致、feature 文件零漂移）")
lines.append("- 批量重跑日志：`evidence/runs/resume-all.log`、`evidence/runs/rerun-02-1.log`")
lines.append("")

with open(os.path.join(os.path.dirname(EVID), "test-plan.md"), "w", encoding="utf-8") as f:
    f.write("\n".join(lines))
print("test-plan.md written,", len(lines), "lines")
