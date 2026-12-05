"""按 payloads/*.json 逐个建单（一次一个），幂等：建单前按标题查 cw task list，已存在则复用。

用法: python _create.py epic | python _create.py <no> [--parent-id T-...]
成功后把 {编号 -> task_id -> 标题 -> step 数} 追加到 task-map.md。任一失败立即退出，不重试。
"""
import json
import os
import re
import subprocess
import sys

REPO = r"C:\git_work\callwarden"
HERE = os.path.dirname(os.path.abspath(__file__))
CW = r"C:\Users\wanpi\AppData\Roaming\Python\Python314\Scripts\cw"
WS_ID, WS_INST = "1", "4baea3ff12c2ea5c"
MAP = os.path.join(HERE, "task-map.md")
ENV = dict(os.environ, PYTHONIOENCODING="utf-8")


def run(args, timeout=180):
    p = subprocess.run([CW] + args, capture_output=True, text=True, encoding="utf-8",
                       errors="replace", timeout=timeout, cwd=REPO, env=ENV)
    return p.returncode, (p.stdout or ""), (p.stderr or "")


def find_existing(title):
    rc, out, err = run(["task", "list", "--flat", "--limit", "2000"])
    if rc != 0:
        print(out, err); sys.exit(f"task list 失败 rc={rc}")
    for ln in out.splitlines():
        if title in ln:
            m = re.search(r"(T-\d+-[0-9a-f]+)", ln)
            if m:
                return m.group(1)
    return None


def map_ids():
    ids = {}
    if os.path.exists(MAP):
        for ln in open(MAP, encoding="utf-8"):
            m = re.match(r"\|\s*(EPIC|\d+)\s*\|\s*(T-[\w-]+)\s*\|", ln)
            if m:
                ids[m.group(1)] = m.group(2)
    return ids


def append_map(key, tid, title, nsteps, parent):
    new = not os.path.exists(MAP)
    with open(MAP, "a", encoding="utf-8") as f:
        if new:
            f.write("# architecture-adr-convergence task-map\n\n依据 HEAD 见建单时 git rev-parse；映射由 _create.py 追加。blocked-by 为文字约定，daemon 不强制。\n\n"
                    "| tasks.md 编号 | task_id | 标题 | step 数 | parent |\n|---|---|---|---|---|\n")
        f.write(f"| {key} | {tid} | {title} | {nsteps} | {parent} |\n")


def main():
    key = sys.argv[1]
    fn = "epic.json" if key == "epic" else f"task-{int(key):02d}.json"
    d = json.load(open(os.path.join(HERE, "payloads", fn), encoding="utf-8"))
    mk = "EPIC" if key == "epic" else str(int(key))
    ids = map_ids()
    if mk in ids:
        print("已在 task-map 中：", ids[mk]); return 0
    ex = find_existing(d["title"])
    if ex:
        print("daemon 中已存在同名任务，复用：", ex)
        append_map(mk, ex, d["title"], len(d["steps"]), "-" if mk == "EPIC" else ids.get("EPIC", "?"))
        return 0
    args = ["task", "create", "--workspace-id", WS_ID, "--workspace-instance-id", WS_INST,
            "--title", d["title"], "--desc", d["desc"], "--steps", json.dumps(d["steps"], ensure_ascii=False)]
    parent = "-"
    if mk != "EPIC":
        parent = ids.get("EPIC")
        if not parent:
            sys.exit("task-map 中无 EPIC id")
        # daemon 要求 parent 绑定时显式 identity_policy；取与 Epic 回执 declared 一致的 legacy_identity_v1
        args += ["--parent-id", parent, "--identity-policy", "legacy_identity_v1"]
    rc, out, err = run(args)
    sys.stdout.write(out); sys.stderr.write(err)
    if rc != 0:
        return rc
    m = re.search(r"(T-\d+-[0-9a-f]+)", out)
    if not m:
        sys.exit("建单返回码 0 但未解析到 task_id，停止；请人工核对 task list")
    append_map(mk, m.group(1), d["title"], len(d["steps"]), parent)
    print("OK", m.group(1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
