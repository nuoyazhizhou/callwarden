"""OBS-001: parse frozen JUnit XML into node-level completion evidence.

Read-only against the reports; writes only markdown/json into this evidence dir.
"""
from __future__ import annotations

import json
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent

EXPECTED = {
    "junit-governance.xml": {
        "label": "冻结治理文档测试",
        "count": 69,
        "prefixes": (
            "tests.test_p3c_governance_docs",
            "tests.test_role_prompt_skill",
        ),
    },
    "junit-smoke.xml": {
        "label": "冻结冒烟集 (smoke.txt r2, 6 files)",
        "count": 167,
        "prefixes": (
            "tests.test_abi_contract",
            "tests.test_i18n_key_existence",
            "tests.test_i18n_placeholder_consistency",
            "tests.test_cli_reference_sections",
            "tests.test_external_import_scope",
            "tests.convergence.test_db_retire_prod_purity",
        ),
    },
}

summary = {}
for xml_name, spec in EXPECTED.items():
    root = ET.parse(HERE / xml_name).getroot()
    suites = [root] if root.tag == "testsuite" else list(root.iter("testsuite"))
    rows = []
    for suite in suites:
        for case in suite.iter("testcase"):
            cls = case.get("classname", "")
            name = case.get("name", "")
            outcome = "passed"
            for child in case:
                if child.tag in ("failure", "error", "skipped"):
                    outcome = child.tag
                    break
            rows.append((f"{cls}::{name}", outcome))

    lines = [
        f"# {spec['label']} · nodeid 完成表",
        "",
        f"来源：`{xml_name}`",
        "",
        "| nodeid | outcome |",
        "|---|---|",
    ]
    lines.extend(f"| `{nid}` | {outcome} |" for nid, outcome in rows)
    (HERE / xml_name.replace(".xml", "-nodeids.md")).write_text(
        "\n".join(lines) + "\n", encoding="utf-8"
    )

    outcomes = {o: sum(1 for _, x in rows if x == o) for o in ("passed", "failed", "error", "skipped")}
    bad = [nid for nid, o in rows if o != "passed"]
    wrong_prefix = [nid for nid, _ in rows if not nid.startswith(spec["prefixes"])]
    ok = len(rows) == spec["count"] and not bad and not wrong_prefix
    summary[xml_name] = {
        "label": spec["label"],
        "expected_count": spec["count"],
        "actual_count": len(rows),
        "outcomes": outcomes,
        "unexpected_prefix": wrong_prefix,
        "non_passed": bad,
        "ok": ok,
    }

(HERE / "junit-summary.json").write_text(
    json.dumps(summary, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
)
for name, data in summary.items():
    print(f"{name}: {data['outcomes']} expected={data['expected_count']} ok={data['ok']}")
if not all(v["ok"] for v in summary.values()):
    raise SystemExit("JUNIT_GATE_FAIL")
