"""解析 tasks.md 生成 Epic + 24 个顶层任务的建单 payload，并做本地校验（不调用 cw）。

用法: python gen_payloads.py            # 生成 payloads/ 并输出校验报告
tasks.md 为唯一事实源；本脚本不手抄任何子任务内容。
"""
import json
import os
import re
import sys

REPO = r"C:\git_work\callwarden"
SPEC = os.path.join(REPO, ".kiro", "specs", "architecture-adr-convergence", "tasks.md")
HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "payloads")
EVID_DIR = ".design/architecture-adr-convergence/evidence"
HOTFIX = "T-1796049599272-3ba58568"

STAGE_OF = {}
for t in (1, 2): STAGE_OF[t] = 0
for t in (3, 4, 5, 6): STAGE_OF[t] = 1
for t in (7, 8, 9, 10, 11): STAGE_OF[t] = 2
for t in range(12, 19): STAGE_OF[t] = 3
for t in range(19, 23): STAGE_OF[t] = 4
for t in (23, 24): STAGE_OF[t] = 5

STAGE_DEP = {
    0: "无前置阶段（阶段 0 无写入，无需回滚）。",
    1: f"依赖止血任务 {HOTFIX} 已交付或同批交付（tasks.md 任务 3.1，对应 E_STAGE1_PREREQ_MISSING）；同时依赖阶段 0 检查点（任务 2）。",
    2: "依赖阶段 1 检查点（任务 6）通过。",
    3: "依赖阶段 2 检查点（任务 11）通过。",
    4: "依赖阶段 3 检查点（任务 18）通过。",
    5: "依赖阶段 3 检查点（任务 18）与阶段 0 诊断结论（任务 1.9 产出）；因 rust_ext/Cargo.toml 冲突，排在阶段 4 检查点（任务 22）之后。",
}

# tasks.md Overview/Notes 列出的共享文件串行链（文字约定，daemon 不强制）
SHARED_CHAINS = {
    "server/daemon_client.py": "3.5 → 4.5",
    "rust_ext/src/daemon/config.rs": "3.2 → 8.5 → 16.3",
    "cli/main.py": "1.3 → 17.2 → 20.5 → 19.5 → 20.6",
    "rust_ext/Cargo.toml": "19.2 → 19.3 → 19.4 → 20.7 → 23.4",
    "rust_ext/src/daemon/dispatch.rs": "仅 5.2（体量大，同批不得有其他任务修改）",
}

# 需要用户确认的节点
USER_GATES = {
    7: "7.4 迁移计划呈现与确认门：未经用户确认不得执行迁移（见任务 11 前置）。",
    11: "验收前置：用户已确认合并计划（任务 7.4）。该确认属业务授权，需用户决策时 Executor 用 outcome executor_blocked_to_user 升级，reason 写明缺口；技术问题不得升级用户。",
    18: "用户确认后才把 callwarden.db 移入 backups/（不删除）。该确认属敏感授权，需用户决策时 Executor 用 outcome executor_blocked_to_user 升级，reason 写明缺口。",
}

TOP_RE = re.compile(r"^- \[[ x]\] (\d+)\. (.+?)\s*$")
SUB_RE = re.compile(r"^  - \[[ x]\](\*?) (\d+\.\d+) (.+?)\s*$")
BUL_RE = re.compile(r"^( {2,6})- (?!\[)(.+?)\s*$")


def parse():
    tops, cur_top, cur_sub = [], None, None
    with open(SPEC, encoding="utf-8-sig") as f:
        for ln in f.read().splitlines():
            m = TOP_RE.match(ln)
            if m:
                cur_top = {"no": int(m.group(1)), "name": m.group(2), "bullets": [], "subs": []}
                tops.append(cur_top); cur_sub = None; continue
            m = SUB_RE.match(ln)
            if m and cur_top:
                cur_sub = {"id": m.group(2), "title": m.group(3), "optional": bool(m.group(1)), "bullets": []}
                cur_top["subs"].append(cur_sub); continue
            m = BUL_RE.match(ln)
            if m and cur_top:
                indent = len(m.group(1))
                if indent >= 4 and cur_sub is not None:
                    cur_sub["bullets"].append(m.group(2))
                elif indent == 2:
                    cur_top["bullets"].append(m.group(2))
            elif ln.startswith("## ") and cur_top and ln.strip() != "## Tasks":
                cur_sub = None
    return tops


def brace_expand(s):
    m = re.search(r"\{([^{}]*)\}", s)
    if not m:
        return [s]
    out = []
    for part in m.group(1).split(","):
        out += brace_expand(s[:m.start()] + part.strip() + s[m.end():])
    return out


PATH_EXT = (".py", ".rs", ".toml", ".ps1", ".md", ".json", ".txt")


def is_path(sp):
    return "/" in sp or sp.lower().endswith(PATH_EXT)


def extract_files(sub):
    files, symbol = [], ""
    for b in sub["bullets"]:
        if b.startswith("目标文件"):
            for sp in re.findall(r"`([^`]+)`", b):
                if is_path(sp):
                    for p in brace_expand(sp):
                        if p not in files:
                            files.append(p)
                elif not symbol and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", sp) and not sp.isupper() and not sp.startswith("_"):
                    symbol = sp
            break
    return files, symbol


def reqs_of(blocks):
    s = set()
    for b in blocks:
        for m in re.finditer(r"_Requirements:\s*([\d., ]+?)_", b):
            s.update(x.strip() for x in m.group(1).split(",") if x.strip())
        for m in re.finditer(r"Validates:\s*Requirements\s*([\d., ]+)", b):
            s.update(x.strip() for x in m.group(1).split(",") if x.strip())
    return s


def numkey(x):
    return tuple(int(p) for p in x.split("."))


def action_of(sub):
    t = sub["title"]
    if sub["optional"] or t.startswith("编写") or "集成测试夹具" in t:
        return "test"
    return "implement"


def step_of(sub):
    files, symbol = extract_files(sub)
    parts = []
    parts.append(("[可选] " if sub["optional"] else "") + f"tasks.md {sub['id']} {sub['title']}")
    deps = []
    for b in sub["bullets"]:
        if b.startswith("_Requirements"):
            continue
        parts.append(b)
        for m in re.finditer(r"(依赖|串行于)任务\s*([\d.、, 至和]+)", b):
            deps.append(f"{m.group(1)}任务 {m.group(2).strip()}")
    if deps:
        parts.append("blocked-by（文字约定，daemon 不强制，派工前由主理人核前序实际状态）：" + "；".join(deps))
    rq = sorted(reqs_of(sub["bullets"]), key=numkey)
    if rq:
        parts.append("Requirements: " + ", ".join(rq))
    props = re.findall(r"\*\*(Property \d+[:：][^*]+)\*\*", " ".join(sub["bullets"]))
    if props:
        parts.append("Properties: " + "；".join(p.strip() for p in props))
    return {
        "action": action_of(sub),
        "target_file": ",".join(files),
        "target_symbol": symbol,
        "check_items": "\n".join(parts),
    }, files, rq, "\n".join(deps)


def build(tops):
    payloads = []
    for t in tops:
        stage = STAGE_OF[t["no"]]
        is_ckpt = "检查点" in t["name"]
        title = f"[ADR-S{stage}] {t['name']}"
        steps, files_all, rq_all, cross = [], [], set(), set()
        step_ids = []
        if t["subs"]:
            for s in t["subs"]:
                st, files, rq, deps = step_of(s)
                steps.append(st); step_ids.append(s["id"])
                for f in files:
                    if f not in files_all: files_all.append(f)
                rq_all.update(rq)
                for m in re.finditer(r"任务\s*(\d+)\.\d+", deps):
                    if int(m.group(1)) != t["no"]: cross.add(m.group(1))
                for m in re.finditer(r"[、, 至和]\s*(\d+)\.\d+", deps):
                    if int(m.group(1)) != t["no"]: cross.add(m.group(1))
        else:
            rq_all.update(reqs_of(t["bullets"]))
            ev = f"{EVID_DIR}/stage{stage}-checkpoint-task{t['no']}.md"
            body = [b for b in t["bullets"] if not b.startswith("_Requirements")]
            steps.append({
                "action": "audit",
                "target_file": ev,
                "target_symbol": "",
                "check_items": "\n".join([f"tasks.md {t['no']} {t['name']}（检查点；证据落 {ev}，不改 .kiro/specs）"] + body +
                                         ["Requirements: " + ", ".join(sorted(rq_all, key=numkey))]),
            })
            step_ids.append(str(t["no"]))
            files_all.append(ev)
        rq_sorted = sorted(rq_all, key=numkey)
        shared = []
        for sf, chain in SHARED_CHAINS.items():
            if any(sf == f or f.startswith(sf) for f in files_all):
                shared.append(f"{sf}：{chain}")
        head = f"REQ-ADR-{','.join(rq_sorted)} | spec=architecture-adr-convergence | task={t['no']}"
        lines = [head,
                 f"【来源】Kiro spec architecture-adr-convergence，tasks.md 顶层任务 {t['no']}：{t['name']}（design §8.1 阶段 {stage}）。",
                 f"【阶段与依赖】阶段 {stage}。{STAGE_DEP[stage]}"]
        if cross:
            lines.append("【跨任务依赖（文字约定，daemon 不强制）】" + "、".join(f"任务 {c}" for c in sorted(cross, key=int)))
        if shared:
            lines.append("【共享文件串行次序】" + "；".join(shared) + "。Executor 在 target_file 相交时必须先核前序步骤已完成。")
        lines.append(f"【allowed paths】{', '.join(files_all)}")
        lines.append("【excluded】.kiro/specs/** 下任何文件（requirements/design/tasks.md 只读）；不得 git add . / -A；不得 git stash；不得吸入无关 dirty/untracked 文件（逐路径白名单 capture）。")
        if is_ckpt:
            lines.append("【检查点验收要点（取自 tasks.md）】\n" + "\n".join("- " + b for b in t["bullets"] if not b.startswith("_Requirements")))
            lines.append("【证据】检查点步骤产出验收记录与回滚演练记录，落 " + EVID_DIR + "/；关联任务各 step 的 commit/测试日志逐条引用。")
        else:
            lines.append("【验收与证据】各 step 的 check_items 为验收依据（含 Requirements/Property 引用）；Rust 用例 cargo test 指定测试名，Python 用例 pytest 指定文件；测试日志与 commit hash 随 task.report 上报。可选测试步骤（标 [可选]）为 tasks.md 带 * 的子任务，建为 step 但不阻塞核心实现。")
        if t["no"] in USER_GATES:
            lines.append("【用户确认节点】" + USER_GATES[t["no"]])
        lines.append("【回滚条件】按 tasks.md 对应检查点的回滚方式：" + (
            "阶段 0 无写入，无需回滚。" if stage == 0 else
            "阶段 1 逐个关闭变更开关并用 CW_DAEMON_AUTHORITY_ID pin 保持客户端连续性。" if stage == 1 else
            "阶段 2 在 24 小时回滚窗口内经 export/import_governance_delta 回切旧配置；旧库只读、不写。" if stage == 2 else
            "阶段 3 把图谱配置指回旧库（只读）；graph.db 可删除重建；callwarden.db 不删除。" if stage == 3 else
            "阶段 4 按提交逐项回退（autobins、cw.exe 部署清理）。" if stage == 4 else
            "阶段 5 不涉及生产数据，无需回滚。"))
        if len(steps) > 5:
            lines.append(f"【复杂度预检】本任务含 {len(steps)} 个 step，属同一 ownership 线程内的有序 steps，不是并行子任务。Executor 若发现需拆分，改代码前按规则走重规划请求（pre-cutover 登记内部治理缺口交 Planner），不得自行拆 child。")
        lines.append("【步骤编号】" + ", ".join(step_ids) + "（step 顺序与 tasks.md 一致）")
        payloads.append({"no": t["no"], "title": title, "desc": "\n".join(lines), "steps": steps,
                         "step_ids": step_ids, "checkpoint": is_ckpt})
    return payloads


def epic(payloads):
    allreq = set()
    for p in payloads:
        m = re.match(r"REQ-ADR-([^ ]*)", p["desc"])
        allreq.update(x for x in m.group(1).split(",") if x)
    rows = "\n".join(f"- 任务 {p['no']}：{p['title']}（{len(p['steps'])} step）" for p in payloads)
    desc = "\n".join([
        f"REQ-ADR-{','.join(sorted(allreq, key=numkey))} | spec=architecture-adr-convergence | task=EPIC",
        "【来源】Kiro spec architecture-adr-convergence（requirements/design/tasks.md 只读事实源）。本 Epic 是实施编排父任务，24 个顶层任务为其子任务；tasks.md 的 110 个子任务作为各顶层任务内的 steps，6 个检查点任务各含 1 个 audit step。",
        "【阶段依赖】" + " ".join(f"阶段{k}：{v}" for k, v in STAGE_DEP.items()),
        "【子任务清单】\n" + rows,
        "【治理】Epic 只做编排与总核对，不承载实现。关闭前须全部 24 个子任务 closed（AGENTS.md 规则 7）。映射见 .design/architecture-adr-convergence/task-map.md。Epic 唯一 step 为 audit：全部子任务关闭后核对步骤总数与证据，不在子任务完成前领取。",
        "【excluded】.kiro/specs/** 只读；不得 git add . / -A / stash。",
    ])
    return {"no": 0, "title": "[EPIC] architecture-adr-convergence 架构 ADR 收敛（阶段 0–5）", "desc": desc,
            "steps": [{"action": "audit", "target_file": ".design/architecture-adr-convergence/task-map.md", "target_symbol": "",
                       "check_items": "Epic 收口核对（blocked-by：24 个子任务全部 closed，文字约定）：逐个核对子任务 closed 与各自步骤 done/skipped，step 总数与 task-map.md 一致，无重复标题；不改任何子任务产物。"}],
            "step_ids": ["epic"], "checkpoint": False}


def validate(ps, ep):
    rep, ok = [], True
    def chk(c, msg):
        nonlocal ok
        rep.append(("PASS " if c else "FAIL ") + msg)
        ok = ok and c
    tops = ps
    chk(len(tops) == 24, f"顶层任务数 = {len(tops)}（期望 24）")
    sub_steps = sum(len(p["steps"]) for p in tops if not p["checkpoint"])
    ck_steps = sum(len(p["steps"]) for p in tops if p["checkpoint"])
    rep.append(f"INFO 子任务 step = {sub_steps}，检查点 step = {ck_steps}，合计 {sub_steps + ck_steps}（用户口径 112；tasks.md 实测 110 子任务 + 6 检查点）")
    chk(sub_steps == 110, f"tasks.md 子任务 step = {sub_steps}（期望 110，与文件实测一致）")
    chk(len(tops[0]["steps"]) == 14, f"任务 1 step = {len(tops[0]['steps'])}（期望 14）")
    titles = [p["title"] for p in tops] + [ep["title"]]
    chk(len(set(titles)) == len(titles), "标题无重复")
    for p in tops + [ep]:
        n = p["no"]
        chk(p["desc"].splitlines()[0].startswith("REQ-"), f"任务 {n} 描述首行 REQ-")
        json.dumps(p["steps"], ensure_ascii=False)
        for i, s in enumerate(p["steps"]):
            bad = []
            if not isinstance(s["check_items"], str) or not s["check_items"]: bad.append("check_items")
            if s["action"] not in ("implement", "fix", "test", "audit"): bad.append("action")
            if not s["target_file"] or "+" in s["target_file"]: bad.append("target_file")
            if bad:
                chk(False, f"任务 {n} step#{i} 非法字段 {bad}")
        arglen = len(p["title"]) + len(p["desc"]) + len(json.dumps(p["steps"], ensure_ascii=False)) * 1
        if arglen > 28000:
            chk(False, f"任务 {n} 命令行参数 {arglen} 字符，接近 Windows 32k 上限")
    rep.append("INFO 最大参数长度 = %d" % max(len(p["desc"]) + len(json.dumps(p["steps"], ensure_ascii=False)) for p in tops))
    return ok, rep


def main():
    os.makedirs(OUT, exist_ok=True)
    tops = parse()
    ps = build(tops)
    ep = epic(ps)
    for p in [ep] + ps:
        name = "epic.json" if p["no"] == 0 else f"task-{p['no']:02d}.json"
        with open(os.path.join(OUT, name), "w", encoding="utf-8") as f:
            json.dump({"no": p["no"], "title": p["title"], "desc": p["desc"], "steps": p["steps"], "step_ids": p["step_ids"]},
                      f, ensure_ascii=False, indent=2)
    ok, rep = validate(ps, ep)
    text = "\n".join(rep) + "\n" + ("VALIDATION OK" if ok else "VALIDATION FAILED") + "\n"
    with open(os.path.join(HERE, "validation-report.txt"), "w", encoding="utf-8") as f:
        f.write(text)
    sys.stdout.write(text)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
