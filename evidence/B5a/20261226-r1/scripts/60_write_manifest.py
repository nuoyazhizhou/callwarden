"""Write B5a evidence manifest.json (frozen before task.report).

All hashes are computed live from files on disk. The manifest's own SHA-256 is
computed afterwards and submitted with task.report / task.handoff; post-report
receipts are written to receipts/ (append-only, not part of this frozen file).
"""

import hashlib
import json
import os
import subprocess
from pathlib import Path

EV = Path(r"C:/git_work/callwarden/evidence/B5a/20261226-r1")
CAND = Path(r"C:/Users/wanpi/cw-build/b5a-ce92b12e-20261226-r1/callwarden")
TARGET = Path(r"C:/Users/wanpi/cw-build/b5a-ce92b12e-20261226-r1/target")
BASELINE = "020d8a49ca5f713ec5c204a9f9d7569d9194bd6c"


def sha(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def rel_sha(rel: str) -> dict:
    p = EV / rel
    return {"path": rel, "sha256": sha(p) if p.is_file() else None, "size": p.stat().st_size if p.is_file() else None}


def git(*args):
    return subprocess.run(["git", *args], cwd=str(CAND), capture_output=True, text=True, encoding="utf-8").stdout.strip()


commit = git("rev-parse", "HEAD")
status_after = git("status", "--short")
diff_text = subprocess.run(
    ["git", "diff", f"{BASELINE}..HEAD", "--", "rust_ext/src/daemon/task_collab_lifecycle.rs"],
    cwd=str(CAND), capture_output=True,
).stdout
diff_sha = hashlib.sha256(diff_text).hexdigest()
diff_stat = git("diff", "--stat", f"{BASELINE}..HEAD", "--", "rust_ext/src/daemon/task_collab_lifecycle.rs")
changed_files = git("diff", "--name-only", f"{BASELINE}..HEAD").splitlines()
after_lines = len((CAND / "rust_ext/src/daemon/task_collab_lifecycle.rs").read_text(encoding="utf-8").splitlines())

claim = json.loads((EV / "claim_receipt_sanitized.json").read_text(encoding="utf-8"))
snap = json.loads((EV / "logs/50_snapshot_publish.json").read_text(encoding="utf-8"))
rt2 = json.loads((EV / "logs/40_daemon_roundtrip_results_r2.json").read_text(encoding="utf-8"))
zd = json.loads((EV / "logs/42_zerodrift_probe.json").read_text(encoding="utf-8"))

roundtrip_summary = []
for r in rt2["results"]:
    item = {"label": r["label"]}
    for k in (
        "expected_code", "actual_code", "rejected", "code_matches", "zero_db_delta",
        "zero_status_drift", "status_delta_fields", "db_digest_before", "db_digest_after",
        "replayed", "status", "event_id", "original_event_id", "same_event_id",
        "same_status", "zero_db_delta_on_replay", "ok", "remediation_step_id",
    ):
        if k in r:
            item[k] = r[k]
    roundtrip_summary.append(item)

zerodrift_summary = []
for p in zd["probes"]:
    zerodrift_summary.append({
        "label": p["label"],
        "code": p["code"],
        "db_identical": p["db_identical"],
        "db_digest_before": p["db_digest_before"],
        "db_digest_after": p["db_digest_after"],
        "status_drift_fields": p["status_drift_fields"],
        "aux_tables_captured": p["aux_tables_captured"],
        "task_events_before": p["before"]["task_events_count"],
        "task_events_after": p["after"]["task_events_count"],
        "task_steps_before": p["before"]["task_steps"],
        "task_steps_after": p["after"]["task_steps"],
        "task_assignments_rows_before": p["before"]["aux_tables"]["task_assignments"]["rows"],
        "task_assignments_rows_after": p["after"]["aux_tables"]["task_assignments"]["rows"],
    })

artifacts = [
    "scripts/holder.py",
    "scripts/40_daemon_roundtrip.py",
    "scripts/42_zerodrift_probe.py",
    "scripts/60_write_manifest.py",
    "claim_receipt_sanitized.json",
    "logs/10_baseline_collect_list.log",
    "logs/11_baseline_exact.log",
    "logs/12_baseline_filter.log",
    "logs/20_fixed_exact.log",
    "logs/21_fixed_filter.log",
    "logs/22_fixed_exact_raw.log",
    "logs/23_fixed_filter_raw.log",
    "logs/30_build_daemon_debug.log",
    "logs/40_daemon_roundtrip_results_r1_harness_volatile_fields.json",
    "logs/41_daemon_roundtrip_stdout_r1.log",
    "logs/40_daemon_roundtrip_results_r2.json",
    "logs/41_daemon_roundtrip_stdout_r2.log",
    "logs/42_zerodrift_probe.json",
    "logs/43_zerodrift_probe_stdout.log",
    "logs/50_snapshot_publish.json",
]
artifacts_sha = {a: sha(EV / a) for a in artifacts}

manifest = {
    "schema": "callwarden-evidence-manifest/v1",
    "dispatch_id": "DSP-B5A-20261226-01",
    "task_id": "T-1798334273140-ce92b12e",
    "step_id": "S-1798334370817-0fefa4a8",
    "assignment_id": "A-81948801421bec7c426526b4",
    "req": "REQ-02",
    "node": "B5a",
    "ac": "AC-B5a",
    "objective": "fix",
    "role": "executor",
    "runtime_role": "implementer",
    "identity": {
        "agent_id": "wb-exec-b5a-ce92b12e-r1",
        "agent_instance_id": "inst-wb-exec-b5a-ce92b12e-r1-20261226",
        "session_id": "sess-wb-exec-b5a-ce92b12e-r1-20261226",
        "model_id": "deepseek-v4.1-flash",
        "role": "executor",
    },
    "contract": {
        "task_contract_id": "TC-T-1798334273140-ce92b12e",
        "task_contract_revision": 1,
        "task_contract_hash": "sha256:ab8a734b62c106519a8b62a93aaaae34e10643e6be943d11e8b7609f2b14e52f",
        "role_contract_id": "rcl-T-1798334273140-ce92b12e-executor",
        "role_contract_revision_id": "rcr-T-1798334273140-ce92b12e-executor-r1",
        "role_contract_revision": 1,
        "role_contract_hash": "sha256:e37cbc2b6dd19a2c7017258b1dafcd26cda3b2d0c9778128bb70f301929a4d0f",
        "role_contract_prompt_template_id": "cw.aprime.executor.startup.v5",
        "role_contract_prompt_hash": "sha256:705520c23d40aafb3d509b167381291daba41b06377c26871c3938d3b24efbed",
        "skill_id": "cw-executor-senior-engineer",
        "skill_version": "1",
    },
    "workspace": {
        "workspace_id": 1,
        "workspace_instance_id": "4baea3ff12c2ea5c",
        "binding": "tb-T-1798334273140-ce92b12e-4baea3ff12c2ea5c",
        "canonical_root": "C:/git_work/callwarden",
        "candidate_tree": str(CAND),
        "candidate_branch": "candidate/b5a-t1798334273140-ce92b12e",
        "code_baseline": BASELINE,
        "candidate_commit": commit,
        "candidate_commit_parent": git("rev-parse", "HEAD~1"),
        "candidate_commit_message": git("log", "-1", "--pretty=%s"),
        "candidate_tree_status_after_commit": status_after or "(clean)",
        "changed_files_vs_baseline": changed_files,
        "canonical_status_note": "canonical 仓仅新增未跟踪证据目录 evidence/B5a/20261226-r1/；未向 canonical master 提交任何东西；台账记录留给主理人收尾",
    },
    "fix": {
        "file": "rust_ext/src/daemon/task_collab_lifecycle.rs",
        "symbol": "handle_task_handoff",
        "before_lines": 2512,
        "after_lines": after_lines,
        "delta_lines": after_lines - 2512,
        "diff_stat": diff_stat,
        "diff_sha256": diff_sha,
        "change_summary": (
            "adjudicator_accepted 事务内校验由单方向（仅 stepless 传非空 step_id 拒绝）扩为双向+真实性判定："
            "同一事务内以 COUNT(*) FROM task_steps 与 step_id 匹配——(0,None) 放行；(0,Some) 拒；"
            "(_,None) 拒（有步骤任务传 null）；(_,Some) 再查 task_steps 中是否存在该 (task_id,id)，不存在拒；"
            "三个拒绝分支统一 E_HANDOFF_STEP_REQUIRED，全部发生在任何账本/事件写入之前。"
            "同步更新 L1457-1460、L1469、L1498-1503、L1788-1796 陈旧注释（原称有步骤任务无需追加校验/stepless 才放行 null）。"
            "未改全局 null 处理、未改测试、未改其它 outcome 分支。"
        ),
        "split_plan": {
            "current_state": (
                "单文件 2550 行，impl TaskCollabStore 含 5 个方法：validate_report_snapshot_authority(25-137)、"
                "handle_task_report(138-827)、handle_task_remediation_create(828-1230)、"
                "handle_task_step_resolve(1231-1428)、handle_task_handoff(1429-2550)。"
                "规则 47 要求拆分；本卡按冻结合同显式豁免同卡拆分，仅记录方案供后续独立技术债卡。"
            ),
            "proposed_modules": [
                {"module": "task_collab_report.rs", "contents": "validate_report_snapshot_authority + handle_task_report（L25-827）"},
                {"module": "task_collab_remediation.rs", "contents": "handle_task_remediation_create（L828-1230）"},
                {"module": "task_collab_step_resolve.rs", "contents": "handle_task_step_resolve（L1231-1428）"},
                {"module": "task_collab_handoff.rs", "contents": (
                    "handle_task_handoff（L1429-2550）按职责再分段："
                    "a) envelope 解析/路由/角色 identity 校验；"
                    "b) executor_ready_for_review report provenance；"
                    "c) reviewer_pass verdict provenance；"
                    "d) adjudicator_accepted 步骤绑定校验（本轮 B5a 修改点）；"
                    "e) reviewer_blocked/adjudicator_returned remediation plan；"
                    "f) 重放识别、R2 钉扎、回执与 assignment 队列"
                )},
                {"module": "task_collab_shared.rs / task_collab_lease.rs", "contents": "错误码、identity/params 解析、dedup helper、lease/fencing 校验（已独立）"},
            ],
            "migration_order": [
                "1. 先迁 handoff 的 a/d/e 纯校验段（无写入，便于逐段对拍）；",
                "2. 再迁 b/c provenance 与 f 重放/钉扎/回执段；",
                "3. 依次迁 report / remediation / step_resolve；",
                "每批保持 pub 方法签名与 impl TaskCollabStore 入口不变（跨文件 impl 合法），附调用点与测试名映射，逐批同版回归；",
                "回滚：按批撤销提交，不跨批混合。",
            ],
        },
    },
    "isolation": {
        "cargo_target_dir": str(TARGET),
        "target_dir_exclusive": True,
        "stripped_env": [
            "CW_DAEMON_BIN", "CALLWARDEN_HOME", "CALLWARDEN_WORKSPACE",
            "CALLWARDEN_DAEMON_ENDPOINT", "CW_DAEMON_ENDPOINT",
        ],
        "rust_unit_tests_db": "tempfile per test (temp_db())；无共享 DB/registry/端点",
        "roundtrip_daemon": str(TARGET / "debug" / "cw-daemon.exe"),
        "roundtrip_daemon_sha256": rt2["daemon_sha256"],
        "roundtrip_data_root": "per-run tempfile.mkdtemp (userhome/.callwarden, task.db, registry.db, loopback 127.0.0.1:0)",
        "shared_daemon_used": False,
        "shared_data_modified": False,
        "cargo_registry_note": "依赖全部命中本机已缓存 --locked 依赖，无新增下载；未修改 Cargo.lock",
    },
    "toolchain": {
        "rustc": "1.96.0 (ac68faa20 2026-05-25)",
        "cargo": "1.96.0 (30a34a682 2026-05-25)",
        "tokenslim": "tokenslim.exe 0.6.0 (04176c96-dirty)",
        "python": "C:/Python314/python.exe 3.14.3",
    },
    "required_tests": {
        "collection": {
            "command": "tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib test_task_handoff_stepless -- --list",
            "rc": 0,
            "log": "logs/10_baseline_collect_list.log",
            "names": [
                "daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard",
                "daemon::task_collab::tests::governance::test_task_handoff_stepless_task_level_pass_and_blocked_arms",
            ],
            "count": 2,
            "libtest_tail": "2 tests, 0 benchmarks",
        },
        "baseline_pre_fix": {
            "exact": {
                "command": "tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard -- --exact",
                "rc": 101,
                "log": "logs/11_baseline_exact.log",
                "result": "0 passed; 1 failed; 0 ignored; 2936 filtered out",
                "failed": ["daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard"],
            },
            "filter": {
                "command": "tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib test_task_handoff_stepless",
                "rc": 101,
                "log": "logs/12_baseline_filter.log",
                "result": "1 passed; 1 failed; 0 ignored; 2935 filtered out",
                "passed": ["daemon::task_collab::tests::governance::test_task_handoff_stepless_task_level_pass_and_blocked_arms"],
                "failed": ["daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard"],
            },
        },
        "post_fix": {
            "exact": {
                "command": "tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard -- --exact",
                "rc": 0,
                "log": "logs/20_fixed_exact.log",
                "result": "1 passed; 0 failed; 0 ignored; 2936 filtered out",
                "raw_same_binary": "logs/22_fixed_exact_raw.log",
                "raw_result": "1 passed; 0 failed; 0 ignored",
                "names_ok": ["daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard"],
            },
            "filter": {
                "command": "tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib test_task_handoff_stepless",
                "rc": 0,
                "log": "logs/21_fixed_filter.log",
                "result": "2 passed; 0 failed; 0 ignored; 2935 filtered out",
                "raw_same_binary": "logs/23_fixed_filter_raw.log",
                "raw_result": "2 passed; 0 failed; 0 ignored",
                "names_ok": [
                    "daemon::task_collab::tests::governance::test_task_handoff_stepless_task_level_pass_and_blocked_arms",
                    "daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard",
                ],
            },
            "test_binary_sha256": "e219c85b6b0b2cbe12ff7fe9c6efe35e3b1e33783a20b27e0207ff786a0e1d0a",
        },
        "per_name_verification": {
            "collected_count": 2,
            "executed_names": 2,
            "missing": [],
            "zero_hits": [],
            "failed": [],
            "ignored_or_skipped": [],
            "verdict": "PASS（必测集合 2 项与 --list 收集逐名一致；两命令 rc=0；零漏跑/零跳过/零失败）",
        },
    },
    "first_failure": {
        "preserved": True,
        "stage": "baseline pre-fix",
        "command": "tokenslim run cargo test --locked --manifest-path rust_ext/Cargo.toml --lib daemon::task_collab::tests::governance::test_task_handoff_stepless_adjudicator_arms_and_step_guard -- --exact",
        "rc": 101,
        "log": "logs/11_baseline_exact.log",
        "panic": (
            "src\\daemon\\task_collab_tests_governance.rs:3275:10: called `Result::unwrap_err()` on an `Ok` value: "
            "Object {\"task_id\": \"T-STEPFUL-ADJ-REG\", \"status\": \"review\", \"event_id\": 20, "
            "\"request_id\": \"stepful-adj-null-step\", \"remediation_step_id\": null, \"replayed\": false, ...}"
        ),
        "diagnosis": "有步骤任务（task_steps 非空）adjudicator_accepted 传 step_id=null 被错误接受并写入事件（event_id=20）",
    },
    "negative_and_roundtrip": {
        "unit_test_negative_arms": (
            "测试文件未改（禁止改测试）。既有断言已覆盖：stepless accepted(null) 放行；stepless accepted 非空 step 拒 E_HANDOFF_STEP_REQUIRED；"
            "stepful accepted(null) 拒 E_HANDOFF_STEP_REQUIRED；stepful accepted(真实 step) 放行；"
            "stepful returned(null) 引用带 step verdict 报 E_REMEDIATION_VERDICT_STEP_MISMATCH；"
            "reviewer_pass stepful(null) 拒；stepless returned(null) 产出 fix_defect。"
        ),
        "real_daemon_roundtrip_r2": {
            "script": "scripts/40_daemon_roundtrip.py",
            "log": "logs/41_daemon_roundtrip_stdout_r2.log",
            "results": "logs/40_daemon_roundtrip_results_r2.json",
            "strict_ok": True,
            "summary": roundtrip_summary,
        },
        "roundtrip_r1_retained": {
            "note": (
                "首轮脚本自身比较缺陷（把 task.status 的 evaluated_at 挂钟字段算作状态漂移；重放未换外层 envelope id 命中 HTTP 层缓存而非账本重放），"
                "非产品缺陷；按证据不可覆盖原则保留原件，r2 修正比较后重跑。"
            ),
            "results": "logs/40_daemon_roundtrip_results_r1_harness_volatile_fields.json",
            "stdout": "logs/41_daemon_roundtrip_stdout_r1.log",
        },
        "zero_drift_probe": {
            "script": "scripts/42_zerodrift_probe.py",
            "results": "logs/42_zerodrift_probe.json",
            "log": "logs/43_zerodrift_probe_stdout.log",
            "summary": zerodrift_summary,
            "conclusion": (
                "拒绝路径：task_events 11→11（零新增事件）、task_assignments/task_leases 行逐字段一致（无分配完成）、"
                "task_steps 一致、task.status 去挂钟时间戳后零漂移；DB 快照摘要前后相同。"
            ),
        },
    },
    "governance": {
        "claim": {
            "receipt_file": "claim_receipt_sanitized.json",
            "register": claim["register"],
            "lease": claim["lease"],
            "claim_status": claim["claim"].get("status"),
            "claim_step_id": claim["claim"].get("step_id"),
            "claim_assignment_id": claim["claim"].get("assignment_id"),
            "claim_recovered": claim["claim"].get("claim_recovered"),
        },
        "snapshot": {
            "snapshot_id": snap.get("snapshot_id"),
            "generation": snap.get("generation"),
            "log": "logs/50_snapshot_publish.json",
        },
        "post_manifest_receipts": {
            "note": "report/handoff/release 脱敏回执在本清单冻结后写入 receipts/，不修改本清单（证据分版不可变）",
            "report": "receipts/51_report_receipt.json",
            "handoff": "receipts/61_handoff_receipt.json",
            "release": "receipts/71_release_receipt.json",
            "final_projection": "receipts/80_final_projection.json",
        },
    },
    "redaction": {
        "raw_lease_token_in_evidence": False,
        "raw_lease_token_in_argv_or_log": False,
        "token_custody": "holder 进程内存持有；report/handoff/release 均由该进程内调用，未落盘/未进命令行/未回显",
        "sanitized_fields": ["lease_id", "role", "fencing_counter", "acquired_at", "expires_at", "status"],
    },
    "artifacts_sha256": artifacts_sha,
    "manifest_self_sha256_note": "manifest 自身 SHA-256 在 report 前现场计算并作为 evidence_hash 提交；不写入自身",
}

out = EV / "manifest.json"
out.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print("MANIFEST_WRITTEN:", out)
print("MANIFEST_SHA256:", sha(out))
print("ARTIFACTS:", len(artifacts_sha))
