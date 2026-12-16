#!/usr/bin/env python3
"""解析 Rust libtest 输出日志，生成 nodeid 完成表与统计（脚本生成，绝不手写）。

用法: python parse_libtest.py <log_path> <batch_label> <out_md> <out_json>
"""
import json
import re
import sys

TEST_LINE = re.compile(r"^test (\S+) \.\.\. (\S+)")
RESULT_LINE = re.compile(
    r"^test result: (\S+)\. (\d+) passed; (\d+) failed; (\d+) ignored; "
    r"(\d+) measured; (\d+) filtered out; finished in ([\d.]+)s"
)


def parse_log(path):
    tests = []
    result = None
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            m = TEST_LINE.match(line)
            if m:
                tests.append({"nodeid": m.group(1), "status": m.group(2)})
                continue
            m = RESULT_LINE.match(line)
            if m:
                result = {
                    "summary": m.group(1),
                    "passed": int(m.group(2)),
                    "failed": int(m.group(3)),
                    "ignored": int(m.group(4)),
                    "measured": int(m.group(5)),
                    "filtered_out": int(m.group(6)),
                    "finished_s": float(m.group(7)),
                }
    return tests, result


def main():
    log_path, batch_label, out_md, out_json = sys.argv[1:5]
    tests, result = parse_log(log_path)
    if result is None:
        print("ERROR: no 'test result:' line found")
        sys.exit(2)

    counts = {}
    for t in tests:
        counts[t["status"]] = counts.get(t["status"], 0) + 1

    # 与 libtest 汇总行交叉校验
    cross_check = {
        "parsed_rows": len(tests),
        "parsed_passed": counts.get("ok", 0),
        "parsed_failed": counts.get("FAILED", 0),
        "parsed_ignored": counts.get("ignored", 0),
        "summary_passed": result["passed"],
        "summary_failed": result["failed"],
        "summary_ignored": result["ignored"],
        "cross_check_ok": (
            len(tests) == result["passed"] + result["failed"] + result["ignored"]
            and counts.get("ok", 0) == result["passed"]
            and counts.get("FAILED", 0) == result["failed"]
            and counts.get("ignored", 0) == result["ignored"]
        ),
    }

    with open(out_md, "w", encoding="utf-8") as f:
        f.write(f"# nodeid 完成表 — {batch_label}\n\n")
        f.write(f"来源日志: `{log_path}`\n\n")
        f.write(f"| # | nodeid | status |\n|---|---|---|\n")
        for i, t in enumerate(tests, 1):
            f.write(f"| {i} | `{t['nodeid']}` | {t['status']} |\n")
        f.write(
            f"\n共 {len(tests)} 行；交叉校验: "
            f"{'PASS' if cross_check['cross_check_ok'] else 'FAIL'}\n"
        )

    payload = {
        "batch": batch_label,
        "log": log_path,
        "libtest_result": result,
        "cross_check": cross_check,
        "tests": tests,
    }
    with open(out_json, "w", encoding="utf-8") as f:
        json.dump(payload, f, ensure_ascii=False, indent=1)

    print(
        f"[{batch_label}] rows={len(tests)} passed={result['passed']} "
        f"failed={result['failed']} ignored={result['ignored']} "
        f"filtered_out={result['filtered_out']} "
        f"cross_check={'OK' if cross_check['cross_check_ok'] else 'MISMATCH'}"
    )


if __name__ == "__main__":
    main()
