"""B5a 独立 Reviewer 治理写入（dispatch DSP-B5A-20261226-02）。

独立评审官柯明察（全新独立会话 / 独立五字段身份）对候选
aaaa673e33e80383813d67f85badda0cc9864914（基线 020d8a49…）完成只读审查后：
  0. 只读复核候选树 HEAD/干净状态、Executor manifest 与报告哈希
  1. agent.register（本人 reviewer 身份）
  2. lease.acquire（role=reviewer）
  3. 复读投影（task/role contract、view_manifest_hash）
  4. verdict.submit（blind_first_pass, overall=pass, 5 条款 + 2 条非阻断 finding）
  5. task.handoff（reviewer_pass → adjudicator，step_id=S-1798334370817-0fefa4a8）
  6. 复读投影 → lease.release → 复读投影
  7. 写脱敏回执（不含 token）

raw lease token 只驻本进程内存：不写文件、不进 argv、不进环境变量、不进日志/回执/证据。
"""
import hashlib
import json
import subprocess
import sys
import uuid
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1798334273140-ce92b12e"
STEP_ID = "S-1798334370817-0fefa4a8"
DISPATCH_ID = "DSP-B5A-20261226-02"
AGENT_ID = "wb-rev-b5a-ce92b12e-r1"
INSTANCE_ID = "inst-wb-rev-b5a-ce92b12e-r1-20261226"
SESSION_ID = "sess-wb-rev-b5a-ce92b12e-r1-20261226"
MODEL_ID = "claude-sonnet-4.5"
ROLE = "reviewer"
LEASE_ROLE = "reviewer"
WORKSPACE_INSTANCE_ID = "4baea3ff12c2ea5c"

CANDIDATE_TREE = Path(r"C:/Users/wanpi/cw-build/b5a-ce92b12e-20261226-r1/callwarden")
CANONICAL = Path(r"C:/git_work/callwarden")
EXEC_MANIFEST = CANONICAL / "evidence/B5a/20261226-r1/manifest.json"
REVIEW_DIR = CANONICAL / "evidence/B5a/20261226-r1-review"
REVIEW_MANIFEST = REVIEW_DIR / "manifest.json"
REPORT_PATH = CANONICAL / "docs/reports/review-T-1798334273140-ce92b12e-20261226.md"

EXPECTED_HEAD = "aaaa673e33e80383813d67f85badda0cc9864914"
EXPECTED_EXEC_MANIFEST_SHA = "6bb601e5405235b4a4e2783ae20a7cd57473b83a4359ba4fe5250ed9843d58ad"
SNAPSHOT_ID = "46215ce184c213c4"

VERDICT_REQUEST_ID = f"verdict-b5a-ce92b12e-rev-{uuid.uuid4().hex[:12]}"
HANDOFF_REQUEST_ID = f"handoff-b5a-ce92b12e-rev-{uuid.uuid4().hex[:12]}"

IDENTITY = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "session_id": SESSION_ID,
    "model_id": MODEL_ID,
    "role": ROLE,
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_mode": "reviewer-independent",
    "runtime_hash": "cw-reviewer-b5a-ce92b12e-r1",
}

RECEIPTS = {}


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def dump_receipt(name: str, payload: dict):
    d = REVIEW_DIR / "receipts"
    d.mkdir(parents=True, exist_ok=True)
    p = d / f"{name}.json"
    p.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")
    RECEIPTS[name] = str(p.relative_to(CANONICAL))


def main():
    client = HttpDaemonRpcClient()
    lease = {}
    raw_token = ""
    exit_code = 1
    manifest_sha = ""
    report_sha = ""

    try:
        # ---------------- phase 0: 只读复核 ----------------
        head = subprocess.run(
            ["git", "-C", str(CANDIDATE_TREE), "rev-parse", "HEAD"],
            capture_output=True, text=True).stdout.strip()
        status = subprocess.run(
            ["git", "-C", str(CANDIDATE_TREE), "status", "--porcelain"],
            capture_output=True, text=True).stdout
        assert head == EXPECTED_HEAD, f"candidate HEAD drift: {head}"
        assert status == "", f"candidate tree not clean: {status!r}"

        assert EXEC_MANIFEST.is_file(), "executor manifest missing"
        exec_sha = sha256_file(EXEC_MANIFEST)
        assert exec_sha == EXPECTED_EXEC_MANIFEST_SHA, f"executor manifest sha drift: {exec_sha}"

        assert REVIEW_MANIFEST.is_file(), "review manifest missing"
        manifest_sha = sha256_file(REVIEW_MANIFEST)
        assert REPORT_PATH.is_file(), "review report missing"
        report_sha = sha256_file(REPORT_PATH)
        print(f"[phase 0] HEAD={head[:12]} clean; exec_manifest={exec_sha[:16]} "
              f"review_manifest={manifest_sha[:16]} report={report_sha[:16]}")

        # ---------------- phase 1: agent.register ----------------
        reg = client.call("agent.register", {
            "agent_id": AGENT_ID,
            "agent_name": "B5a adjudicator_accepted step-binding independent reviewer",
            "capabilities": ["cw-reviewer-b5a"],
            "identity": IDENTITY,
        })
        print(f"[phase 1] register ok: agent_id={reg.get('agent_id')} status={reg.get('status')}")

        # ---------------- phase 2: lease.acquire ----------------
        lease = client.call("lease.acquire", {
            "task_id": TASK_ID,
            "role": LEASE_ROLE,
            "ttl_seconds": 7200,
            "identity": IDENTITY,
        })
        raw_token = lease.get("token", "")
        assert raw_token, "lease.acquire returned no raw token"
        print(f"[phase 2] lease ok: lease_id={lease.get('lease_id')} "
              f"fencing={lease.get('fencing_counter')} expires_at={lease.get('expires_at')}")

        # ---------------- phase 3: 复读投影 ----------------
        proj = client.call("task.next_action", {
            "task_id": TASK_ID,
            "workspace_instance_id": WORKSPACE_INSTANCE_ID,
        })
        print(f"[phase 3] projection: lifecycle={proj.get('lifecycle_status')} "
              f"workflow={proj.get('workflow_status')} action={proj.get('action')} "
              f"required_role={proj.get('required_role')}")
        assert proj.get("action") == "REVIEW", f"not REVIEW action: {proj.get('action')}"
        tc = proj.get("task_contract", {})
        rc = proj.get("role_contract", {})
        assert tc.get("id") == "TC-T-1798334273140-ce92b12e" and tc.get("revision") == 1
        assert rc.get("id") == "rcl-T-1798334273140-ce92b12e-reviewer" and rc.get("revision") == 1

        rv = client.call("role_view.get", {"task_id": TASK_ID, "role": "reviewer"})
        view_manifest_hash = rv.get("view_manifest_hash", "")
        assert view_manifest_hash, "role_view.get returned empty view_manifest_hash"
        print(f"[phase 3] view_manifest_hash={view_manifest_hash} snapshot_id={SNAPSHOT_ID}")

        # ---------------- phase 4: verdict.submit ----------------
        clause_results = [
            {
                "clause": "AC-B5a-1_whitelist_scope_linecount_split_plan",
                "result": "pass",
                "evidence": (
                    "git diff --name-only 020d8a49..aaaa673e 仅 rust_ext/src/daemon/task_collab_lifecycle.rs；"
                    "+53/-15，2512→2550 行；改动仅在 handle_task_handoff 的 adjudicator_accepted 事务校验与 4 处陈旧注释；"
                    "manifest fix.split_plan 记录 5 模块 + handoff 6 段职责、迁移顺序与回滚"
                ),
            },
            {
                "clause": "AC-B5a-2_same_tx_zero_write_and_replay_role_lease_fencing",
                "result": "pass",
                "evidence": (
                    "新校验 L1797-1849 在 begin_immediate_with_retry(L1546) 事务内、早于重放识别(L1950)/R2 钉扎(L1966)/"
                    "INSERT task_events(L2338)/INSERT task_steps(L2395)/assignment(L2428)/commit(L2523)，期间仅 SELECT；"
                    "zerodrift_probe task_events 11→11、DB 摘要前后相同；roundtrip N1/N2/N3/N4/N5/R1/N6 zero_db_delta=true；"
                    "P2 replay replayed=true event_id=12 零增量；N3 角色、N4 fencing、N5 token 拒绝码保留"
                ),
            },
            {
                "clause": "AC-B5a-3_both_directions_error_code_and_returned_unchanged_no_test_edit",
                "result": "pass",
                "evidence": (
                    "(0,Some) 与 (_,None) 与 (_,Some 不存在) 三拒绝分支统一 E_HANDOFF_STEP_REQUIRED；"
                    "单测 L3010/L3277 与 roundtrip N1/N2 实测一致；N6 adjudicator_returned 带步骤 verdict 传 null → "
                    "E_REMEDIATION_VERDICT_STEP_MISMATCH；测试文件相对基线零差异；envelope 层 null 放行规则未改"
                ),
            },
            {
                "clause": "AC-B5a-4_isolated_branch_clean_tree_required_tests_per_name",
                "result": "pass",
                "evidence": (
                    "分支 candidate/b5a-t1798334273140-ce92b12e，status 干净；--list 收集 2 名（logs/10）；"
                    "exact 1 passed / filter 2 passed rc=0 0 ignored（logs/20/21 + raw 22/23）；"
                    "测试二进制现场重算 e219c85b6b0b2cbe12ff7fe9c6efe35e3b1e33783a20b27e0207ff786a0e1d0a 与 manifest 一致；"
                    "隔离 daemon ccaa33f9a9913e96e197685571e553b0d626f7563948570135a970da0fe291c6 一致"
                ),
            },
            {
                "clause": "AC-B5a-5_evidence_manifest_regular_file_hash_match",
                "result": "pass",
                "evidence": (
                    "evidence/B5a/20261226-r1/manifest.json 普通文件 25390 字节，实测 sha256 "
                    "6bb601e5405235b4a4e2783ae20a7cd57473b83a4359ba4fe5250ed9843d58ad 与声明一致；"
                    "artifacts_sha256 20 项逐项重算 0 缺失 0 失配；首败 logs/11 rc=101 panic@task_collab_tests_governance.rs:3275 event_id=20 保留"
                ),
            },
        ]

        findings = [
            {
                "severity": "suggestion",
                "subject": (
                    "owner_route=planner | scope=adjacent_defect | finding_type=test_gap | "
                    "file=rust_ext/src/daemon/task_collab_tests_governance.rs | "
                    "symbol=test_task_handoff_stepless_adjudicator_arms_and_step_guard | "
                    "blocking=false | 新增 adjudicator_accepted 真实步骤存在性分支无常驻单测覆盖，需另立测试卡"
                ),
                "fact": (
                    "handle_task_handoff L1828-1847 的 (_, Some(bound)) 真实性查询（task_steps 中不存在该 step_id → "
                    "E_HANDOFF_STEP_REQUIRED）在仓库内无断言覆盖：grep E_HANDOFF_STEP_REQUIRED 于 task_collab_tests_*.rs "
                    "仅命中 L2685/L2837/L3010(stepless 伪造步骤)/L3277(stepful null)。当前仅由隔离真实 daemon roundtrip N2 "
                    "覆盖（logs/40_daemon_roundtrip_results_r2.json: expected_code=actual_code=E_HANDOFF_STEP_REQUIRED, "
                    "zero_db_delta=true）。CT-02 B5a 合同明确禁止改测试，本卡不可补测；建议 Planner 另立独立测试卡，"
                    "在 test_task_handoff_stepless_adjudicator_arms_and_step_guard 增加 stepful adjudicator_accepted 传不存在 "
                    "step_id 的拒绝断言与零事件增量断言。非阻断：真实 daemon 行为已验证。"
                ),
            },
            {
                "severity": "info",
                "subject": (
                    "owner_route=executor | scope=in_scope | finding_type=evidence_hygiene | "
                    "file=evidence/B5a/20261226-r1/manifest.json | symbol=governance.post_manifest_receipts | "
                    "blocking=false | 清单引用的回执文件名与实际落盘 *.result.json 不一致"
                ),
                "fact": (
                    "manifest.json governance.post_manifest_receipts 写 receipts/51_report_receipt.json、"
                    "receipts/61_handoff_receipt.json、receipts/71_release_receipt.json，实际文件为 "
                    "receipts/51_report_receipt.result.json 等（receipts/INDEX_post_manifest.json 已列真实文件名与哈希）。"
                    "不影响哈希校验与可追溯（manifest 自身 sha256 与 artifacts_sha256 20 项全部复算一致）；"
                    "证据分版不可变，本轮不改原件，仅记录，后续 manifest 引用请与实际文件名一致。"
                ),
            },
        ]

        verdict = client.call("verdict.submit", {
            "task_id": TASK_ID,
            "step_id": STEP_ID,
            "contract_id": tc.get("id", ""),
            "contract_revision": tc.get("revision", 1),
            "contract_hash": tc.get("hash", ""),
            "role_contract_id": rc.get("id", ""),
            "role_contract_revision": rc.get("revision", 1),
            "role_contract_hash": rc.get("hash", ""),
            "phase": "blind_first_pass",
            "overall": "pass",
            "snapshot_id": SNAPSHOT_ID,
            "view_manifest_hash": view_manifest_hash,
            "request_id": VERDICT_REQUEST_ID,
            "clause_results": clause_results,
            "findings": findings,
            "attestation": (
                f"独立评审官柯明察（{AGENT_ID} / {INSTANCE_ID} / {SESSION_ID} / {MODEL_ID}，role=reviewer），"
                f"与 Executor（wb-exec-b5a-ce92b12e-r1 / inst-wb-exec-b5a-ce92b12e-r1-20261226 / "
                f"sess-wb-exec-b5a-ce92b12e-r1-20261226）五字段完全不同，未参与实现。"
                f"对候选 commit {head}（基线 020d8a49ca5f713ec5c204a9f9d7569d9194bd6c，仅 "
                f"rust_ext/src/daemon/task_collab_lifecycle.rs +53/-15，2512→2550 行）完成只读独立审查："
                f"事务内校验位置（早于重放/钉扎/全部写入）、四臂判定、统一 E_HANDOFF_STEP_REQUIRED、"
                f"adjudicator_returned 语义不变、stepless 不回归、角色/租约/fencing 保留、测试文件零改动、"
                f"候选树干净、Executor manifest 与 20 项产物哈希复算一致、测试/daemon 二进制现场重算一致、"
                f"证据无 raw lease token。AC-B5a 五条款全部 supported；2 条非阻断 finding（测试覆盖缺口 "
                f"owner_route=planner、清单回执文件名 nit owner_route=executor）。"
            ),
            "identity": IDENTITY,
            "lease_token": raw_token,
            "fencing_counter": lease["fencing_counter"],
        })
        print(f"[phase 4] verdict ok: verdict_id={verdict.get('verdict_id')} "
              f"event_id={verdict.get('event_id')} success={verdict.get('success')}")
        dump_receipt("10_verdict_submit_receipt", {
            "op": "verdict.submit",
            "ok": True,
            "request_id": VERDICT_REQUEST_ID,
            "response": verdict,
        })

        # ---------------- phase 5: task.handoff ----------------
        handoff = client.call("task.handoff", {
            "task_id": TASK_ID,
            "from_role": "reviewer",
            "outcome": "reviewer_pass",
            "next_role": "adjudicator",
            "next_action": "adjudicate_current_verdict",
            "reason": (
                f"B5a 独立评审 PASS（独立评审官柯明察，dispatch {DISPATCH_ID}）：候选 "
                f"aaaa673e33e80383813d67f85badda0cc9864914（基线 020d8a49，仅白名单文件 +53/-15，2512→2550 行，"
                f"候选树干净）。AC-B5a 五条款逐条 supported：同一事务内（早于重放/钉扎/全部写入）以 task_steps COUNT "
                f"与 step_id 四臂判定，(0,None) 放行、(0,Some) 拒、(_,None) 拒、(_,Some 非真实步骤) 拒，三拒绝统一 "
                f"E_HANDOFF_STEP_REQUIRED；拒绝路径零新增事件/零分配完成/零状态漂移（zerodrift task_events 11→11，"
                f"roundtrip N1/N2 zero_db_delta）；成功重放 P2 replayed=true 零增量；角色/租约/fencing 检查保留"
                f"（N3/N4/N5）；stepless 语义不回归；adjudicator_returned 带步骤 verdict 传 null 仍报 "
                f"E_REMEDIATION_VERDICT_STEP_MISMATCH（N6）；测试文件零改动；必测 2 项逐名核对 exact 1 passed / "
                f"filter 2 passed rc=0 零跳过；Executor manifest sha256 "
                f"6bb601e5405235b4a4e2783ae20a7cd57473b83a4359ba4fe5250ed9843d58ad 与 20 项产物哈希复算一致；"
                f"证据无 raw lease token。2 条非阻断 finding：suggestion owner_route=planner（新真实性分支缺常驻单测，"
                f"本卡禁改测试需另立卡）、info owner_route=executor（清单回执文件名与实际 *.result.json 不一致）。"
                f"本轮评审证据 evidence/B5a/20261226-r1-review/manifest.json。"
            ),
            "independence_requirement": "required",
            "request_id": HANDOFF_REQUEST_ID,
            "step_id": STEP_ID,
            "report_request_id": VERDICT_REQUEST_ID,
            "evidence_path": "evidence/B5a/20261226-r1-review/manifest.json",
            "evidence_hash": f"sha256:{manifest_sha}",
            "lease_token": raw_token,
            "fencing_counter": lease["fencing_counter"],
            "identity": IDENTITY,
        })
        print(f"[phase 5] handoff ok: status={handoff.get('status')} event_id={handoff.get('event_id')} "
              f"request_id={handoff.get('request_id')} replayed={handoff.get('replayed')}")
        dump_receipt("20_handoff_receipt", {
            "op": "task.handoff",
            "ok": True,
            "request_id": HANDOFF_REQUEST_ID,
            "response": handoff,
        })

        exit_code = 0

    except Exception as exc:
        print(f"ERROR: {type(exc).__name__}: {exc}")
        import traceback
        traceback.print_exc()
        exit_code = 1

    finally:
        # ---------------- phase 6: 复读投影 → lease.release ----------------
        pre_release = None
        if raw_token:
            try:
                pre_release = client.call("task.next_action", {
                    "task_id": TASK_ID,
                    "workspace_instance_id": WORKSPACE_INSTANCE_ID,
                })
                print(f"[phase 6] pre-release projection: lifecycle={pre_release.get('lifecycle_status')} "
                      f"workflow={pre_release.get('workflow_status')} action={pre_release.get('action')} "
                      f"required_role={pre_release.get('required_role')}")
                dump_receipt("30_projection_pre_release", {
                    "op": "task.next_action",
                    "ok": True,
                    "response": pre_release,
                })
            except Exception as exc:
                print(f"  pre-release projection read failed: {exc}")

            print("[phase 6] lease.release")
            try:
                rel = client.call("lease.release", {
                    "task_id": TASK_ID,
                    "role": LEASE_ROLE,
                    "token": raw_token,
                    "identity": IDENTITY,
                })
                print(f"  release ok: status={rel.get('status')} fencing={rel.get('fencing_counter')}")
                dump_receipt("40_lease_release_receipt", {
                    "op": "lease.release",
                    "ok": True,
                    "response": rel,
                })
            except Exception as exc:
                print(f"  release FAILED: {type(exc).__name__}: {exc}")

        # ---------------- phase 7: 终态复读 ----------------
        print("[phase 7] final projection re-read")
        try:
            final = client.call("task.next_action", {
                "task_id": TASK_ID,
                "workspace_instance_id": WORKSPACE_INSTANCE_ID,
            })
            print(f"  final: lifecycle={final.get('lifecycle_status')} "
                  f"workflow={final.get('workflow_status')} action={final.get('action')} "
                  f"required_role={final.get('required_role')} next_role={final.get('next_role')}")
            rev = final.get("review", {})
            print(f"  review: state={rev.get('state')} verdict_id={rev.get('verdict_id')} "
                  f"findings={rev.get('findings_count')}")
            dump_receipt("50_final_projection", {
                "op": "task.next_action",
                "ok": True,
                "response": final,
            })
        except Exception as exc:
            print(f"  final projection read failed: {exc}")

        # ---------------- 脱敏回执汇总 ----------------
        try:
            summary = {
                "task_id": TASK_ID,
                "step_id": STEP_ID,
                "dispatch_id": DISPATCH_ID,
                "identity": {k: IDENTITY[k] for k in (
                    "agent_id", "agent_instance_id", "session_id", "model_id", "role")},
                "lease": {
                    "lease_id": lease.get("lease_id"),
                    "fencing_counter": lease.get("fencing_counter"),
                    "expires_at": lease.get("expires_at"),
                    "raw_token_persisted": False,
                },
                "verdict_request_id": VERDICT_REQUEST_ID,
                "handoff_request_id": HANDOFF_REQUEST_ID,
                "executor_manifest_sha256": EXPECTED_EXEC_MANIFEST_SHA,
                "review_manifest_sha256": manifest_sha,
                "review_report_sha256": report_sha,
                "receipts": RECEIPTS,
                "exit_code": exit_code,
            }
            dump_receipt("90_reviewer_receipt_summary", summary)
            gov = CANONICAL / "governance/rev_b5a_ce92b12e_r1_receipt.json"
            gov.write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")
            print(f"  receipt written: {gov}")
        except Exception as exc:
            print(f"  receipt write failed: {exc}")

    return exit_code


if __name__ == "__main__":
    sys.exit(main())
