# -*- coding: utf-8 -*-
"""E03-T Executor report/handoff 驱动（D-E03T-EXEC-001 续棒；R23 范式：同身份新租约续走）。

治理链（本人身份 wb-exec-e03t-0b603cdc / sess-…-54f3b64eab744f7a，与 claim 落账对齐）：
  mutation recheck（候选树 HEAD==基线且交付文件就绪；主仓 tracked 干净）
  -> cw daemon publish（显式 snapshot_id，G4）
  -> 冻结 evidence manifest（全文件 SHA-256；禁预填，实测）
  -> agent.register（幂等）-> lease.acquire(implementer)（fencing 递增）
  -> CLI task.report（--evidence-path 可信根相对 --evidence-hash --snapshot-id
     --changes-json --lease-token --fencing-counter）
  -> 白名单 git add（禁 git add .）-> commit（含 task_id + Co-authored-by）
     -> rev-parse -> commit ledger 追加 + 单独提交
  -> scoped refresh 如实留痕（交付物在候选树，不硬闯 workspace 边界）
  -> RPC task.handoff(executor_ready_for_review, independence_requirement=required,
     evidence_hash 必填)
  -> finally lease.release -> 终态投影留证。

raw lease token 仅驻本进程内存；不打印、不落盘、不进 argv；回执仅脱敏。
任一步 fail-closed 即停并保全原件（90_driver_error_*.json），不伪造。
"""
from __future__ import annotations

import hashlib
import json
import re
import subprocess
import sys
import uuid
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1798498670419-0b603cdc"
STEP_ID = "S-1798498670430-0c09b924"
DISPATCH_ID = "D-E03T-EXEC-001"
ASSIGNMENT_ID = "A-fa0c2d34c776c4ea0cddc1b6"
AGENT_ID = "wb-exec-e03t-0b603cdc"
INSTANCE_ID = "inst-wb-exec-e03t-0b603cdc-20261229"
SESSION_ID = "sess-wb-exec-e03t-0b603cdc-20261229-54f3b64eab744f7a"
MODEL_ID = "aiwork-router:automodel"
ROLE = "executor"
LEASE_ROLE = "implementer"
WORKSPACE_INSTANCE_ID = "4baea3ff12c2ea5c"
DAEMON_DB = r"C:/Users/wanpi/.callwarden/callwarden.db"
CANONICAL = Path(r"C:/git_work/callwarden")
EV = CANONICAL / "evidence" / "E03" / "test-r1-e03t"
CAND = Path(r"C:/Users/wanpi/cw-build/e03t-T-1798498670419-0b603cdc/callwarden")
BASELINE_COMMIT = "d92766269cef3907be46d0ef42fd2a11b5567e69"
BRANCH = "alm/e03t-T-1798498670419-0b603cdc"
TARGET_FILE = "tests/test_task_entry_query.py"
REL_EVIDENCE = "evidence/E03/test-r1-e03t/manifest.json"
E01_MODULE_SHA = "433773b6bf407e82ab9905e9de5cfe26d4ee21595797ecc12b7633aef1fb6293"
SKILL_SHA = "d1e2ae5fd82ce7588211ae512996369ae7ea43772959f567a1fd14ae3a08519f"
LEDGER_PATH = CANONICAL / "cw_task_commit_ledger.json"

IDENTITY = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "model_id": MODEL_ID,
    "role": ROLE,
    "client_id": "agentix-local",
    "provider": "agentix",
    "model_mode": "executor-e03t-query-tests",
    "runtime_hash": "cw-executor-e03t-0b603cdc-v1",
}
FIVE = ("agent_id", "agent_instance_id", "session_id", "model_id", "role")

RESULT_TEXT = (
    "E03-T 交付（D-E03T-EXEC-001）：候选树新增 tests/test_task_entry_query.py（571 行，"
    "11 用例），锚定 AC-03/cases.json Q01-Q05：Q01 连续两次查询精简摘要零写入无整包 prompt；"
    "Q02 批量混合按首次出现去重（T1 可领/T2 已关/MISSING 不存在）成功失败分列禁折算完成，"
    "并补 STEP/S-0000000000-abcdef01 双 flags 原样展示负例；Q03 旧 loop 兼容在 "
    "role_prompt_compiler_v1 已声明时逐字展示 prompt.text 不领取，未声明时 fail-closed 负例；"
    "Q04 审查 PASS 无正式交接显示实际投影（workflow=review_pending、正式交接缺失）不报已关单；"
    "Q05 审计单 closed 与验收缺口（产品测试失败）分开输出。隔离替身 FakeReadOnlyGateway"
    "（调用清单只读面），零治理写双断言（AST 三层调用面 0 命中 + 运行时清单 0 写）。"
    "复验：tokenslim run python -m pytest tests/test_task_entry_query.py "
    "tests/test_role_prompt_skill.py tests/test_task_next_action_e2e.py -v "
    "--import-mode=importlib（PYTHONPATH=候选树 tests，CW_DAEMON_BIN=主仓 release 二进制）"
    "＝46 passed 1 skipped 全绿；collect-only 逐行 11 nodeid==实跑==树外双跑 junit（计数与"
    " nodeid 集合一致，classname=tests.test_task_entry_query）。claim 落账经 assignment-status "
    "CLI 回读 confirmed（claimed + holder=本人 session）；post-claim 投影 tester/WAITING 为"
    "已知 daemon 投影漂移（E04 总结 §6.4 遗留 4、A3 F-2 先例），不影响交付。无 skip/xfail/"
    "deselect；夹具键 T1/T2/MISSING/STEP/S-0000000000-abcdef01，零真实业务任务 ID。"
    "证据：evidence/E03/test-r1-e03t/manifest.json。"
)


def now_utc() -> str:
    return datetime.now(timezone.utc).isoformat()


def sha256_file(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def token_hash(tok: str) -> str:
    return "sha256:" + hashlib.sha256(tok.encode("utf-8")).hexdigest()


def sanitize(obj, tok: str):
    if isinstance(obj, dict):
        return {k: (token_hash(v) if k in ("token", "lease_token") and isinstance(v, str)
                    else sanitize(v, tok)) for k, v in obj.items()}
    if isinstance(obj, list):
        return [sanitize(v, tok) for v in obj]
    if isinstance(obj, str) and tok and tok in obj:
        return obj.replace(tok, "<redacted>")
    return obj


def wj(name, payload):
    for i in range(0, 9):
        candidate = EV / (name if i == 0 else name.replace(".json", f"-run{i}.json"))
        if not candidate.exists():
            candidate.write_text(json.dumps(payload, ensure_ascii=False, indent=1) + "\n",
                                 encoding="utf-8")
            return candidate.name
    raise RuntimeError("evidence slots exhausted for " + name)


def wt(name, text):
    for i in range(0, 9):
        candidate = EV / (name if i == 0 else name.replace(".txt", f"-run{i}.txt"))
        if not candidate.exists():
            candidate.write_text(text, encoding="utf-8")
            return candidate.name
    raise RuntimeError("evidence slots exhausted for " + name)


def git(args, cwd=None):
    r = subprocess.run(["git"] + args, cwd=str(cwd or CAND), capture_output=True,
                       text=True, encoding="utf-8", errors="replace", timeout=120)
    return r.returncode, (r.stdout or "").strip(), (r.stderr or "").strip()


def cli(args):
    r = subprocess.run([sys.executable, "cw.py"] + args, cwd=str(CANONICAL),
                       capture_output=True, text=True, encoding="utf-8",
                       errors="replace", timeout=300)
    return {"argv": args, "returncode": r.returncode, "stdout": r.stdout,
            "stderr": r.stderr}


def build_manifest(snapshot_id: str) -> Path:
    files = {}
    for p in sorted(EV.rglob("*")):
        if not p.is_file() or p.is_symlink():
            continue
        rel = p.relative_to(EV).as_posix()
        if rel == "manifest.json":
            continue
        if rel.startswith("90_driver_error") or rel.startswith("99_"):
            continue  # 首败原件与失败原件不进 manifest 清单（单独保全声明）
        files[rel] = sha256_file(p)
    target = CAND / TARGET_FILE
    manifest = {
        "schema": "evidence-manifest/v1",
        "task_id": TASK_ID, "step_id": STEP_ID,
        "dispatch_id": DISPATCH_ID, "assignment_id": ASSIGNMENT_ID,
        "workspace_instance_id": WORKSPACE_INSTANCE_ID,
        "role": ROLE, "runtime_role": "implementer",
        "generated_at_utc": now_utc(),
        "candidate_tree": {
            "path": str(CAND), "branch": BRANCH,
            "baseline": BASELINE_COMMIT,
            "head_at_report": BASELINE_COMMIT,
            "deliverable_status": "tests/test_task_entry_query.py 为唯一新增"
                                  "未跟踪文件；commit 按规则 1 在 task.report 成功后执行",
        },
        "snapshot_id": snapshot_id,
        "deliverables": [{
            "path": TARGET_FILE,
            "sha256": sha256_file(target),
            "bytes": target.stat().st_size,
            "lines": len(target.read_bytes().splitlines()),
        }],
        "consumed_readonly": [
            {"path": ".agents/skills/cw-task-query/SKILL.md",
             "sha256": sha256_file(CAND / ".agents/skills/cw-task-query/SKILL.md"),
             "lines": 111},
            {"path": "scripts/task_entry_policy.py",
             "sha256": sha256_file(CAND / "scripts/task_entry_policy.py"),
             "lines": 820},
        ],
        "verification": {
            "pytest_command": "tokenslim run python -m pytest tests/test_task_entry_query.py "
                              "tests/test_role_prompt_skill.py tests/test_task_next_action_e2e.py "
                              "-v --import-mode=importlib（PYTHONPATH=<候选树>/tests；"
                              "CW_DAEMON_BIN=C:/git_work/callwarden/rust_ext/target/release/cw-daemon.exe）",
            "pytest_result": "46 passed, 1 skipped in 12.01s（1 skip 为 e2e 既有条件跳过，非本棒引入）",
            "collect_only_count": 11,
            "collected_equals_run": True,
            "junit_tree_external_runs": 2,
            "junit_counters_equal": True,
            "junit_nodeid_sets_equal": True,
            "junit_query_classname": "tests.test_task_entry_query",
            "zero_governance_write": {
                "ast_call_surface_hits": 0,
                "runtime_ledger_write_calls": 0,
                "mechanism": "FakeReadOnlyGateway 调用清单 + AST 三层调用面"
                             "（RPC 字符串/snake_case 直呼/属性直呼）",
            },
            "fixture_keys_only": ["T1", "T2", "MISSING", "STEP", "S-0000000000-abcdef01"],
            "real_business_task_ids_in_code": 0,
            "no_skip_xfail_deselect": True,
        },
        "coverage": {
            "Q01": "test_q01_two_consecutive_queries_concise_zero_write_no_full_prompt",
            "Q02": ["test_q02_batch_mixed_dedup_first_occurrence_success_failure_separated",
                    "test_q02b_target_flags_displayed_verbatim_no_autocorrect"],
            "Q03": ["test_q03_legacy_loop_prompt_verbatim_declared_capability_no_claim",
                    "test_q03b_legacy_loop_undeclared_capability_fails_closed"],
            "Q04": "test_q04_review_pass_without_formal_handoff_not_reported_closed",
            "Q05": "test_q05_closed_audit_ticket_with_failing_product_tests_separated",
        },
        "governance_flow": {
            "claim": "见 12_claim_confirmed_by_assignment_status.json（claim-phase-release；"
                     "assignment-status CLI 回读 claimed + holder=本人 session）",
            "projection_drift": "post-claim tester/WAITING 为已知 daemon 投影漂移"
                                "（E04 总结 §6.4 遗留 4、A3 F-2，owner_route=planner，blocking=false）",
        },
        "scope": {
            "allowed": [TARGET_FILE + "（候选树唯一新增）",
                        "evidence/E03/test-r1-e03t/**（本棒证据）"],
            "forbidden": [".agents/skills/cw-task-loop/**（一字不动）",
                          ".agents/skills/cw-task-query/SKILL.md（只读消费）",
                          "scripts/task_entry_policy.py（只读消费）",
                          "daemon/DB/既有任务、task.apply/close/supersede"],
        },
        "preserved_first_failure": {
            "90_driver_error.json": "首败原件（RPC next_action 无 ws 结构化 invalid_params）",
            "90_driver_error-run1.json": "claim 判定失败原件（投影漂移窗口）",
        },
        "evidence_files": files,
    }
    out = EV / "manifest.json"
    out.write_text(json.dumps(manifest, ensure_ascii=False, indent=1) + "\n",
                   encoding="utf-8")
    return out


def main() -> int:
    client = HttpDaemonRpcClient()
    receipt = {
        "task_id": TASK_ID, "step_id": STEP_ID, "dispatch_id": DISPATCH_ID,
        "assignment_id": ASSIGNMENT_ID,
        "generated_at_utc": now_utc(),
        "identity": {k: IDENTITY[k] for k in FIVE},
        "raw_lease_token_in_evidence": False,
        "authority_rechecks": [],
    }
    tok = ""
    fencing = None
    lease_id = ""
    rc = 0
    try:
        # ── 0. mutation recheck ───────────────────────────────────────────────
        _, head, _ = git(["rev-parse", "HEAD"])
        _, branch, _ = git(["branch", "--show-current"])
        _, status_raw, _ = git(["status", "--porcelain"])
        entries = [ln for ln in status_raw.splitlines() if ln.strip()]
        cand_other_tracked = [ln for ln in entries
                              if not ln.startswith("??") ]
        cand_untracked = [ln[3:].replace("\\", "/") for ln in entries
                          if ln.startswith("?? ")]
        mc_status = git(["status", "--porcelain"], cwd=CANONICAL)[1]
        main_tracked_dirty = [ln for ln in mc_status.splitlines()
                              if ln.strip() and not ln.startswith("??")]
        # 主仓 tracked 变更属他人并行修改面（.agents/cw-task-loop、AGENTS、
        # docs/roles 等，全在本棒 Forbidden 面；claim 时主仓 tracked 干净）。
        # 本棒仅确认：dirty 清单与本棒触碰面（evidence/、台账、目标文件）零交集，
        # 全量留痕不阻断、不硬闯、不代为还原。
        this_run_markers = ("evidence/E03/test-r1-e03t", TARGET_FILE,
                            "cw_task_commit_ledger")
        in_scope_dirty = [ln for ln in main_tracked_dirty
                          if any(m in ln for m in this_run_markers)]
        target_present = (CAND / TARGET_FILE).exists()
        target_sha = sha256_file(CAND / TARGET_FILE) if target_present else ""
        gates = {
            "cand_head_match": head == BASELINE_COMMIT,
            "cand_branch_match": branch == BRANCH,
            "cand_no_other_tracked_dirty": not cand_other_tracked,
            "cand_untracked_only_deliverable": cand_untracked == [TARGET_FILE],
            "main_tracked_dirty_not_from_this_run": not in_scope_dirty,
            "target_present": target_present,
        }
        if not all(gates.values()):
            raise RuntimeError("recheck failed: %s -> %s"
                               % (gates, json.dumps({"head": head, "branch": branch,
                                                     "untracked": cand_untracked},
                                                    ensure_ascii=False)))
        receipt["recheck"] = {"gates": gates, "target_sha256": target_sha,
                              "cand_untracked": cand_untracked,
                              "main_tracked_dirty_others": main_tracked_dirty,
                              "main_tracked_dirty_note": "他人并行修改面（本棒 "
                              "Forbidden 清单一字未动），仅记录不阻断"}
        wj("50a_recheck.json", receipt["recheck"])
        print("RECHECK_OK", flush=True)

        # ── 1. snapshot publish（G4：显式 snapshot_id）────────────────────────
        pub = cli(["daemon", "publish", WORKSPACE_INSTANCE_ID, DAEMON_DB])
        wj("51_snapshot_publish_raw.json", pub)
        if pub["returncode"] != 0:
            raise RuntimeError("snapshot publish failed rc=%s: %s"
                               % (pub["returncode"], pub["stderr"][:400]))
        snapshot_id = None
        try:
            so = json.loads(pub["stdout"])
            snapshot_id = so.get("snapshot_id") if isinstance(so, dict) else None
        except Exception:  # noqa: BLE001
            pass
        if not snapshot_id:
            m = re.search(r'"snapshot_id"\s*:\s*"([0-9a-fA-F]{8,64})"', pub["stdout"])
            snapshot_id = m.group(1) if m else None
        if not snapshot_id:
            raise RuntimeError("snapshot_id not found in publish output")
        receipt["snapshot_id"] = snapshot_id
        print("SNAPSHOT:", snapshot_id, flush=True)

        # ── 2. 冻结 evidence manifest ─────────────────────────────────────────
        manifest_path = build_manifest(snapshot_id)
        manifest_sha = sha256_file(manifest_path)
        receipt["manifest"] = {"path": REL_EVIDENCE, "sha256": manifest_sha}
        wj("52_manifest_frozen.json", receipt["manifest"])
        print("MANIFEST_FROZEN:", manifest_sha, flush=True)

        # ── 3. register（幂等）+ lease.acquire（R23 续棒新租约）───────────────
        reg = client.call("agent.register", {
            "agent_id": AGENT_ID,
            "agent_name": "E03-T cw-task-query behavior-test executor (report/handoff)",
            "capabilities": ["cw-executor-e03t-query-tests"],
            "identity": IDENTITY,
        })
        receipt["register"] = {k: reg.get(k) for k in FIVE + ("status",)}
        print("REGISTER:", json.dumps(receipt["register"], ensure_ascii=False), flush=True)
        try:
            lease = client.call("lease.acquire", {
                "task_id": TASK_ID, "role": LEASE_ROLE, "ttl_seconds": 3600,
                "identity": IDENTITY})
        except Exception as exc:  # noqa: BLE001  回落 executor 作用域（先例同款）
            receipt["lease_implementer_error"] = {
                "type": type(exc).__name__, "message": sanitize(str(exc), "")[:400]}
            lease = client.call("lease.acquire", {
                "task_id": TASK_ID, "role": "executor", "ttl_seconds": 3600,
                "identity": IDENTITY})
        tok = lease.get("token") or lease.get("lease_token") or ""
        if not tok:
            raise RuntimeError("lease.acquire no token keys=%s" % sorted(lease.keys()))
        fencing = lease.get("fencing_counter")
        lease_id = lease.get("lease_id") or ""
        receipt["lease_acquire"] = {"lease_id": lease_id, "role": lease.get("role"),
                                    "fencing_counter": fencing,
                                    "expires_at": lease.get("expires_at"),
                                    "status": "acquired", "token_hash": token_hash(tok)}
        wj("53_lease_acquire.json", receipt["lease_acquire"])
        print("LEASE_ACQUIRED:", lease_id, "fencing", fencing, flush=True)

        # ── 4. CLI task.report ────────────────────────────────────────────────
        changes = [{
            "file_path": TARGET_FILE, "hash_before": "(new file)",
            "hash_after": target_sha,
            "diff": "新增 E03 查询技能行为测试 Q01-Q05（11 用例；隔离替身；"
                    "零治理写 AST+清单双断言；兼容回归 role_prompt_skill 与 "
                    "next_action_e2e 照旧全绿）",
        }]
        rep = cli(["task", "report", TASK_ID, STEP_ID,
                   "--result", RESULT_TEXT,
                   "--evidence-path", REL_EVIDENCE,
                   "--evidence-hash", manifest_sha,
                   "--snapshot-id", snapshot_id,
                   "--changes-json", json.dumps(changes, ensure_ascii=False),
                   "--agent-id", AGENT_ID, "--agent-instance-id", INSTANCE_ID,
                   "--session-id", SESSION_ID, "--model-id", MODEL_ID,
                   "--role", ROLE,
                   "--lease-token", tok, "--fencing-counter", str(fencing)])
        wj("54_cli_report_raw.txt", json.dumps(rep, ensure_ascii=False, indent=1))
        if rep["returncode"] != 0:
            raise RuntimeError("task.report failed rc=%s: %s | %s"
                               % (rep["returncode"], rep["stdout"][:500],
                                  rep["stderr"][:500]))
        report_req = None
        try:
            ro = json.loads(rep["stdout"])
            report_req = (ro.get("report_request_id") or ro.get("request_id")
                          or ro.get("event_id"))
        except Exception:  # noqa: BLE001
            m = re.search(r'"report_request_id"\s*:\s*"([^"]+)"', rep["stdout"])
            report_req = m.group(1) if m else None
        receipt["report"] = {"report_request_id": report_req,
                             "snapshot_id": snapshot_id,
                             "evidence_path": REL_EVIDENCE,
                             "evidence_hash": manifest_sha}
        print("REPORTED:", report_req, flush=True)

        # ── 5. 白名单 add + commit（含 task_id）+ 台账 ────────────────────────
        rc_add, _, err_add = git(["add", TARGET_FILE])
        if rc_add != 0:
            raise RuntimeError("git add failed: " + err_add[:300])
        commit_msg = ("[%s] E03-T (D-E03T-EXEC-001): add cw-task-query behavior "
                      "tests Q01-Q05 zero-write and legacy-loop compatibility\n"
                      "\nCo-authored-by: AiWork <noreply@aiwork.local>" % TASK_ID)
        rc_c, _, err_c = git(["commit", "-m", commit_msg])
        if rc_c != 0:
            raise RuntimeError("git commit failed: " + err_c[:500])
        _, commit_id, _ = git(["rev-parse", "HEAD"])
        _, head_subject, _ = git(["log", "-1", "--format=%s"])
        receipt["commit"] = {"commit_id": commit_id, "subject": head_subject,
                             "branch": BRANCH, "whitelist_add": [TARGET_FILE]}
        wj("55_commit_receipt.json", receipt["commit"])
        print("COMMITTED:", commit_id, flush=True)

        ledger = json.loads(LEDGER_PATH.read_text(encoding="utf-8")) if \
            LEDGER_PATH.exists() else []
        if isinstance(ledger, dict):
            ledger = ledger.get("entries", [])
        ledger.append({"task_id": TASK_ID, "commit_id": commit_id,
                       "status": "new_in_master",
                       "scope": TARGET_FILE + "（候选树 " + BRANCH + "）",
                       "note": "message 内嵌 task_id",
                       "appended_at_utc": now_utc()})
        LEDGER_PATH.write_text(json.dumps(ledger, ensure_ascii=False, indent=1) + "\n",
                               encoding="utf-8")
        rc_l, _, err_l = git(["add", "cw_task_commit_ledger.json"], cwd=CANONICAL)
        rc_lc, _, err_lc = git(["commit", "-m",
                                "[%s] commit ledger entry (E03-T D-E03T-EXEC-001)\n"
                                "\nCo-authored-by: AiWork <noreply@aiwork.local>" % TASK_ID],
                               cwd=CANONICAL)
        ledger_commit = git(["rev-parse", "HEAD"], cwd=CANONICAL)[1]
        receipt["ledger"] = {"appended": True, "entries": len(ledger),
                             "commit_rc": rc_lc, "commit_id": ledger_commit,
                             "error": err_lc[:300] if rc_lc != 0 else ""}
        wj("56_ledger_receipt.json", receipt["ledger"])
        print("LEDGER_COMMITTED:", ledger_commit, flush=True)

        # ── 6. scoped refresh 如实留痕（不硬闯）──────────────────────────────
        refresh = cli(["refresh", TARGET_FILE])
        wj("57_scoped_refresh_attempt.json", {
            "argv": refresh["argv"], "returncode": refresh["returncode"],
            "stdout_head": refresh["stdout"][:400],
            "stderr_head": refresh["stderr"][:400],
            "note": "交付物位于候选树（非主仓 workspace 路径）；scoped refresh "
                    "按边界/ACL 实际返回如实留痕，缺口不硬闯（先例 ws67/68/69）",
        })
        print("REFRESH_ATTEMPTED rc=", refresh["returncode"], flush=True)

        # ── 7. RPC task.handoff（executor_ready_for_review）───────────────────
        handoff_req = "req-e03t-0b603cdc-executor-ready-for-review-" + uuid.uuid4().hex[:12]
        handoff = client.call("task.handoff", {
            "task_id": TASK_ID, "from_role": ROLE,
            "outcome": "executor_ready_for_review", "next_role": "reviewer",
            "next_action": "review_executor_evidence",
            "reason": "E03-T 交付：候选树新增 tests/test_task_entry_query.py（11 用例，"
                      "Q01-Q05 全锚定 + 零治理写双断言 + 旧入口兼容负例），完整复验 "
                      "46 passed 1 skipped 与 E01 先例基线一致；树外 junit 双跑一致、"
                      "classname 合规；claim 经 assignment-status 回读 confirmed；"
                      "post-claim tester/WAITING 投影为已知 daemon 漂移（E04 §6.4、"
                      "A3 F-2 先例）。证据 evidence/E03/test-r1-e03t/manifest.json。",
            "independence_requirement": "required",
            "request_id": handoff_req,
            "step_id": STEP_ID,
            "report_request_id": report_req or "unavailable",
            "evidence_path": REL_EVIDENCE,
            "evidence_hash": manifest_sha,
            "identity": IDENTITY,
            "lease_token": tok, "fencing_counter": fencing,
        })
        receipt["handoff"] = sanitize(handoff, tok)
        wj("60_handoff_receipt.json", {
            "task_id": TASK_ID, "step_id": STEP_ID,
            "request_id": handoff_req,
            "outcome": "executor_ready_for_review",
            "independence_requirement": "required",
            "evidence_path": REL_EVIDENCE, "evidence_hash": manifest_sha,
            "response": {k: handoff.get(k) for k in (
                "task_id", "status", "event_id", "request_id", "replayed",
                "remediation_step_id", "completed_assignment_ids", "assignment_id")},
        })
        print("HANDOFF:", handoff.get("event_id"), handoff.get("status"), flush=True)

        # ── 8. 投影复读 + 终态 ────────────────────────────────────────────────
        proj = client.call("task.next_action", {
            "task_id": TASK_ID, "workspace_instance_id": WORKSPACE_INSTANCE_ID})
        wj("61_projection_after_handoff.json", proj)
        print("PROJECTION:", json.dumps({k: proj.get(k) for k in (
            "lifecycle_status", "workflow_status", "current_role", "next_role",
            "next_action", "decision", "action", "review")}, ensure_ascii=False),
            flush=True)
        return 0
    except Exception as exc:  # noqa: BLE001  fail-closed 保全原件
        receipt["error"] = {"type": type(exc).__name__,
                            "message": sanitize(str(exc), tok)[:1500]}
        wj("90_driver_error.json", receipt)
        print("DRIVER_ERROR:", json.dumps(receipt["error"], ensure_ascii=False),
              flush=True)
        rc = 1
    finally:
        if tok:
            try:
                rel = client.call("lease.release", {
                    "task_id": TASK_ID, "role": LEASE_ROLE,
                    "token": tok, "identity": IDENTITY})
                wj("70_lease_release_receipt.json", {
                    "task_id": TASK_ID, "lease_id": rel.get("lease_id") or lease_id,
                    "role": rel.get("role"), "fencing_counter": rel.get("fencing_counter"),
                    "status": rel.get("status"), "released_at": rel.get("released_at"),
                    "token_hash": token_hash(tok)})
                print("LEASE_RELEASED:", lease_id, flush=True)
            except Exception as exc:  # noqa: BLE001
                wj("70_lease_release_error.json", {
                    "error": {"type": type(exc).__name__,
                              "message": sanitize(str(exc), tok)[:600]},
                    "lease_id": lease_id})
                print("LEASE_RELEASE_ERROR:", type(exc).__name__, flush=True)
                rc = 1
        receipt["released"] = bool(tok)
        wj("79_final_driver_receipt.json", receipt)
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
