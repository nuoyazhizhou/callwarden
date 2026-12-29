# -*- coding: utf-8 -*-
"""E03-T Executor claim 驱动（D-E03T-EXEC-001，单受控进程；claim-phase-release 先例
E01-T attempt1 / E03-I executor-r1）。

治理链（本人身份 wb-exec-e03t-0b603cdc，executor / implementer lease）：
  mutation recheck（候选树 HEAD/分支/tracked 干净/E01 模块 SHA/被测 SKILL SHA/
                    目标测试文件未存在）
  -> task.next_action 权威复读（合同/角色合同/lease_role/READY/CLAIM/assignment 硬核）
  -> CLI 只读备份（task show / contract-show / next-action --json / assignment / lease）
  -> agent.register -> contract_claim 动态读（task.contract_get；skill_id==none）
  -> lease.acquire(implementer) -> task.claim（RPC；失败回落 CLI task next）
  -> post-claim 投影复读 + events 读回 -> finally lease.release（claim-phase-release）
  -> 终态投影留证。

raw lease token 仅驻本进程内存；不打印、不落盘、不进 argv；回执仅脱敏
lease_id/role/fencing_counter/expires_at/token_hash。任一步 fail-closed 即停并保全
原件（90_driver_error.json），不伪造、不伪造成交。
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
SESSION_ID = "sess-wb-exec-e03t-0b603cdc-20261229-" + uuid.uuid4().hex[:16]
MODEL_ID = "aiwork-router:automodel"
ROLE = "executor"
LEASE_ROLE = "implementer"
WORKSPACE_INSTANCE_ID = "4baea3ff12c2ea5c"
CANONICAL = Path(r"C:/git_work/callwarden")
EV = CANONICAL / "evidence" / "E03" / "test-r1-e03t"
CAND = Path(r"C:/Users/wanpi/cw-build/e03t-T-1798498670419-0b603cdc/callwarden")
E01_MODULE_SHA = "433773b6bf407e82ab9905e9de5cfe26d4ee21595797ecc12b7633aef1fb6293"
SKILL_SHA = "d1e2ae5fd82ce7588211ae512996369ae7ea43772959f567a1fd14ae3a08519f"
BASELINE_COMMIT = "d92766269cef3907be46d0ef42fd2a11b5567e69"
BRANCH = "alm/e03t-T-1798498670419-0b603cdc"
TARGET_FILE = "tests/test_task_entry_query.py"
CONTRACT_ID = "TC-T-1798498670419-0b603cdc"
ROLE_CONTRACT_ID = "rcl-T-1798498670419-0b603cdc-executor"
EXPECTED_CONTRACT_HASH = "sha256:9c7846829de9899d90fd6742b23d54a1d1a78c5eeb245647e1608a7d7f868b9a"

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

WORK_RECORD = {
    "Role": "executor（callwarden-alm 执行棒 D-E03T-EXEC-001）",
    "RuntimeRole": "implementer",
    "Task": TASK_ID + " / " + STEP_ID,
    "Skill": "cw-executor-senior-engineer + callwarden-alm dispatch-protocol",
    "Allowed": ["tests/test_task_entry_query.py（候选树内唯一授权新增）",
                "evidence/E03/test-r1-e03t/**（本棒证据）"],
    "Forbidden": [".agents/skills/cw-task-loop/**（一字不动）",
                  ".agents/skills/cw-task-query/SKILL.md（只读消费）",
                  "scripts/task_entry_policy.py（只读消费）",
                  "其他产品/测试/技能文件、daemon/DB、既有任务",
                  "task.apply/close/supersede、review verdict、验收裁决"],
    "Handoff": "executor_ready_for_review -> 独立 Reviewer（新 instance/session）",
}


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
    """写入 JSON 回执；已存在则自动换 run 后缀，禁止覆盖原件。"""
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
                       errors="replace", timeout=240)
    return {"argv": args, "returncode": r.returncode, "stdout": r.stdout,
            "stderr": r.stderr}


def find_key(obj, key):
    if isinstance(obj, dict):
        if key in obj:
            return obj[key]
        for v in obj.values():
            hit = find_key(v, key)
            if hit is not None:
                return hit
    elif isinstance(obj, list):
        for v in obj:
            hit = find_key(v, key)
            if hit is not None:
                return hit
    return None


def fetch_prompt_hash(client):
    """G3：role_contract_prompt_hash 当场动态读（RPC task.contract_get 权威；
    回落 CLI task prompt 输出的 CW_AUTHORITY_CONTEXT 解析）。禁硬编码。"""
    try:
        resp = client.call("task.contract_get", {"task_id": TASK_ID, "role": ROLE})
        if isinstance(resp, dict):
            for c in (resp.get("contracts") or []):
                if c.get("role") == ROLE and c.get("skill_id"):
                    return {
                        "source": "rpc:task.contract_get",
                        "skill_id": c["skill_id"],
                        "skill_version": c.get("skill_version", ""),
                        "prompt_hash": c.get("prompt_hash", ""),
                        "raw": sanitize(c, ""),
                    }
    except Exception as exc:  # noqa: BLE001
        wj("04b_contract_get_fallback.json", {
            "rpc_error": {"type": type(exc).__name__, "message": str(exc)[:500]},
            "generated_at_utc": now_utc(),
        })
    p = cli(["task", "prompt", TASK_ID, "--format", "llm"])
    if p["returncode"] != 0:
        raise RuntimeError("contract hash fallback failed: " + p["stderr"][:400])
    m = re.search(r'"role_contract_prompt_hash"\s*:\s*"([^"]+)"', p["stdout"])
    mh = re.search(r'"role_contract_hash"\s*:\s*"([^"]+)"', p["stdout"])
    if not m:
        raise RuntimeError("role_contract_prompt_hash not found in prompt bundle")
    return {
        "source": "cli:task.prompt(llm)",
        "skill_id": "none",
        "skill_version": "",
        "prompt_hash": m.group(1),
        "role_contract_hash": mh.group(1) if mh else "",
    }


def main() -> int:
    EV.mkdir(parents=True, exist_ok=True)
    client = HttpDaemonRpcClient()
    receipt = {
        "task_id": TASK_ID, "step_id": STEP_ID, "dispatch_id": DISPATCH_ID,
        "assignment_id": ASSIGNMENT_ID,
        "generated_at_utc": now_utc(),
        "identity": {k: IDENTITY[k] for k in FIVE},
        "lease_scope_requested": LEASE_ROLE,
        "raw_lease_token_in_evidence": False,
        "work_record": WORK_RECORD,
        "authority_rechecks": [],
    }
    tok = ""
    fencing = None
    lease_id = ""
    lease_channel = ""
    claim_info = {}
    rc = 0
    try:
        # ── 0. mutation recheck（候选树/主仓/模块/被测技能/目标未存在）──────────
        rc_g, head, _ = git(["rev-parse", "HEAD"])
        rc_b, branch, _ = git(["branch", "--show-current"])
        rc_s, status_raw, _ = git(["status", "--porcelain"])
        cand_tracked_dirty = [ln for ln in status_raw.splitlines()
                              if ln.strip() and not ln.startswith("??")]
        mc_g, mc_status, _ = git(["status", "--porcelain"], cwd=CANONICAL)
        main_tracked_dirty = [ln for ln in mc_status.splitlines()
                              if ln.strip() and not ln.startswith("??")]
        mod_sha = sha256_file(CAND / "scripts/task_entry_policy.py")
        mod_lines = len((CAND / "scripts/task_entry_policy.py").read_bytes().splitlines())
        skill_sha = sha256_file(CAND / ".agents/skills/cw-task-query/SKILL.md")
        skill_lines = len((CAND / ".agents/skills/cw-task-query/SKILL.md")
                          .read_bytes().splitlines())
        loop_skill_dir = CAND / ".agents/skills/cw-task-loop"
        mutation = {
            "cand_head": head, "expected_head": BASELINE_COMMIT,
            "cand_head_match": head == BASELINE_COMMIT,
            "cand_branch": branch, "expected_branch": BRANCH,
            "cand_branch_match": branch == BRANCH,
            "cand_tracked_dirty": cand_tracked_dirty,
            "cand_tracked_clean": not cand_tracked_dirty,
            "main_tracked_dirty": main_tracked_dirty,
            "main_tracked_clean": not main_tracked_dirty,
            "e01_module_sha256": mod_sha, "e01_module_sha256_match": mod_sha == E01_MODULE_SHA,
            "e01_module_lines": mod_lines, "expected_e01_module_lines": 820,
            "skill_sha256": skill_sha, "skill_sha256_match": skill_sha == SKILL_SHA,
            "skill_lines": skill_lines, "expected_skill_lines": 111,
            "target_file_absent_pre_claim": not (CAND / TARGET_FILE).exists(),
            "target_file_rel": TARGET_FILE,
            "legacy_loop_skill_dir_present": loop_skill_dir.is_dir(),
            "git_status_raw": status_raw,
        }
        receipt["mutation_recheck"] = mutation
        gates_recheck_ok = (mutation["cand_head_match"] and mutation["cand_branch_match"]
                            and mutation["cand_tracked_clean"]
                            and mutation["e01_module_sha256_match"] and mod_lines == 820
                            and mutation["skill_sha256_match"] and skill_lines == 111
                            and mutation["target_file_absent_pre_claim"])
        if not gates_recheck_ok:
            raise RuntimeError("mutation recheck failed: %s"
                               % json.dumps(mutation, ensure_ascii=False))
        wj("04_candidate_tree_info.json", mutation)
        print("MUTATION_RECHECK_OK", flush=True)

        # ── 1. task.next_action 权威复读（写前硬核）────────────────────────────
        # E01-T 教训（勿携 ws）与现行 daemon 契约冲突：不带 ws 返回结构化
        # invalid_params（见 90_driver_error.json 首败原件）；E03-I 同 ws 先例
        # 今日成功且未触发 E_PRINCIPAL_WORKSPACE_FORBIDDEN，按现行契约携带 exact ws。
        proj = client.call("task.next_action", {
            "task_id": TASK_ID, "workspace_instance_id": WORKSPACE_INSTANCE_ID})
        tc = proj.get("task_contract") or {}
        rc_contract = proj.get("role_contract") or {}
        auth = proj.get("authorization") or {}
        asg = proj.get("assignment") or {}
        gates = {
            "task_id_match": proj.get("task_id") == TASK_ID,
            "lifecycle_open": proj.get("lifecycle_status") == "open",
            "workflow_queued": proj.get("workflow_status") == "queued",
            "decision_ready": proj.get("decision") == "READY",
            "action_claim": proj.get("action") == "CLAIM",
            "next_action_claim_current_step": proj.get("next_action") == "claim_current_step",
            "step_id_match": proj.get("step_id") == STEP_ID,
            "contract_id": tc.get("id") == CONTRACT_ID,
            "contract_hash_match": tc.get("hash") == EXPECTED_CONTRACT_HASH,
            "role_contract_id": rc_contract.get("id") == ROLE_CONTRACT_ID,
            "role_contract_skill_id_none": rc_contract.get("skill_id") == "none",
            "lease_role_implementer": auth.get("lease_role") == "implementer",
            "lease_required": bool(auth.get("lease_required")),
            "fencing_required": bool(auth.get("fencing_required")),
            "assignment_id_match": asg.get("assignment_id") == ASSIGNMENT_ID,
            "assignment_queued": asg.get("status") == "queued",
            "assignment_holder_empty": not (asg.get("holder_session_id") or ""),
            "no_blocking": not (proj.get("blocking_reasons")
                                or proj.get("blocking_conditions")),
        }
        bad = [k for k, v in gates.items() if not v]
        if bad:
            raise RuntimeError("pre-claim authority gates failed: %s -> %s"
                               % (bad, json.dumps(proj, ensure_ascii=False)[:800]))
        receipt["authority_rechecks"].append({
            "phase": "pre_claim", "verified": True, "gates": gates,
            "task_contract": {k: tc.get(k) for k in ("id", "revision", "hash")},
            "role_contract": {k: rc_contract.get(k) for k in
                              ("id", "revision_id", "revision", "hash", "skill_id")},
            "lease_role": auth.get("lease_role"),
            "step_id": proj.get("step_id"),
        })
        wj("01_projection_pre_claim.json", proj)
        wt("01b_projection_pre_claim_cli.txt", json.dumps(
            cli(["task", "next-action", TASK_ID, "--json"]), ensure_ascii=False, indent=1))
        wt("02_task_show_baseline.txt", cli(["task", "show", TASK_ID])["stdout"])
        wt("03_contract_show.txt", cli(["task", "contract-show", TASK_ID])["stdout"])
        wj("14b_assignment_pre_claim.json",
           cli(["task", "assignment-status", TASK_ID, "--json"]))
        wj("14c_lease_pre_claim.json", cli(["lease", "status", TASK_ID, "--json"]))
        print("PRE_CLAIM_GATES_OK", flush=True)

        # ── 2. agent.register（幂等）──────────────────────────────────────────
        reg = client.call("agent.register", {
            "agent_id": AGENT_ID,
            "agent_name": "E03-T cw-task-query behavior-test executor (dispatch D-E03T-EXEC-001)",
            "capabilities": ["cw-executor-e03t-query-tests"],
            "identity": IDENTITY,
        })
        receipt["register"] = {k: reg.get(k) for k in FIVE + ("status",)}
        wj("05_identity_register_receipt.json", receipt)
        print("REGISTER:", json.dumps(receipt["register"], ensure_ascii=False), flush=True)

        # ── 3. contract_claim 动态读（G3：hash 当场读，禁硬编码）──────────────
        contract_claim_src = fetch_prompt_hash(client)
        if contract_claim_src.get("skill_id") != "none":
            raise RuntimeError("contract skill_id != none: %s" % contract_claim_src)
        contract_claim = {
            "skill_id": contract_claim_src["skill_id"],
            "skill_version": contract_claim_src.get("skill_version", ""),
            "prompt_hash": contract_claim_src.get("prompt_hash", ""),
        }
        receipt["contract_claim_source"] = {
            "source": contract_claim_src["source"],
            "skill_id": contract_claim["skill_id"],
            "prompt_hash": contract_claim["prompt_hash"],
        }
        wj("06_contract_claim_dynamic.json", receipt["contract_claim_source"])
        print("CONTRACT_CLAIM:", json.dumps(receipt["contract_claim_source"],
                                            ensure_ascii=False), flush=True)

        # ── 4. lease.acquire（implementer 主路径；失败回落 executor）──────────
        try:
            lease = client.call("lease.acquire", {
                "task_id": TASK_ID, "role": LEASE_ROLE, "ttl_seconds": 3600,
                "identity": IDENTITY})
            lease_channel = LEASE_ROLE
        except Exception as exc:  # noqa: BLE001  回落 executor 作用域（E01-T/E02-I 同款）
            receipt["lease_implementer_error"] = {
                "type": type(exc).__name__, "message": sanitize(str(exc), "")[:400]}
            lease = client.call("lease.acquire", {
                "task_id": TASK_ID, "role": "executor", "ttl_seconds": 3600,
                "identity": IDENTITY})
            lease_channel = "executor"
        tok = lease.get("token") or lease.get("lease_token") or ""
        if not tok:
            raise RuntimeError("lease.acquire no token keys=%s" % sorted(lease.keys()))
        fencing = lease.get("fencing_counter")
        lease_id = lease.get("lease_id") or ""
        receipt["lease_acquire"] = {"channel": lease_channel, "lease_id": lease_id,
                                    "role": lease.get("role"), "fencing_counter": fencing,
                                    "expires_at": lease.get("expires_at"),
                                    "status": "acquired", "token_hash": token_hash(tok)}
        wj("15_lease_acquire.json", receipt["lease_acquire"])
        print("LEASE_ACQUIRED:", json.dumps(receipt["lease_acquire"], ensure_ascii=False),
              flush=True)

        # ── 5. task.claim（RPC 主路径；失败回落 CLI task next）────────────────
        claim = None
        claim_channel = ""
        try:
            claim = client.call("task.claim", {
                "task_id": TASK_ID, "agent_session_id": SESSION_ID,
                "identity": IDENTITY, "lease_token": tok, "fencing_counter": fencing,
                "contract_claim": contract_claim})
            claim_channel = "rpc task.claim"
        except Exception as exc:  # noqa: BLE001  回落 CLI task next（E01-I/E01-T 同款路径）
            receipt["claim_rpc_error"] = {"type": type(exc).__name__,
                                          "message": sanitize(str(exc), tok)[:500]}
            nxt = cli(["task", "next", TASK_ID, "--agent-id", AGENT_ID,
                       "--session-id", SESSION_ID, "--model-id", MODEL_ID,
                       "--role", ROLE, "--agent-instance-id", INSTANCE_ID])
            parsed = {}
            if nxt["returncode"] == 0:
                try:
                    parsed = json.loads(nxt["stdout"])
                except Exception:  # noqa: BLE001
                    parsed = {}
            claim = {"cli": {k: nxt[k] for k in ("argv", "returncode", "stderr")},
                     "parsed": sanitize(parsed, tok), "channel": "cli task next"}
            claim_channel = "cli task next"
        # claim 成功判定以投影为准（双通道一致口径）
        proj2 = client.call("task.next_action", {
            "task_id": TASK_ID, "workspace_instance_id": WORKSPACE_INSTANCE_ID})
        asg2 = proj2.get("assignment") or {}
        claim_ok = (proj2.get("lifecycle_status") == "in_progress"
                    and asg2.get("status") == "claimed"
                    and (asg2.get("holder_session_id") or "") == SESSION_ID)
        if not claim_ok:
            raise RuntimeError("claim not confirmed by projection: %s"
                               % json.dumps(sanitize(proj2, tok), ensure_ascii=False)[:800])
        step_from_claim = (claim.get("step_id")
                           if isinstance(claim, dict) and claim.get("step_id") else None)
        claim_info = {
            "channel": claim_channel,
            "task_id": TASK_ID, "step_id": step_from_claim or proj2.get("step_id"),
            "status": proj2.get("lifecycle_status"),
            "assignment_id": asg2.get("assignment_id"),
            "assignment_status": asg2.get("status"),
            "holder_session_id": asg2.get("holder_session_id"),
            "claim_response": sanitize(claim, tok),
        }
        receipt["claim"] = claim_info
        wj("10_claim_receipt.json", receipt)
        print("CLAIMED:", json.dumps(
            {k: claim_info[k] for k in ("channel", "task_id", "step_id", "assignment_id",
                                        "assignment_status")}, ensure_ascii=False),
            flush=True)

        # ── 6. post-claim events 读回 ─────────────────────────────────────────
        events = client.call("task.events", {"task_id": TASK_ID})
        ev_list = events.get("events") or [] if isinstance(events, dict) else []
        wj("10b_events_after_claim.json", {
            "task_id": TASK_ID, "events_total": len(ev_list),
            "session_in_events_blob": SESSION_ID in json.dumps(events, ensure_ascii=False),
            "events_tail": [{k: e.get(k) for k in ("event_id", "reason_code", "role",
                                                   "session", "from", "to", "request_id")}
                            for e in ev_list[-8:]]})
        print("CLAIM_RECEIPT_SAVED", flush=True)
        return 0
    except Exception as exc:  # noqa: BLE001  fail-closed 保全原件
        receipt["error"] = {"type": type(exc).__name__, "message": sanitize(str(exc), tok)[:1500]}
        wj("90_driver_error.json", receipt)
        print("DRIVER_ERROR:", json.dumps(receipt["error"], ensure_ascii=False), flush=True)
        rc = 1
    finally:
        if tok:
            try:
                rel = client.call("lease.release", {
                    "task_id": TASK_ID, "role": lease_channel or LEASE_ROLE,
                    "token": tok, "identity": IDENTITY})
                wj("40a_lease_release_receipt_claim_phase.json", {
                    "task_id": TASK_ID, "lease_id": rel.get("lease_id") or lease_id,
                    "role": rel.get("role"), "fencing_counter": rel.get("fencing_counter"),
                    "status": rel.get("status"), "released_at": rel.get("released_at"),
                    "token_hash": token_hash(tok),
                    "phase": "claim-phase-release（实现棒续走前净释放；补全棒按同身份"
                             "新租约 fencing 递增续走，E01-T attempt1/E03-I 同款先例）",
                })
                print("LEASE_RELEASED:", lease_id, flush=True)
            except Exception as exc:  # noqa: BLE001
                wj("40a_lease_release_error.json", {
                    "error": {"type": type(exc).__name__,
                              "message": sanitize(str(exc), tok)[:600]},
                    "lease_id": lease_id})
                print("LEASE_RELEASE_ERROR:", type(exc).__name__, flush=True)
                rc = 1
        try:
            proj_f = client.call("task.next_action", {
                "task_id": TASK_ID, "workspace_instance_id": WORKSPACE_INSTANCE_ID})
            wj("41_projection_after_release.json", proj_f)
            print("FINAL_PROJ:", json.dumps({k: proj_f.get(k) for k in (
                "lifecycle_status", "workflow_status", "current_role", "next_role",
                "next_action", "decision", "action", "step_id", "assignment_status")},
                ensure_ascii=False), flush=True)
        except Exception as exc:  # noqa: BLE001
            print("FINAL_PROJ_ERROR:", type(exc).__name__, str(exc)[:300], flush=True)
        receipt["released"] = bool(tok)
        receipt["claim"] = receipt.get("claim") or claim_info
        wj("11_driver_final_receipt.json", receipt)
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
