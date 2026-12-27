#!/usr/bin/env python3
"""AC-B5a 验收取证：机器计算证据清单 SHA-256（自身 SHA 不写入自身）。"""
import hashlib
import json
from pathlib import Path

EV = Path(__file__).resolve().parent.parent
ROOT = EV.parents[1]  # canonical root containing evidence/

def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()

artifacts = {}
for p in sorted(EV.rglob("*")):
    if p.is_file() and p.name != "manifest.json":
        artifacts[p.relative_to(EV).as_posix()] = sha(p)

manifest = {
    "schema": "callwarden-tester-evidence-manifest/v1",
    "dispatch_id": "DSP-B5A-20261226-03",
    "task_id": "T-1798334273140-ce92b12e",
    "step_id": "S-1798334370817-0fefa4a8",
    "assignment_id": "A-81948801421bec7c426526b4",
    "role": "tester",
    "skill": "test-cw",
    "node": "B5a",
    "ac": "AC-B5a",
    "req": "REQ-02",
    "verdict": "PASS",
    "handoff_to": "主理人/Adjudicator（本棒不写治理状态）",
    "identity_card": {
        "Role": "tester（验收取证，独立只读）",
        "Task": "T-1798334273140-ce92b12e",
        "Step": "S-1798334370817-0fefa4a8",
        "Skill": "test-cw",
        "Allowed": "只读复用候选树与冻结证据；仅在独立证据目录写验收证据",
        "Forbidden": "改候选树、改测试、改生产代码、retry 刷绿、deselect、xfail、verdict、apply/close、合并、推送、部署、改共享数据、全量刷新",
        "Handoff": "验收结论交主理人/Adjudicator（本棒不写治理状态）",
    },
    "contract": {
        "source": ".design/p0-reconciliation-20261226/contracts.md#CT-02 B5a · AC-B5a",
        "clause_count": 5,
        "ac_map_line": 28,
        "symbol_anchor_line": 40,
        "task_map_line": 139,
        "task_contract_id": "TC-T-1798334273140-ce92b12e",
        "task_contract_revision": 1,
        "task_contract_hash": "sha256:ab8a734b62c106519a8b62a93aaaae34e10643e6be943d11e8b7609f2b14e52f",
    },
    "revisions": {
        "code_revision": "aaaa673e33e80383813d67f85badda0cc9864914",
        "run_revision": "aaaa673e33e80383813d67f85badda0cc9864914",
        "baseline": "020d8a49ca5f713ec5c204a9f9d7569d9194bd6c",
        "canonical_head": "73c29513b6997c79e41805945f3c398988536b7e",
        "candidate_branch": "candidate/b5a-t1798334273140-ce92b12e",
        "candidate_status_porcelain": "",
        "changed_files_vs_baseline": ["rust_ext/src/daemon/task_collab_lifecycle.rs"],
        "diff_sha256": "260d99c61cd74fa9d07e9f91e25493af49f617aeb91f8786c4ad171129c44425",
        "lines_before": 2512,
        "lines_after": 2550,
    },
    "environment": {
        "rustc": "1.96.0 (ac68faa20 2026-05-25)",
        "cargo": "1.96.0 (30a34a682 2026-05-25)",
        "tokenslim": "tokenslim.exe 0.6.0 (04176c96-dirty)",
        "python": "C:/Python314/python.exe 3.14.3",
        "CW_TEST_MODE": "1",
        "CARGO_NET_OFFLINE": "true",
        "home": "../b5a-ce92b12e-20261226-r1/tester-env/home",
        "cargo_home": "../b5a-ce92b12e-20261226-r1/tester-env/cargo-home",
        "cargo_target_dir": "../b5a-ce92b12e-20261226-r1/tester-target",
        "candidate_tree": "../b5a-ce92b12e-20261226-r1/callwarden",
        "shared_daemon_6374_touched": False,
        "candidate_tree_written": False,
        "test_binary_sha256": "2a0109508cd632ffc6d84431b3081af25e61892d934fb51dea98fc8c6b6195d2",
    },
    "commands": {
        "collection": {
            "command": "tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib test_task_handoff_stepless -- --list",
            "rc": 0,
            "log": "logs/01_collect_list_tokenslim.stdout.log",
            "collected_count": 2,
            "lib_total": 2937,
        },
        "contract_exact": {
            "command": "tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard -- --exact",
            "rc": 0,
            "log": "logs/02_contract_exact_tokenslim.stdout.log",
            "result": "1 passed; 0 failed; 0 ignored; 2936 filtered out",
            "junit": "junit/junit-AC-B5a-exact.xml",
        },
        "contract_filter": {
            "command": "tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib test_task_handoff_stepless",
            "rc": 0,
            "log": "logs/03_contract_filter_tokenslim.stdout.log",
            "result": "2 passed; 0 failed; 0 ignored; 2935 filtered out",
            "junit": "junit/junit-AC-B5a-filter.xml",
        },
        "supplementary_raw_libtest": {
            "reason": "tokenslim run 脱水 stdout；同版同一测试二进制原生输出用于 junit 与逐名完成表",
            "binary_sha256": "2a0109508cd632ffc6d84431b3081af25e61892d934fb51dea98fc8c6b6195d2",
            "logs": ["logs/05_raw_list.log", "logs/06_raw_exact.log", "logs/07_raw_filter.log"],
            "all_rc": 0,
        },
    },
    "required_tests": {
        "collected_count": 2,
        "executed_union_count": 2,
        "required_file": "nodeids/required.txt",
        "collected_file": "nodeids/collected.txt",
        "completion_table": "nodeids/completion_table.md",
        "difference": {"missing": [], "extra": [], "zero_hits": [], "failed": [], "ignored_or_skipped": []},
        "first_failure": None,
    },
    "six_conditions": {
        "1_revision_and_zero_drift": "PASS",
        "2_required_all_passed": "PASS",
        "3_zero_failures_and_collection_errors": "PASS",
        "4_zero_skipped_and_xfail_on_required": "PASS",
        "5_no_deselect_of_required": "PASS",
        "6_rc0_and_collected_equals_required": "PASS",
    },
    "clause_results": {
        "AC-B5a-1": "pass",
        "AC-B5a-2": "pass",
        "AC-B5a-3": "pass",
        "AC-B5a-4": "pass",
        "AC-B5a-5": "pass",
    },
    "frozen_evidence_readback": {
        "executor_manifest_sha256": "6bb601e5405235b4a4e2783ae20a7cd57473b83a4359ba4fe5250ed9843d58ad",
        "executor_artifacts_verified": "20/20",
        "reviewer_manifest_sha256": "00783f2cd7cbe918471906acea7fd3f5ba4978b3226f4d24ee90a8c55ed679f0",
        "reviewer_artifacts_verified": "18/18",
        "frozen_dirs_modified": False,
    },
    "reviewer_consistency": {
        "verdict_id": "V-9a0672fbe912b7f70e918d40",
        "handoff_event_id": "he-d315b132cbdb3345042c8a57",
        "lifecycle_status": "review",
        "workflow_status": "adjudication_pending",
        "action": "ADJUDICATE",
        "candidate_head_match": True,
        "executor_manifest_sha_match": True,
        "non_blocking_findings": ["F1 suggestion owner_route=planner", "F2 info owner_route=executor"],
    },
    "l0_l1_preflight": {
        "l0_read_write_shell": "available (write restricted to independent evidence directory)",
        "l1_channel": "MCP mcp__callwarden__task_status (read-only)",
        "governance_writes_performed": False,
    },
    "redaction": {
        "raw_lease_token_in_evidence": False,
        "raw_lease_token_in_command_line": False,
        "sanitized_receipt": "receipts/tester_receipt_sanitized.json",
    },
    "risks_and_drift": "无（Reviewer 非阻断 F1 建议另立补测卡；本卡禁改测试）",
    "artifacts_sha256": artifacts,
    "artifacts_count": len(artifacts),
    "manifest_self_sha256_note": "manifest 自身 SHA-256 由回传现场计算，不写入自身",
}

out = EV / "manifest.json"
out.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print("AC-B5a.md sha256:", sha(EV / "AC-B5a.md"))
print("manifest.json sha256:", sha(out))
print("artifacts_count:", len(artifacts))
