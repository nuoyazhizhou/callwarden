# -*- coding: utf-8 -*-
"""R6 Tester 验取证言脚本：隔离 daemon 实跑 task_handoff 正例/负例（AC-R6-1/2/3）。

派工：REQ15-GOVHANDOFF-R6-IMPLEMENT-70a50884 / T-1797389604188-70a50884
执行树：C:/Users/wanpi/.codex/worktrees/r6-70a50884-tester/callwarden（HEAD 52c7073c，只读复用）
daemon 二进制：只读使用（见 manifest 偏差声明），经 _w3_harness 私有副本 spawn。

产出（全部落证据根）：
  logs/r6_handoff_result.json   机器可读回执（token 脱敏）
  logs/r6_handoff_run.log       控制台原文（stdout/stderr 合并）
数据根：临时目录，关停后归档副本到 evidence_root/daemon_data_root_archive/，原目录删除。

安全纪律：
- lease token 只驻进程内存（argv/变量），任何输出/JSON/日志只记 present + 长度。
- 不触共享 daemon（127.0.0.1:6374）与生产库；隔离 daemon 绑定 127.0.0.1:0 随机端口。
"""

import asyncio
import hashlib
import json
import os
import re
import shutil
import sys
import tempfile
import time
import traceback
import uuid

TESTER_TREE = r"C:/Users/wanpi/.codex/worktrees/r6-70a50884-tester/callwarden"
EVIDENCE_ROOT = r"C:/Users/wanpi/req15-r6-impl-20261225/evidence/T-1797389604188-70a50884/tester"
RUN_REVISION = "52c7073c63842886839e4a545ad5461aec7354ab"
BASE_REVISION = "fc5c542de6a7ac4de0edff89e46ed5b4e96ac0dc"

# 强制 `import callwarden` 解析到 tester 例外树（worktree 根目录名即 callwarden，
# 父目录才需上 sys.path；site-packages 的 editable install 指向 canonical 主仓
# C:/git_work/callwarden（基线，无 task_handoff），必须用 shim 覆盖——
# 同 tests/test_cli_084_http_rpc.py 的自包含 shim 模式）。
import types  # noqa: E402

_pkg = types.ModuleType("callwarden")
_pkg.__path__ = [TESTER_TREE]
_pkg.__package__ = "callwarden"
sys.modules["callwarden"] = _pkg

sys.path.insert(0, TESTER_TREE)
sys.path.insert(0, os.path.join(TESTER_TREE, "tests"))

os.environ["CW_TEST_MODE"] = "1"
os.environ["CW_DAEMON_MODE"] = "enterprise"
os.environ["CW_DAEMON_TRANSPORT"] = "http"
os.environ["CW_DAEMON_AUTOSTART_WINDOW"] = "0"
# 二进制只读使用：canonical 主仓 release 产物（fc5c542d 构建）。R6 候选相对基线的
# Rust 侧 diff 仅 route_matrix.rs +1 行 ToolRoute 镜像（task.handoff RPC handler
# 零改动），等价性证明见 evidence manifest 偏差声明。
os.environ["CW_DAEMON_BIN"] = r"C:/git_work/callwarden/rust_ext/target/release/cw-daemon.exe"

from _w3_harness import (  # noqa: E402
    restore_w3_env,
    seed_cli_task_agent,
    seed_cli_task_authority,
    setup_w3_client,
)
from callwarden.server.daemon_client import HttpDaemonRpcClient, route_rpc  # noqa: E402
from callwarden.server.daemon_protocol import DaemonRemoteError  # noqa: E402

OUT = {"meta": {}, "steps": [], "positive": None, "negatives": {}, "cleanup": {}}
_T0 = time.time()


def log(msg):
    print(f"[{_T0 and int(time.time()-_T0):04d}s] {msg}", flush=True)


def redact_lease(lease):
    if not isinstance(lease, dict):
        return lease
    out = dict(lease)
    tok = out.get("token")
    if isinstance(tok, str) and tok:
        out["token"] = f"[REDACTED len={len(tok)} sha256={hashlib.sha256(tok.encode()).hexdigest()[:12]}]"
    return out


def err_code(exc):
    if isinstance(exc, DaemonRemoteError):
        return exc.code or ""
    m = re.search(r"(E_[A-Z0-9_]+)", str(exc))
    return m.group(1) if m else f"<no-code>: {type(exc).__name__}"


def step(name, ok, detail):
    OUT["steps"].append({"step": name, "ok": bool(ok), "detail": detail})
    log(f"{'OK ' if ok else 'FAIL'} {name}: {detail}")


ROLE_CONTRACTS = [
    {
        "role": "executor",
        "skill_id": "none",
        "skill_version": "",
        "prompt_template_id": "cw.aprime.executor.startup.v1",
        "prompt_hash": "sha256:59A459F7786097C671D48FBEEC6E361C12D7A95BDEC4E3722169D68D5D6A73F6",
        "allowed_paths": "task-card scoped paths only",
        "forbidden_paths": "task.apply; task.close; task.supersede",
        "commands": "task.next_action; task.claim; task.report",
        "acceptance_checks": "tests; evidence manifest/hash",
        "required_evidence": "implementation plan; test output",
        "handoff_to": "reviewer",
    },
    {
        "role": "reviewer",
        "skill_id": "none",
        "skill_version": "",
        "prompt_template_id": "cw.aprime.reviewer.startup.v1",
        "prompt_hash": "sha256:6415033D8F134392DE16FCA130BFB762CB6C70D9F466C770EC18A20FC4CE139E",
        "allowed_paths": "read-only review",
        "forbidden_paths": "task.apply; task.close",
        "commands": "task.report; task.handoff",
        "acceptance_checks": "verdict with findings",
        "required_evidence": "fresh-run review notes",
        "handoff_to": "adjudicator",
    },
    {
        "role": "adjudicator",
        "skill_id": "none",
        "skill_version": "",
        "prompt_template_id": "cw.aprime.adjudicator.startup.v1",
        "prompt_hash": "sha256:42A5F1DEFA81008B009058C1BAF5D1A14B3EF4521E291B7B55C19BB473A77C3E",
        "allowed_paths": "task.apply; task.close",
        "forbidden_paths": "scope expansion",
        "commands": "task.apply; task.close",
        "acceptance_checks": "final independent review",
        "required_evidence": "apply/close decision",
        "handoff_to": "complete",
    },
]


def norm_tool_result(res):
    """FastMCP.call_tool 返回值归一化：提取 (is_error, text)。"""
    if isinstance(res, (list, tuple)):
        texts = [getattr(i, "text", "") or str(i) for i in res]
    else:
        texts = [str(res)]
    joined = "\n".join(texts)
    for t in texts:
        try:
            obj = json.loads(t)
        except (ValueError, TypeError):
            continue
        if isinstance(obj, dict) and (obj.get("error") or obj.get("success") is False):
            return True, joined
    return False, joined


def main():
    import socket

    tmp = tempfile.mkdtemp(prefix="cw_r6_tester_")
    ws_root = os.path.join(tmp, "ws_root")
    os.makedirs(ws_root, exist_ok=True)
    proc = None
    prev_cwd = os.getcwd()
    bin_path = os.environ["CW_DAEMON_BIN"]
    with open(bin_path, "rb") as f:
        bin_sha = hashlib.sha256(f.read()).hexdigest()
    OUT["meta"] = {
        "run_revision": RUN_REVISION,
        "base_revision": BASE_REVISION,
        "tester_tree": TESTER_TREE,
        "daemon_binary": bin_path,
        "daemon_binary_sha256": bin_sha,
        "binary_note": "canonical 主仓 release 产物（基线 fc5c542d 构建）；候选 Rust diff 仅 route_matrix 镜像行，task.handoff handler 零改动",
        "started_at": time.strftime("%Y-%m-%d %H:%M:%S %z"),
    }
    log(f"data_root={tmp}")
    log(f"daemon_bin={bin_path} sha256={bin_sha[:16]}...")
    try:
        client, inst, endpoint, proc = setup_w3_client(tmp, ws_root, ws_id=1)
        if client is None:
            raise RuntimeError("隔离 daemon 前置不可用（二进制/PKI/端口）")
        OUT["meta"]["endpoint"] = endpoint
        OUT["meta"]["daemon_pid"] = proc.pid
        log(f"isolated daemon pid={proc.pid} endpoint={endpoint}")

        # route_rpc / MCP 工具等价路径：单例显式绑定隔离 daemon（endpoint+manifest）。
        # 禁止依赖 env 发现——discover() 无显式 endpoint 时读真实 HOME manifest，
        # 会命中生产 daemon（127.0.0.1:6374）或触发 autostart（本轮 attempt2 实证）。
        os.environ["CW_DAEMON_HTTP_ENDPOINT"] = endpoint  # 兜底记录，不作为主绑定
        man_dir = os.path.join(tmp, "userhome", ".callwarden")
        man_file = next(
            os.path.join(man_dir, f) for f in os.listdir(man_dir)
            if f.startswith("http-daemon.") and f.endswith(".manifest.json")
        )
        from callwarden.config import get_http_authority_id
        HttpDaemonRpcClient._instance = HttpDaemonRpcClient(
            endpoint=endpoint, authority_id=get_http_authority_id(),
            manifest_path=man_file,
        )
        os.chdir(ws_root)
        OUT["meta"]["singleton_manifest"] = man_file
        log(f"route_rpc singleton bound: endpoint={endpoint} manifest={os.path.basename(man_file)}")

        reg = client.call("workspace.register", {"client_view_root": ws_root})
        ws_id, ws_inst = reg["workspace_id"], reg["workspace_instance_id"]
        assert ws_inst == inst, f"workspace instance 漂移: {inst} vs {ws_inst}"
        task_db = os.path.join(tmp, "task.db")
        seed_cli_task_authority(task_db, ws_id, "r6-tester-ws", ws_root, ws_inst)
        step("workspace_authority", True, f"workspace_id={ws_id} instance={ws_inst}")

        # snapshot（task.report 必需，daemon 权威发布）
        cg_db = os.path.join(tmp, "userhome", ".callwarden", "callwarden.db")
        published = client.call("snapshot.publish", {"workspace_instance_id": ws_inst, "db_path": cg_db})
        snapshot_id = published["snapshot_id"]
        step("snapshot_publish", True, f"snapshot_id={snapshot_id}")

        # Tester 独立身份（五字段齐全，model_id 非空）
        agent_id = "wb-tester-r6-70a50884"
        agent_inst = "inst-wb-tester-r6-70a50884-20261225"
        session_id = f"sess-wb-tester-r6-70a50884-20261225-{uuid.uuid4().hex[:8]}"
        model_id = "claude-opus-4-5-20261218"
        identity = {
            "agent_id": agent_id,
            "agent_instance_id": agent_inst,
            "session_id": session_id,
            "model_id": model_id,
            "role": "executor",
        }
        reg_res = client.call("agent.register", {
            "agent_id": agent_id,
            "agent_name": "wb-tester-r6",
            "capabilities": ["code"],
            "identity": {
                **identity,
                "client_id": "workbuddy",
                "provider": "anthropic",
                "model_mode": "agent",
                "system_fingerprint": "fp-r6-tester",
                "runtime_hash": "deadbeef",
            },
        })
        seed_cli_task_agent(task_db, agent_id, instance_id=agent_inst,
                            session_id=session_id, role="executor", model_id=model_id)
        step("agent_register", True, f"agent_id={agent_id} session={session_id} model={model_id} resp_status={reg_res.get('status')}")

        # 建测试任务（1 步 implement）→ claim → report
        task_id = f"T-R6-TESTER-{uuid.uuid4().hex[:8]}"
        client.call("task.create", {
            "task_id": task_id,
            "title": "R6 tester handoff probe",
            "steps": [{"action": "实现", "target_file": "f.py"}],
            "workspace_id": ws_id,
            "workspace_instance_id": ws_inst,
            "role_contracts": ROLE_CONTRACTS,
            "identity_policy": "legacy_identity_v1",
        })
        claim = client.call("task.claim", {
            "task_id": task_id,
            "agent_session_id": session_id,
            "identity": identity,
            "contract_claim": ROLE_CONTRACTS[0],
        })
        step_id = claim.get("step_id")
        assert step_id, f"claim 未返回 step_id: {claim}"

        ev = {"task_id": task_id, "kind": "step_report_evidence", "summary": "R6 tester handoff probe evidence"}
        evidence_path = os.path.join(tmp, f"report_evidence_{task_id}.json")
        with open(evidence_path, "w", encoding="utf-8") as f:
            json.dump(ev, f, ensure_ascii=False, indent=2)
        with open(evidence_path, "rb") as f:
            evidence_hash = "sha256:" + hashlib.sha256(f.read()).hexdigest()

        report_req = f"req-r6-tester-report-{uuid.uuid4().hex[:12]}"
        report = client.call("task.report", {
            "task_id": task_id,
            "summary": "R6 tester implement step done",
            "agent_session_id": session_id,
            "success": True,
            "snapshot_id": snapshot_id,
            "evidence_path": evidence_path,
            "evidence_hash": evidence_hash,
            "step_id": step_id,
            "request_id": report_req,
        })
        status_after_report = client.call("task.status", {"task_id": task_id})["status"]
        step("create_claim_report", True,
             f"task_id={task_id} step_id={step_id} report_request_id={report_req} status={status_after_report}")
        assert status_after_report == "review", f"report 后未进 review: {status_after_report}"

        # lease.acquire（executor 作用域，真实 lease/fencing）
        lease = client.call("lease.acquire", {
            "task_id": task_id, "role": "executor", "identity": identity, "ttl_seconds": 3600.0,
        })
        token = lease["token"]
        fencing = int(lease["fencing_counter"])
        OUT["lease"] = redact_lease(lease)
        step("lease_acquire", True, f"role=executor fencing_counter={fencing} token_len={len(token)}")

        # ---- 正例：MCP 工具等价路径（FastMCP in-memory call_tool task_handoff）----
        from mcp.server.fastmcp import FastMCP
        from callwarden.server.tools import register_all

        mcp = FastMCP("r6-tester-probe")
        register_all(mcp, profile="task")

        handoff_req = f"req-r6-tester-handoff-{uuid.uuid4().hex[:12]}"
        handoff_params = {
            "task_id": task_id,
            "from_role": "executor",
            "outcome": "executor_ready_for_review",
            "next_role": "reviewer",
            "next_action": "独立复核 R6 同版复验证据",
            "reason": "MCP task_handoff 同构透传正例（Tester 隔离 daemon 实跑）",
            "independence_requirement": "required",
            "request_id": handoff_req,
            "step_id": step_id,
            "report_request_id": report_req,
            "evidence_path": evidence_path,
            "evidence_hash": evidence_hash,
            "identity": identity,
            "lease_token": token,
            "fencing_counter": fencing,
        }
        t_pos0 = time.time()
        try:
            res = asyncio.run(mcp.call_tool("task_handoff", handoff_params))
            is_err, text = norm_tool_result(res)
            OUT["positive"] = {
                "path": "FastMCP in-memory call_tool('task_handoff')",
                "request_id": handoff_req,
                "is_error": is_err,
                "elapsed_s": round(time.time() - t_pos0, 3),
                "response_text": text[:2000],
            }
            step("positive_mcp_task_handoff", not is_err, f"request_id={handoff_req} is_error={is_err}")
        except Exception as exc:  # noqa: BLE001
            OUT["positive"] = {
                "path": "FastMCP in-memory call_tool('task_handoff')",
                "request_id": handoff_req,
                "raised": type(exc).__name__,
                "code": err_code(exc),
                "elapsed_s": round(time.time() - t_pos0, 3),
                "detail": str(exc)[:800],
            }
            step("positive_mcp_task_handoff", False, f"raised {type(exc).__name__}: {err_code(exc)}")

        # 事件入账核验：task.events 可见 handoff（reason_code='handoff_structured'）
        events = client.call("task.events", {"task_id": task_id})["events"]
        handoff_events = [e for e in events
                          if "handoff" in json.dumps(e, ensure_ascii=False).lower()]
        OUT["positive"]["event_count_total"] = len(events)
        OUT["positive"]["event_reason_codes"] = [
            e.get("reason_code") or e.get("event_type") or e.get("action") or "?"
            for e in events
        ]
        OUT["positive"]["handoff_events"] = [
            {k: e.get(k) for k in tuple(e.keys())[:16]} for e in handoff_events
        ]
        status_after_handoff = client.call("task.status", {"task_id": task_id})["status"]
        OUT["positive"]["status_after_handoff"] = status_after_handoff
        step("positive_event_ledger", bool(handoff_events),
             f"events={len(events)} handoff_events={len(handoff_events)} status_after={status_after_handoff}")

        # ---- 负例 1：缺 lease_token/fencing_counter（空串/0）----
        neg1_params = dict(handoff_params)
        neg1_params["request_id"] = f"req-r6-neg1-{uuid.uuid4().hex[:12]}"
        neg1_params["lease_token"] = ""
        neg1_params["fencing_counter"] = 0
        neg1 = {"desc": "缺 lease_token（空串）+ fencing_counter=0"}
        # MCP 路径
        try:
            res = asyncio.run(mcp.call_tool("task_handoff", neg1_params))
            is_err, text = norm_tool_result(res)
            m = re.search(r"(E_[A-Z0-9_]+)", text)
            neg1["mcp"] = {"is_error": is_err, "code": m.group(1) if m else None, "text": text[:500]}
        except Exception as exc:  # noqa: BLE001
            neg1["mcp"] = {"raised": type(exc).__name__, "code": err_code(exc), "detail": str(exc)[:500]}
        # RPC 直连路径（对照错误码一致性）
        try:
            route_rpc("task.handoff", neg1_params, "PROTECTED_MUTATION")
            neg1["rpc"] = {"raised": None, "code": None, "detail": "unexpected success"}
        except DaemonRemoteError as exc:
            neg1["rpc"] = {"raised": "DaemonRemoteError", "code": exc.code, "detail": str(exc)[:500]}
        except Exception as exc:  # noqa: BLE001
            neg1["rpc"] = {"raised": type(exc).__name__, "code": err_code(exc), "detail": str(exc)[:500]}
        neg1["code_match"] = (neg1["mcp"].get("code") == neg1["rpc"].get("code")
                              and neg1["rpc"].get("code") is not None)
        OUT["negatives"]["missing_lease"] = neg1
        step("negative_missing_lease", neg1["code_match"],
             f"mcp_code={neg1['mcp'].get('code')} rpc_code={neg1['rpc'].get('code')} match={neg1['code_match']}")

        # ---- 负例 2：无效 fencing_counter（真实 token + stale counter）----
        neg2_params = dict(handoff_params)
        neg2_params["request_id"] = f"req-r6-neg2-{uuid.uuid4().hex[:12]}"
        neg2_params["fencing_counter"] = fencing + 999
        neg2 = {"desc": f"真实 lease_token + 无效 fencing_counter={fencing + 999}"}
        try:
            res = asyncio.run(mcp.call_tool("task_handoff", neg2_params))
            is_err, text = norm_tool_result(res)
            m = re.search(r"(E_[A-Z0-9_]+)", text)
            neg2["mcp"] = {"is_error": is_err, "code": m.group(1) if m else None, "text": text[:500]}
        except Exception as exc:  # noqa: BLE001
            neg2["mcp"] = {"raised": type(exc).__name__, "code": err_code(exc), "detail": str(exc)[:500]}
        try:
            route_rpc("task.handoff", neg2_params, "PROTECTED_MUTATION")
            neg2["rpc"] = {"raised": None, "code": None, "detail": "unexpected success"}
        except DaemonRemoteError as exc:
            neg2["rpc"] = {"raised": "DaemonRemoteError", "code": exc.code, "detail": str(exc)[:500]}
        except Exception as exc:  # noqa: BLE001
            neg2["rpc"] = {"raised": type(exc).__name__, "code": err_code(exc), "detail": str(exc)[:500]}
        neg2["code_match"] = (neg2["mcp"].get("code") == neg2["rpc"].get("code")
                              and neg2["rpc"].get("code") is not None)
        OUT["negatives"]["invalid_fencing"] = neg2
        step("negative_invalid_fencing", neg2["code_match"],
             f"mcp_code={neg2['mcp'].get('code')} rpc_code={neg2['rpc'].get('code')} match={neg2['code_match']}")

        # 负例后状态/事件不变（零写入）
        status_after_neg = client.call("task.status", {"task_id": task_id})["status"]
        events_after_neg = client.call("task.events", {"task_id": task_id})["events"]
        OUT["negatives"]["zero_mutation_check"] = {
            "status_after_neg": status_after_neg,
            "status_unchanged": status_after_neg == OUT["positive"]["status_after_handoff"],
            "event_count_after_neg": len(events_after_neg),
            "event_count_unchanged": len(events_after_neg) == len(events),
        }
        step("negative_zero_mutation",
             OUT["negatives"]["zero_mutation_check"]["status_unchanged"]
             and OUT["negatives"]["zero_mutation_check"]["event_count_unchanged"],
             f"status={status_after_neg} events={len(events_after_neg)}")

        # lease 释放（尽力；handoff 后可能已消费）
        try:
            client.call("lease.release", {
                "task_id": task_id, "role": "executor", "token": token, "identity": identity,
            })
            OUT["lease_release"] = "released"
        except Exception as exc:  # noqa: BLE001
            OUT["lease_release"] = f"not_released ({type(exc).__name__}: {err_code(exc)})"

    except Exception as exc:  # noqa: BLE001
        OUT["fatal"] = f"{type(exc).__name__}: {exc}"
        OUT["fatal_traceback"] = traceback.format_exc()[-3000:]
        log(f"FATAL: {type(exc).__name__}: {exc}")
    finally:
        # 关停隔离 daemon 并确认 PID 终止
        if proc is not None:
            try:
                proc.terminate()
                try:
                    rc = proc.wait(timeout=10)
                except Exception:  # noqa: BLE001
                    proc.kill()
                    rc = proc.wait(timeout=10)
                alive_after = proc.poll()
                OUT["cleanup"] = {
                    "daemon_pid": proc.pid,
                    "terminate_rc": rc,
                    "poll_after": alive_after,
                    "confirmed_dead": alive_after is not None,
                }
                log(f"daemon pid={proc.pid} terminated rc={rc} poll={alive_after}")
            except Exception as exc:  # noqa: BLE001
                OUT["cleanup"] = {"error": f"{type(exc).__name__}: {exc}"}
            # 归档数据根到证据根（保留副本），再删临时目录
            try:
                archive = os.path.join(EVIDENCE_ROOT, "daemon_data_root_archive")
                if os.path.isdir(archive):
                    shutil.rmtree(archive)
                shutil.copytree(tmp, archive,
                                ignore=shutil.ignore_patterns("*.db-shm", "*.db-wal"))
                OUT["cleanup"]["data_root_archive"] = archive
                OUT["cleanup"]["data_root_original"] = tmp
                shutil.rmtree(tmp, ignore_errors=True)
                log(f"data_root archived -> {archive}; tmp removed")
            except Exception as exc:  # noqa: BLE001
                OUT["cleanup"]["archive_error"] = f"{type(exc).__name__}: {exc}"
        restore_w3_env()
        os.chdir(prev_cwd)

    OUT["meta"]["finished_at"] = time.strftime("%Y-%m-%d %H:%M:%S %z")
    out_json = os.path.join(EVIDENCE_ROOT, "logs", "r6_handoff_result.json")
    with open(out_json, "w", encoding="utf-8") as f:
        json.dump(OUT, f, ensure_ascii=False, indent=2)
    log(f"result json -> {out_json}")
    ok = (OUT.get("positive") or {}).get("is_error") is False and all(s["ok"] for s in OUT["steps"])
    log(f"OVERALL: {'PASS' if ok else 'CHECK-FAILURES-PRESENT'}")
    return 0 if ok else 2


if __name__ == "__main__":
    sys.exit(main())
