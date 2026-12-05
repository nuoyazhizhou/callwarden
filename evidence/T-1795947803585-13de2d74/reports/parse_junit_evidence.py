# -*- coding: utf-8 -*-
"""junit XML -> nodeid 完成表 + 统计（test-cw 证据第 4/5 段生成器）。

用法: py -3 parse_junit_evidence.py <junit.xml> [required...]

required 为可选的 nodeid 前缀/全名列表，输出时标注 required 集内的 outcome。
nodeid 形态与 pytest 一致: tests/<file>.py::<class>::<func> 或 tests/<file>.py::<func>
"""
import sys
import xml.etree.ElementTree as ET


def parse(path: str):
    root = ET.parse(path).getroot()
    suites = [root] if root.tag == "testsuite" else root.findall("testsuite")
    rows = []
    agg = {"tests": 0, "failures": 0, "errors": 0, "skipped": 0, "time": 0.0}
    for suite in suites:
        for k in ("tests", "failures", "errors", "skipped"):
            agg[k] += int(suite.get(k, 0))
        agg["time"] += float(suite.get("time", 0))
        for tc in suite.iter("testcase"):
            outcome = "passed"
            for ch in tc:
                if ch.tag == "failure":
                    outcome = "failed"
                elif ch.tag == "error":
                    outcome = "error"
                elif ch.tag == "skipped":
                    outcome = (
                        "xfail"
                        if (ch.get("type") or "").startswith("pytest.xfail")
                        else "skipped"
                    )
            cls = tc.get("classname", "")
            # pytest junit: classname 是模块点路径（tests.test_x ），还原为 nodeid
            mod_path = cls.replace(".", "/") + ".py" if cls else ""
            name = tc.get("name", "")
            # 参数化用例 name 含 [param]；直接拼 nodeid
            nodeid = f"{mod_path}::{name}" if mod_path else name
            rows.append((nodeid, outcome, tc.get("time", "")))
    return agg, rows


def main():
    path = sys.argv[1]
    required = sys.argv[2:]
    agg, rows = parse(path)
    print(f"# junit={path}")
    print(f"# testsuite attrs: tests={agg['tests']} failures={agg['failures']} "
          f"errors={agg['errors']} skipped={agg['skipped']} time={agg['time']:.3f}s")
    outcomes = {}
    for _, o, _t in rows:
        outcomes[o] = outcomes.get(o, 0) + 1
    print(f"# outcome counts: {outcomes}")
    print()
    print("| nodeid | outcome | required |")
    print("|---|---|---|")
    for nodeid, outcome, _t in rows:
        is_req = "Y" if any(nodeid == r or nodeid.startswith(r) for r in required) else ""
        print(f"| {nodeid} | {outcome} | {is_req} |")
    # required 校验
    if required:
        print()
        for r in required:
            matched = [(n, o) for n, o, _t in rows if n == r or n.startswith(r)]
            if not matched:
                print(f"# REQUIRED-MISSING: {r}")
            else:
                for n, o in matched:
                    flag = "OK" if o == "passed" else "VIOLATION"
                    print(f"# REQUIRED {flag}: {n} -> {o}")


if __name__ == "__main__":
    main()
