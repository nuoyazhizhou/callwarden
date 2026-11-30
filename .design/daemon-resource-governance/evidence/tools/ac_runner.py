#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""AC 验收执行器（callwarden daemon-resource-governance Phase 4 取证）

职责
  1. `list`  : 从 `cargo test -- --list` 抓取测试二进制里**真实存在的** nodeid，
               落盘为 nodeid 索引（nodeid 表不手写，全部由本脚本产出）。
  2. `run`   : 按 AC 的 suffix 锚点解析出完整 nodeid（必须唯一命中），
               以 `--exact` 精确选集执行，解析 libtest 输出生成 junit XML + summary JSON。
               支持一条 AC 混合 lib / bin 两个 target（suffix 前缀 `lib:` / `bin:`）。

设计约束
  - 选集必须精确：required = 解析出的 nodeid 全集；collected 必须等于 len(required)。
  - 若一次多 filter 调用的 collected != 该 target 的 required 数（libtest 过滤语义差异），
    自动降级为逐 nodeid 单独执行，并把降级事实写进 summary（selection 字段），
    **不因失败而降级/重跑**——只在选集数量不符时降级，失败照实记录。
  - 不重试失败用例。rc 原样记录（任一 target rc!=0 则整体 rc!=0）。

用法
  python ac_runner.py list --target lib|bin --out <file>
  python ac_runner.py run  --ac AC-RG-01-1 --rev <HEAD> \
      --suffix-lib foo::bar --suffix-bin baz \
      --index-lib <lib index> --index-bin <bin index> \
      --outdir <evidence dir> --logdir <evidence dir>/runs
"""
import argparse
import json
import os
import platform
import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

WT = os.environ.get("CW_WT_ROOT", r"C:\git_work\callwarden-wt-tester")
RUST_EXT = os.path.join(WT, "rust_ext")
TARGET_DIR = os.environ.get(
    "CARGO_TARGET_DIR_OVERRIDE", os.path.join(WT, ".cargo-target")
)

PKG = "callwarden-core"
BIN = "cw-daemon"


def cargo_cmd(target, filters, extra):
    cmd = ["cargo", "test", "-p", PKG]
    if target == "lib":
        cmd += ["--lib"]
    elif target == "bin":
        cmd += ["--bin", BIN]
    else:
        raise SystemExit("target must be lib|bin")
    cmd += list(filters)
    cmd += ["--"] + list(extra)
    return cmd


def env():
    e = dict(os.environ)
    e["CARGO_TARGET_DIR"] = TARGET_DIR
    e["CARGO_BUILD_JOBS"] = "2"
    e["RUST_BACKTRACE"] = "1"
    return e


TEST_LINE = re.compile(r"^test (.+?) \.\.\. (ok|FAILED|ignored|bench)\s*$")
RESULT_LINE = re.compile(
    r"^test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored; "
    r"(\d+) measured; (\d+) filtered out; finished in ([\d.]+)s"
)


def parse_libtest(text):
    """解析 libtest 文本输出 → 结构化结果。"""
    cases = {}
    order = []
    summary = None
    fail_blocks = {}
    cur = None
    buf = []
    for line in text.splitlines():
        m = TEST_LINE.match(line)
        if m:
            name, status = m.group(1), m.group(2)
            cases[name] = ("passed" if status == "ok"
                           else "failed" if status == "FAILED" else "skipped")
            order.append(name)
            continue
        fm = re.match(r"^---- (.+?) stdout ----$", line)
        if fm:
            if cur is not None:
                fail_blocks[cur] = "\n".join(buf)
            cur, buf = fm.group(1), []
            continue
        if line.startswith("failures:") and cur is not None:
            fail_blocks[cur] = "\n".join(buf)
            cur, buf = None, []
            continue
        if cur is not None:
            buf.append(line)
            continue
        rm = RESULT_LINE.match(line)
        if rm:
            summary = {
                "result": rm.group(1),
                "passed": int(rm.group(2)),
                "failed": int(rm.group(3)),
                "ignored": int(rm.group(4)),
                "measured": int(rm.group(5)),
                "filtered_out": int(rm.group(6)),
                "time": float(rm.group(7)),
            }
    if cur is not None:
        fail_blocks[cur] = "\n".join(buf)
    return {
        "cases": cases,
        "order": order,
        "summary": summary or {"result": "unknown", "passed": 0, "failed": 0,
                               "ignored": 0, "measured": 0, "filtered_out": 0,
                               "time": 0.0},
        "fail_blocks": fail_blocks,
        "collected": len(cases),
    }


def run_once(target, filters, log_path, extra=("--exact",)):
    cmd = cargo_cmd(target, filters, extra)
    t0 = time.time()
    p = subprocess.run(cmd, cwd=RUST_EXT, env=env(), capture_output=True, text=True)
    out = p.stdout + ("\n" + p.stderr if p.stderr else "")
    el = time.time() - t0
    with open(log_path, "w", encoding="utf-8") as f:
        f.write("$ " + " ".join(cmd) + "\n")
        f.write("# cwd: " + RUST_EXT + "\n")
        f.write("# CARGO_TARGET_DIR: " + TARGET_DIR + "\n")
        f.write("# CARGO_BUILD_JOBS: 2\n")
        f.write("# elapsed: %.1fs  rc=%d\n" % (el, p.returncode))
        f.write("#" + "-" * 70 + "\n")
        f.write(out)
    parsed = parse_libtest(out)
    parsed["rc"] = p.returncode
    parsed["elapsed"] = el
    parsed["cmd"] = " ".join(cmd)
    return parsed


def do_list(args):
    log = args.out + ".log"
    run_once(args.target, [], log, extra=("--list",))
    names = []
    for line in open(log, encoding="utf-8", errors="replace"):
        m = re.match(r"^(\S.*?): test$", line.rstrip("\n"))
        if m:
            names.append(m.group(1))
    names = sorted(set(names))
    with open(args.out, "w", encoding="utf-8") as f:
        f.write("\n".join(names) + ("\n" if names else ""))
    print(json.dumps({"target": args.target, "count": len(names), "out": args.out}))
    return 0


def resolve(index, suffix):
    hits = [n for n in index if n == suffix or n.endswith("::" + suffix)]
    if len(hits) == 1:
        return hits[0], None
    return None, hits


def run_target(target, required, slug, logdir):
    """单 target 执行；返回 (合并后的 cases/fail_blocks/summary, 命令, selection, 日志列表)"""
    lp = os.path.join(logdir, f"{slug}.{target}.log")
    p = run_once(target, required, lp)
    if p["collected"] == len(required):
        return (p["cases"], p["fail_blocks"], p["summary"], p["rc"], p["elapsed"],
                p["cmd"], "multi_filter_exact", [lp])
    # 选集数量不符 → 逐 nodeid 单独执行（选集机制降级，非失败重跑）
    cases, fail, logs, tot, rc = {}, {}, [lp], 0.0, 0
    for nid in required:
        q = run_once(target, [nid],
                     os.path.join(logdir, f"{slug}.{target}.{nid.replace('::', '_')}.log"))
        cases.update(q["cases"])
        fail.update(q["fail_blocks"])
        logs.append(os.path.join(logdir, f"{slug}.{target}.{nid.replace('::', '_')}.log"))
        tot += q["elapsed"]
        rc = rc or q["rc"]
    summ = {
        "result": "ok" if all(v == "passed" for v in cases.values()) else "FAILED",
        "passed": sum(1 for v in cases.values() if v == "passed"),
        "failed": sum(1 for v in cases.values() if v == "failed"),
        "ignored": sum(1 for v in cases.values() if v == "skipped"),
        "measured": 0, "filtered_out": 0, "time": round(tot, 3),
    }
    cmds = " ; ".join(["cargo test -p %s %s %s -- --exact" %
                       (PKG, "--lib" if target == "lib" else "--bin " + BIN, n)
                       for n in required])
    return cases, fail, summ, rc, tot, cmds, "per_nodeid_exact", logs


def do_run(args):
    idx = {}
    for t, path in (("lib", args.index_lib), ("bin", args.index_bin)):
        idx[t] = [l.strip() for l in open(path, encoding="utf-8") if l.strip()]

    groups = {"lib": [], "bin": []}
    problems = []
    for t, suffix_list in (("lib", args.suffix_lib or []), ("bin", args.suffix_bin or [])):
        for s in suffix_list:
            nid, hits = resolve(idx[t], s)
            if nid is None:
                problems.append({"target": t, "suffix": s, "hits": hits})
            elif nid not in groups[t]:
                groups[t].append(nid)
    if problems:
        print(json.dumps({"error": "suffix_resolution_failed", "problems": problems},
                         ensure_ascii=False, indent=2))
        return 2

    os.makedirs(args.logdir, exist_ok=True)
    os.makedirs(os.path.join(args.outdir, "junit"), exist_ok=True)
    slug = args.ac

    required, cases, fail_blocks, cmds, logs = [], {}, {}, [], []
    rc, elapsed, filtered_out = 0, 0.0, 0
    selections = []
    for t in ("lib", "bin"):
        if not groups[t]:
            continue
        c, f, s, r, e, cmd, sel, lg = run_target(t, groups[t], slug, args.logdir)
        required += groups[t]
        cases.update({f"{t}::{k}": v for k, v in c.items()})
        fail_blocks.update({f"{t}::{k}": v for k, v in f.items()})
        cmds.append(cmd)
        logs += lg
        rc = rc or r
        elapsed += e
        filtered_out += s["filtered_out"]
        selections.append(f"{t}:{sel}")

    passed = sum(1 for v in cases.values() if v == "passed")
    failed = sum(1 for v in cases.values() if v == "failed")
    skipped = sum(1 for v in cases.values() if v == "skipped")
    collected = len(cases)
    req_keyed = [f"{t}::{n}" for t in ("lib", "bin") for n in groups[t]]
    missing = [n for n in req_keyed if n not in cases]
    extra = [n for n in cases if n not in req_keyed]

    suite = ET.Element("testsuite", {
        "name": f"{PKG}::{args.ac}",
        "tests": str(len(req_keyed)),
        "failures": str(failed),
        "errors": "0",
        "skipped": str(skipped),
        "time": "%.3f" % elapsed,
    })
    props = ET.SubElement(suite, "properties")
    for k, v in (("ac", args.ac), ("run_revision", args.rev),
                 ("command", " ;; ".join(cmds)),
                 ("selection", ",".join(selections)),
                 ("collected", str(collected)), ("rc", str(rc))):
        ET.SubElement(props, "property", {"name": k, "value": str(v)})
    for key in req_keyed:
        status = cases.get(key, "missing")
        t, nid = key.split("::", 1)
        tc = ET.SubElement(suite, "testcase", {
            "classname": f"{PKG}.{t}", "name": nid,
            "time": "%.3f" % (elapsed / max(1, len(req_keyed))),
        })
        if status == "failed":
            f = ET.SubElement(tc, "failure", {"message": "test failed", "type": "assertion"})
            f.text = fail_blocks.get(key, "(no captured output)")
        elif status == "skipped":
            ET.SubElement(tc, "skipped")
        elif status == "missing":
            e = ET.SubElement(tc, "error", {"message": "required nodeid not collected",
                                            "type": "collection_error"})
            e.text = nid
    junit_path = os.path.join(args.outdir, "junit", slug + ".xml")
    ET.ElementTree(suite).write(junit_path, encoding="utf-8", xml_declaration=True)

    def ver(x):
        return subprocess.run(x, capture_output=True, text=True).stdout.strip()

    summary = {
        "ac": args.ac,
        "targets": [t for t in ("lib", "bin") if groups[t]],
        "run_revision": args.rev,
        "command": " ;; ".join(cmds),
        "selection": ",".join(selections),
        "rc": rc,
        "collected": collected,
        "required_count": len(req_keyed),
        "passed": passed,
        "failed": failed,
        "skipped": skipped,
        "deselected": [],
        "filtered_out": filtered_out,
        "elapsed_secs": round(elapsed, 1),
        "required": req_keyed,
        "status": {n: cases.get(n, "missing") for n in req_keyed},
        "missing": missing,
        "extra_collected": extra,
        "fail_first_line": {
            n: ((fail_blocks.get(n, "").strip().splitlines() or ["(none)"])[0])
            for n in req_keyed if cases.get(n) == "failed"
        },
        "junit": junit_path,
        "logs": logs,
        "env": {
            "os": platform.platform(),
            "python": platform.python_version(),
            "cargo": ver(["cargo", "--version"]),
            "rustc": ver(["rustc", "--version"]),
        },
    }
    with open(os.path.join(args.logdir, slug + ".summary.json"), "w",
              encoding="utf-8") as f:
        json.dump(summary, f, ensure_ascii=False, indent=2)
    print(json.dumps({k: summary[k] for k in
                      ("ac", "targets", "rc", "collected", "required_count",
                       "passed", "failed", "skipped", "selection")}, ensure_ascii=False))
    return 0 if (rc == 0 and collected == len(req_keyed) and not missing) else 1


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="mode", required=True)

    pl = sub.add_parser("list")
    pl.add_argument("--target", required=True)
    pl.add_argument("--out", required=True)
    pl.set_defaults(func=do_list)

    pr = sub.add_parser("run")
    pr.add_argument("--ac", required=True)
    pr.add_argument("--suffix-lib", action="append")
    pr.add_argument("--suffix-bin", action="append")
    pr.add_argument("--index-lib", required=True)
    pr.add_argument("--index-bin", required=True)
    pr.add_argument("--rev", required=True)
    pr.add_argument("--outdir", required=True)
    pr.add_argument("--logdir", required=True)
    pr.set_defaults(func=do_run)

    a = ap.parse_args()
    sys.exit(a.func(a))


if __name__ == "__main__":
    main()
