"""Phase 4 证据：junit XML → nodeid 完成表 + 统计（脚本生成，非手工编辑）。"""
import xml.etree.ElementTree as ET
import sys

for tag, path in [
    ("D1", "evidence/T-1795507699058-41d9fcbc/phase4-d1-junit.xml"),
    ("D2", "evidence/T-1795507699058-41d9fcbc/phase4-d2-junit.xml"),
    ("D3", "evidence/T-1795507699058-41d9fcbc/phase4-d3-junit.xml"),
]:
    tree = ET.parse(path)
    root = tree.getroot()
    suite = root.find("testsuite")
    stats = {
        "tests": int(suite.get("tests", 0)),
        "failures": int(suite.get("failures", 0)),
        "errors": int(suite.get("errors", 0)),
        "skipped": int(suite.get("skipped", 0)),
        "time": suite.get("time", ""),
    }
    print(f"=== {tag} ({path}) ===")
    print(f"stats: {stats}")
    for tc in suite.findall("testcase"):
        classname = tc.get("classname", "")
        name = tc.get("name", "")
        status = "passed"
        if tc.find("failure") is not None:
            status = "FAILED"
        elif tc.find("error") is not None:
            status = "ERROR"
        elif tc.find("skipped") is not None:
            status = "SKIPPED"
        print(f"  nodeid: {classname}::{name} -> {status}")
    print()
