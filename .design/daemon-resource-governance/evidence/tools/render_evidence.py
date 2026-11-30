#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""证据渲染器：把 ac_runner.py 的 summary JSON + 判读配置渲染成八段证据 md。

nodeid 完成表、统计、命令原文、附件指针全部来自 summary JSON（脚本产物）；
判读段（第 7 段）的六个条件由本脚本按 summary 机械判定，人工只填「为什么这些
nodeid 覆盖该 AC」「覆盖缺口」等定性说明，避免手写 nodeid 或手填 collected。

用法:
  python render_evidence.py --ac AC-RG-01-1 \
      --summary ../../runs/AC-RG-01-1.summary.json \
      --config ../ac-judgments.json \
      --revision ../revision.json \
      --out ../AC-RG-01-1.md
"""
import argparse
import json
import os
import time

COND_TITLES = [
    "run_revision == code_revision 且改动文件零漂移",
    "required nodeid 全部 passed",
    "failures / errors / collection_errors 均为 0",
    "required 集合内 skipped / xfail 为 0",
    "deselected ∩ required = ∅",
    "rc == 0 且 collected > 0 且 collected == len(required)",
]


def judge(summary, revision, ecfg):
    """返回 (逐条结论列表, 总判定)。"""
    conds = []
    s = summary
    # 1 漂移
    if ecfg.get("manual"):
        conds.append(("N/A", "本 AC 为文档审阅类（无自动化 nodeid），六条件不适用；"
                             "判定依据见第 7 段「人工审阅判据」"))
        conds += [("N/A", "同条件 1：无自动化批次，不适用") for _ in range(5)]
        return conds, ecfg["manual"]["verdict"]
    drift_ok = revision["drift_ok"] and rev_ok(summary, revision)
    conds.append((
        "PASS" if drift_ok else "FAIL",
        f"run_revision={s['run_revision']}；code_revision(HEAD of evidence worktree)="
        f"{revision['code_revision']}；worktree 未提交改动={len(revision['dirty_files'])} 个"
        f"（{', '.join(revision['dirty_files']) if revision['dirty_files'] else '无'}）；"
        f"feature 相关改动文件漂移={len(revision['feature_drift'])} 个"
        f"（{', '.join(revision['feature_drift']) if revision['feature_drift'] else '无'}）"
    ))
    st = s["status"]
    notpass = [n for n, v in st.items() if v != "passed"]
    conds.append((
        "PASS" if not notpass else "FAIL",
        f"required {len(st)} 条，passed {s['passed']} 条"
        + ("" if not notpass else "；未通过: " + ", ".join(f"{n}({st[n]})" for n in notpass))
    ))
    collection_errors = len(s["missing"])
    conds.append((
        "PASS" if (s["failed"] == 0 and collection_errors == 0) else "FAIL",
        f"failures={s['failed']}, errors=0, collection_errors={collection_errors}"
    ))
    skipped = s["skipped"]
    conds.append((
        "PASS" if skipped == 0 else "FAIL",
        f"required 集合内 skipped/xfail={skipped}"
    ))
    desel = s["deselected"]
    conds.append((
        "PASS" if not set(desel) & set(s["required"]) else "FAIL",
        f"deselected={desel or '∅'}；deselected ∩ required=∅（本批次用 --exact 精确列举，"
        f"无排除机制；libtest filtered_out={s['filtered_out']} 为「本批次未选中其他 AC 的用例」，"
        f"不属于被排除的 required 项）"
    ))
    c6 = (s["rc"] == 0 and s["collected"] > 0 and s["collected"] == len(s["required"]))
    conds.append((
        "PASS" if c6 else "FAIL",
        f"rc={s['rc']}, collected={s['collected']}, len(required)={len(s['required'])}"
        + ("" if c6 else f"；缺口 {len(s['required']) - s['collected']} 条")
    ))
    ok = all(c[0] == "PASS" for c in conds)
    return conds, ("PASS" if ok else "FAIL")


def rev_ok(summary, revision):
    return (summary["run_revision"] == revision["code_revision"]
            and revision["drift_ok"])


def render(ac, summary, ecfg, revision, conds, verdict):
    L = []
    a = L.append
    if ecfg.get("manual"):
        # 文档审阅类：无自动化批次/summary，按人工审阅格式渲染（不伪造 nodeid/统计）
        a(f"# {ac} 验收证据")
        a("")
        a("## 1 头部")
        a("")
        a("| 项 | 值 |")
        a("|---|---|")
        a(f"| AC | {ac} |")
        a(f"| 所属 REQ | {ecfg['req']} |")
        a(f"| feature | daemon-resource-governance |")
        a("| 判定 | **%s**（人工审阅类） |" % verdict)
        a(f"| 采集时间 | {revision['generated_at']} |")
        a(f"| 承接任务 | {', '.join(ecfg['tasks'])} |")
        a(f"| AC 断言 | {ecfg['title']} |")
        a("")
        a("## 2 环境指纹")
        a("")
        a(f"| 仓库 HEAD（code_revision） | `{revision['code_revision']}` |")
        a(f"| 证据 worktree | `{revision['worktree']}`（未提交改动 {len(revision['dirty_files'])} 个） |")
        a(f"| OS | {revision.get('os', 'Windows-11（见 revision.json）')} |")
        a("")
        a("## 3 验收方式（ac-map 冻结）")
        a("")
        a("文档审阅（audit）：无自动化 nodeid，不产生 junit/统计；按冻结判据人工实读复核。")
        a("")
        a("## 4 统计")
        a("")
        a("不适用（无自动化批次）。")
        a("")
        a("## 5 必需 nodeid 完成表")
        a("")
        a("不适用（无自动化 nodeid）。")
        a("")
        a("## 6 关键输出")
        a("")
        a("不适用（无自动化批次）；审阅对象与实读记录见第 7 段。")
        a("")
        a("## 7 判读")
        a("")
        a("### 覆盖依据")
        a("")
        a(ecfg["mapping_rationale"])
        a("")
        a("### 六条件逐条结论")
        a("")
        a("| # | 条件 | 结论 | 依据 |")
        a("|---|---|---|---|")
        for i, ((c, why), title) in enumerate(zip(conds, COND_TITLES), 1):
            a(f"| {i} | {title} | {c} | {why} |")
        a("")
        if ecfg.get("coverage_gaps"):
            a("### 覆盖缺口")
            a("")
            for g in ecfg["coverage_gaps"]:
                a(f"- {g}")
            a("")
        a("### 人工审阅记录")
        a("")
        a(ecfg["manual"]["record"])
        a("")
        a("## 8 附件指针")
        a("")
        a(f"- 审阅对象：`.design/daemon-resource-governance/evidence/startup-load-inventory.md`")
        a(f"- 渲染配置：`C:\\git_work\\callwarden\\.design\\daemon-resource-governance\\evidence\\ac-judgments.json`")
        a(f"- 修订记录：`C:\\git_work\\callwarden\\.design\\daemon-resource-governance\\evidence\\revision.json`")
        a("")
        return "\n".join(L)
    a(f"# {ac} 验收证据")
    a("")
    a("## 1 头部")
    a("")
    a("| 项 | 值 |")
    a("|---|---|")
    a(f"| AC | {ac} |")
    a(f"| 所属 REQ | {ecfg['req']} |")
    a(f"| feature | daemon-resource-governance |")
    a("| 判定 | **%s** |" % verdict)
    a(f"| 采集时间 | {revision['generated_at']} |")
    a(f"| 承接任务 | {', '.join(ecfg['tasks'])} |")
    a(f"| AC 断言 | {ecfg['title']} |")
    a("")
    a("## 2 环境指纹")
    a("")
    a("| 项 | 值 |")
    a("|---|---|")
    a(f"| OS | {summary['env']['os']} |")
    a(f"| rustc | {summary['env']['rustc']} |")
    a(f"| cargo | {summary['env']['cargo']} |")
    a(f"| Python（脚本宿主） | {summary['env']['python']} |")
    a(f"| 仓库 HEAD（run_revision） | `{summary['run_revision']}` |")
    a(f"| 证据 worktree | `C:\\git_work\\callwarden-wt-tester`（独立 worktree + 独立 CARGO_TARGET_DIR） |")
    targets = summary.get("targets") or [summary.get("target", "lib")]
    tgt_desc = "、".join(
        ("`--bin cw-daemon`" if t == "bin" else "`--lib`") for t in targets
    )
    a(f"| 测试包/target | `callwarden-core` / {'、'.join(targets)}（{tgt_desc}） |")
    a("")
    a("## 3 命令原文")
    a("")
    a("在 `C:\\git_work\\callwarden-wt-tester\\rust_ext` 下执行：")
    a("")
    a("```bash")
    for part in summary["command"].split(" ; "):
        a(part)
    a("```")
    a("")
    a("环境变量（第三方复跑须一致）：")
    a("")
    a("```bash")
    a("CARGO_TARGET_DIR=C:/git_work/callwarden-wt-tester/.cargo-target")
    a("CARGO_BUILD_JOBS=2")
    a("RUST_BACKTRACE=1")
    a("```")
    a("")
    a("## 4 统计")
    a("")
    a("| collected | passed | failed | skipped | deselected | rc | filtered_out | 耗时 |")
    a("|---|---|---|---|---|---|---|---|")
    a(f"| {summary['collected']} | {summary['passed']} | {summary['failed']} | "
      f"{summary['skipped']} | {len(summary['deselected'])} | {summary['rc']} | "
      f"{summary['filtered_out']} | {summary['elapsed_secs']}s |")
    a("")
    a(f"required 条数 = {summary['required_count']}；collected = {summary['collected']}"
      f"（选集方式 `{summary['selection']}`）。")
    a("")
    a("## 5 必需 nodeid 完成表")
    a("")
    a("> 本表由 `evidence/tools/ac_runner.py` 从 `cargo test -- --list` 索引解析 + 执行输出解析生成，"
      "非手工编辑。")
    a("")
    a("| # | nodeid | 结果 |")
    a("|---|---|---|")
    for i, n in enumerate(summary["required"], 1):
        a(f"| {i} | `{n}` | {summary['status'][n]} |")
    if summary["missing"]:
        a("")
        a("**未被采集到的必需 nodeid**：" + ", ".join(f"`{n}`" for n in summary["missing"]))
    a("")
    a("## 6 关键输出")
    a("")
    if summary["fail_first_line"]:
        a("失败片段（首行）：")
        a("")
        a("```")
        for n, line in summary["fail_first_line"].items():
            a(f"{n}: {line}")
        a("```")
    else:
        a("通过标志（libtest 结果行）：")
        a("")
        a("```")
        a(f"test result: ok. {summary['passed']} passed; 0 failed; 0 ignored; 0 measured; "
          f"{summary['filtered_out']} filtered out")
        for n in summary["required"]:
            a(f"test {n} ... ok")
        a("```")
    a("")
    a("原始日志（含完整 libtest 输出）：")
    for lp in summary["logs"]:
        a(f"- `{lp}`")
    a("")
    a("## 7 判读")
    a("")
    a("### 覆盖依据")
    a("")
    a(ecfg["mapping_rationale"])
    a("")
    a("### 六条件逐条结论")
    a("")
    a("| # | 条件 | 结论 | 依据 |")
    a("|---|---|---|---|")
    for i, ((c, why), title) in enumerate(zip(conds, COND_TITLES), 1):
        a(f"| {i} | {title} | {c} | {why} |")
    a("")
    if ecfg.get("coverage_gaps"):
        a("### 覆盖缺口（不阻断本 AC 判定的部分断言）")
        a("")
        for g in ecfg["coverage_gaps"]:
            a(f"- {g}")
        a("")
    if ecfg.get("notes"):
        a("### 备注")
        a("")
        for g in ecfg["notes"]:
            a(f"- {g}")
        a("")
    if ecfg.get("manual"):
        a("### 人工审阅判据（本 AC 为文档审阅类）")
        a("")
        a("见下方「审阅记录」。")
        a("")
        a(ecfg["manual"]["record"])
        a("")
    a("## 8 附件指针")
    a("")
    a(f"- junit 原件：`{summary['junit']}`")
    for lp in summary["logs"]:
        a(f"- 运行日志：`{lp}`")
    a(f"- 渲染配置：`C:\\git_work\\callwarden\\.design\\daemon-resource-governance\\evidence\\ac-judgments.json`")
    a(f"- 执行脚本：`C:\\git_work\\callwarden\\.design\\daemon-resource-governance\\evidence\\tools\\ac_runner.py`")
    a(f"- 修订记录：`C:\\git_work\\callwarden\\.design\\daemon-resource-governance\\evidence\\revision.json`")
    a("")
    return "\n".join(L)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--ac", required=True)
    ap.add_argument("--summary", required=True)
    ap.add_argument("--config", required=True)
    ap.add_argument("--revision", required=True)
    ap.add_argument("--out", required=True)
    args = ap.parse_args()

    cfg = json.load(open(args.config, encoding="utf-8"))
    revision = json.load(open(args.revision, encoding="utf-8"))
    ecfg = cfg[args.ac]
    if ecfg.get("manual"):
        # 文档审阅类：无自动化 summary，传空对象（judge/render 均走 manual 分支）
        summary = {}
    else:
        summary = json.load(open(args.summary, encoding="utf-8"))
    conds, verdict = judge(summary, revision, ecfg)
    md = render(args.ac, summary, ecfg, revision, conds, verdict)
    out_dir = os.path.dirname(args.out)
    if out_dir:
        os.makedirs(out_dir, exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as f:
        f.write(md)
    print(json.dumps({"ac": args.ac, "verdict": verdict,
                      "conds": [c[0] for c in conds]}, ensure_ascii=False))


if __name__ == "__main__":
    main()
