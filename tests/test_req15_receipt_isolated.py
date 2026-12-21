r"""REQ15 R2-PROOF 隔离测试驱动（AC-R3 · T-1797864828702-a6f7dd2b ·
S-1797864869556-c8155c80 · dispatch REQ15-R2-PROOF-a6f7dd2b）。

全程启动真实 `cw-daemon.exe`（隔离临时数据目录 + task DB），HTTPS + mTLS
（`HttpDaemonRpcClient`，ADR-002 单轨）进程级 RPC 往返验证，**禁 mock**；
没有隔离配置（daemon 二进制 / PKI / 端口前置缺失）时 `pytest.skip`，
绝不访问真实端点；正式验收环境前置齐备时全部实跑不得跳过。

覆盖（frozen/r2/gates.json）：
- R2-PROOF-3（G3）：HTTP 外层 id 同/异 × 业务键同/异 × 缓存冷/热 × 重启，
  实际越过外层去重窗口证明进入业务去重（handoff 账本级重放 replayed=true
  原回执 + 零增量；report 内存业务去重独立于 HTTP 层）；同外层 id 篡改
  params 拒绝（E_REQUEST_ID_REUSE_MISMATCH）；错身份（session 不一致）；
  冷启动不存在 step 确定性拒绝；拒绝后 status/task_events/action_identities
  零改动；http_dedup 旧 schema（无 status 列）版本兼容迁移后幂等重放。
- R2-PROOF-5（G5）：界线任务（首个 Chain apply 懒式落账 workspace 界线，
  grace 不验证据）→ 主体任务 report 钉扎（R2 归档）→ verdict.submit →
  reviewer_pass / adjudicator_accepted 正式交接 → task.apply（Gate 相实读
  归档证据）→ task.close（复核 apply 留存 basis）。两窗口（最后交接至
  apply、apply 至恢复 close）各做缺失与替换反例 + 正例 + 合法删除候选
  对照 + 缺交接反例 + 漂移对照。
"""

import hashlib
import json
import math
import os
import shutil
import sqlite3
import sys
import tempfile
import time

import pytest

from callwarden.config import get_http_authority_id
from callwarden.server.daemon_client import (
    DaemonUnavailableError,
    HttpDaemonRpcClient,
)
from callwarden.server.daemon_protocol import DaemonRemoteError
from _w3_harness import (
    find_daemon_binary,
    restore_w3_env,
    seed_cli_task_agent,
    seed_cli_task_authority,
    setup_w3_client,
    spawn_isolated_daemon,
    wait_manifest,
)

pytestmark = pytest.mark.skipif(
    sys.platform != "win32",
    reason="进程级 REQ15 R2-PROOF round-trip 需要 Windows 隔离 daemon",
)


# ----------------------------------------------------------------------
# 身份（executor / reviewer / adjudicator 三角色独立，满足跨角色独立性）
# ----------------------------------------------------------------------

def _identity(agent_id: str, session: str, role: str) -> dict:
    return {
        "agent_id": agent_id,
        "agent_instance_id": f"inst-{agent_id}",
        "session_id": session,
        "model_id": f"model-{role}",
        "role": role,
    }


def _executor_identity(session: str = "sess-impl") -> dict:
    return _identity("agent-req15-impl", session, "executor")


def _reviewer_identity(session: str = "sess-rev") -> dict:
    return _identity("agent-req15-rev", session, "reviewer")


def _adjudicator_identity(session: str = "sess-adj") -> dict:
    return _identity("agent-req15-adj", session, "adjudicator")


# GATE-1A：task.create 携带非空 role_contracts（frozen spec §13.3）。
# 三角色齐备是 bootstrap 前置（precondition_role_sources）。
_CHILD_ROLE_CONTRACTS = [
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


# ----------------------------------------------------------------------
# module 级隔离 daemon（G3 常规矩阵 + G5 两窗口共用同一 workspace）
# ----------------------------------------------------------------------

@pytest.fixture(scope="module")
def w3_env():
    """启动隔离 HTTPS daemon，返回权威栈 dict；前置缺失归一为 skip。"""
    prev_pki = os.environ.pop("CW_PKI_DIR", None)
    tmp = tempfile.mkdtemp(prefix="cw_req15_receipt_")
    ws_root = os.path.join(tmp, "ws_root")
    proc = None
    try:
        client, _inst, _endpoint, proc = setup_w3_client(tmp, ws_root, ws_id=1)
        if client is None:
            pytest.skip("隔离 HTTPS daemon 前置不可用（二进制/PKI/端口）")
        task_db = os.path.join(tmp, "task.db")
        reg = client.call("workspace.register", {
            "name": "req15-receipt-ws", "client_view_root": ws_root,
            "description": "req15 r2-proof isolated",
        })
        ws_id = reg["workspace_id"]
        ws_inst = reg["workspace_instance_id"]
        assert isinstance(ws_id, int) and ws_id > 0, reg
        assert isinstance(ws_inst, str) and ws_inst.strip(), reg
        seed_cli_task_authority(task_db, ws_id, "req15-receipt-ws", ws_root, ws_inst)
        seed_cli_task_agent(task_db, "agent-req15-impl",
                            session_id="sess-impl", role="executor")
        cg_db = os.path.join(tmp, "userhome", ".callwarden", "callwarden.db")
        published = client.call("snapshot.publish", {
            "workspace_instance_id": ws_inst, "db_path": cg_db,
        })
        snapshot_id = published.get("snapshot_id") if isinstance(published, dict) else None
        assert isinstance(snapshot_id, str) and snapshot_id.strip(), published
        yield {
            "client": client, "tmp": tmp, "task_db": task_db,
            "ws_root": ws_root, "workspace_id": ws_id,
            "workspace_instance_id": ws_inst,
            "snapshot_id": snapshot_id, "proc": proc,
        }
    finally:
        if proc is not None and proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=10)
            except Exception:
                proc.kill()
        shutil.rmtree(tmp, ignore_errors=True)
        restore_w3_env()
        if prev_pki is not None:
            os.environ["CW_PKI_DIR"] = prev_pki


# ----------------------------------------------------------------------
# 查询 / 断言辅助
# ----------------------------------------------------------------------

def _task_status(client, task_id):
    return client.call("task.status", {"task_id": task_id})


def _events(client, task_id):
    return client.call("task.events", {"task_id": task_id})["events"]


def _count_events(client, task_id):
    return len(_events(client, task_id))


def _count_actions(task_db, task_id):
    conn = sqlite3.connect(task_db)
    try:
        return conn.execute(
            "SELECT COUNT(*) FROM action_identities WHERE task_id = ?", (task_id,)
        ).fetchone()[0]
    finally:
        conn.close()


def _assert_rejected(client, task_db, task_id, method, params, expect_code):
    """断言拒绝：返回 expect_code，且 task status / task_events / action_identities 均不变。"""
    before_status = _task_status(client, task_id)["status"]
    before_events = _count_events(client, task_id)
    before_actions = _count_actions(task_db, task_id)
    with pytest.raises(DaemonRemoteError) as exc:
        client.call(method, params)
    assert exc.value.code == expect_code, f"{method}: {exc.value}"
    assert not isinstance(exc.value, DaemonUnavailableError), "业务错误不得包装为连接故障"
    assert _task_status(client, task_id)["status"] == before_status, \
        f"状态被错误修改: {before_status} -> {_task_status(client, task_id)['status']}"
    assert _count_events(client, task_id) == before_events, "拒绝后新增了 task_event"
    assert _count_actions(task_db, task_id) == before_actions, "拒绝后写入了 action_identity"


def _write_evidence(ws_root, rel_path, content: bytes) -> str:
    """在 workspace 可信根内写证据候选原件，返回声明哈希（sha256:...）。"""
    abs_path = os.path.join(ws_root, *rel_path.split("/"))
    os.makedirs(os.path.dirname(abs_path), exist_ok=True)
    with open(abs_path, "wb") as f:
        f.write(content)
    return "sha256:" + hashlib.sha256(content).hexdigest()


def _archive_rel(task_id, declared_rel, version=1):
    """R2 钉扎归档相对路径（envelope evidence_versions[].path 的形状）。"""
    return f"evidence-archive/{task_id}/v{version}/{declared_rel}"


def _archive_abs(ws_root, task_id, declared_rel, version=1):
    return os.path.join(
        ws_root, *_archive_rel(task_id, declared_rel, version).split("/"))


def _read_basis(task_db, task_id) -> dict:
    """读 apply 留存的最新 review_chain_basis 事件。"""
    conn = sqlite3.connect(task_db)
    try:
        row = conn.execute(
            "SELECT reason FROM task_events "
            "WHERE task_id = ? AND reason_code = 'review_chain_basis' "
            "ORDER BY event_id DESC LIMIT 1", (task_id,)).fetchone()
    finally:
        conn.close()
    assert row is not None, "apply 未留存 review_chain_basis"
    return json.loads(row[0])


def _count_boundary_events(task_db) -> int:
    conn = sqlite3.connect(task_db)
    try:
        return conn.execute(
            "SELECT COUNT(*) FROM task_events WHERE reason_code = 'gov_gate_boundary'"
        ).fetchone()[0]
    finally:
        conn.close()


def _wait_past_boundary_second(task_db, margin: float = 0.05) -> float:
    """跨过最新 gov_gate_boundary 事件所在秒（F1 确定性整改，测试侧）。

    根因：verdict.submit 的 submitted_at 为秒级截断（task_collab_verdict.rs
    `clock.now_secs() as f64`），而界线事件 authoritative_timestamp 为全精度；
    界线激活同一秒内提交的 verdict 满足 `submitted_at < boundary_ts`
    （task_collab_review_evidence.rs），被误判界线前走 grace——证据门禁不
    激活仍 apply 成功，正例断言 evidence_verified 随系统亚秒序波动。

    处理：等待至 floor(界线秒)+1+margin，保证其后提交的 verdict 秒级
    submitted_at 严格晚于界线全精度时间戳（grace 判定恒为假）。等待上界
    1.0+margin 秒；无界线（界线任务首链）时零等待。仅测试侧等待，不改
    生产代码、不弱化断言；相邻生产缺陷（截断粒度不一致）另行立卡。
    """
    conn = sqlite3.connect(task_db)
    try:
        row = conn.execute(
            "SELECT authoritative_timestamp FROM task_events "
            "WHERE reason_code = 'gov_gate_boundary' "
            "ORDER BY event_id DESC LIMIT 1").fetchone()
    finally:
        conn.close()
    if row is None:
        return 0.0
    deadline = math.floor(float(row[0])) + 1.0 + margin
    remaining = deadline - time.time()
    if remaining > 0:
        time.sleep(remaining)
    return max(remaining, 0.0)


# ----------------------------------------------------------------------
# G5 完整链路驱动：create→claim→report(钉扎)→reviewer lease→verdict→
# adjudicator lease→reviewer_pass handoff→[adjudicator_accepted handoff]
# ----------------------------------------------------------------------

def _drive_chain(env, task_id, tag, evidence_rel=None,
                 evidence_bytes=b"req15 controlled evidence v1\n",
                 with_adjudicator_accepted=True):
    """推进到「最后交接完成、待 apply」态；返回链路上下文。

    - 界线任务（首个 Chain apply 前）调用时 boundary 未立：report/handoff
      均 grace 不钉扎，evidence_path 仅需非空（E_REPORT_EVIDENCE_REQUIRED）；
    - 主体任务（boundary 已立）调用时 report/handoff 均走 R2 钉扎，
      evidence_path 必须是可信根内真实存在的相对路径。
    """
    client = env["client"]
    # F1 确定性整改：界线已立时先跨过界线所在秒，再驱动链路，确保
    # verdict 秒级 submitted_at 严格晚于全精度界线时间戳（否则同秒竞态
    # 误走 grace，evidence_verified 波动为 false）。界线任务链零等待。
    _wait_past_boundary_second(env["task_db"])
    if evidence_rel is None:
        evidence_rel = f"evidence/r2/{tag}.md"
    ev_hash = _write_evidence(env["ws_root"], evidence_rel, evidence_bytes)
    created = client.call("task.create", {
        "task_id": task_id, "title": f"req15-{tag}",
        "steps": [{"action": "实现", "target_file": "f.py"}],
        "workspace_id": env["workspace_id"],
        "workspace_instance_id": env["workspace_instance_id"],
        "role_contracts": _CHILD_ROLE_CONTRACTS,
        "identity_policy": "legacy_identity_v1",
    })
    proj = created["governance_projection"]
    reviewer_rc = next(
        rc for rc in proj["role_contracts"] if rc["role"] == "reviewer")
    claim = client.call("task.claim", {
        "task_id": task_id, "agent_session_id": "sess-impl",
        "identity": _executor_identity(),
        "contract_claim": _CHILD_ROLE_CONTRACTS[0],
    })
    step_id = claim["step_id"]
    assert step_id, f"claim 未返回 step_id: {claim}"
    report_request_id = f"req-{tag}-report-1"
    client.call("task.report", {
        "task_id": task_id, "summary": f"{tag} done",
        "agent_session_id": "sess-impl", "success": True,
        "snapshot_id": env["snapshot_id"],
        "evidence_path": evidence_rel, "evidence_hash": ev_hash,
        "step_id": step_id, "request_id": report_request_id,
        "identity": _executor_identity(),
    })
    assert _task_status(client, task_id)["status"] == "review"
    reviewer = _reviewer_identity()
    rl = client.call("lease.acquire", {
        "task_id": task_id, "role": "reviewer", "identity": reviewer,
        "ttl_seconds": 3600.0,
    })
    verdict = client.call("verdict.submit", {
        "task_id": task_id, "step_id": step_id,
        "contract_id": proj["contract_id"], "contract_revision": 1,
        "contract_hash": proj["contract_hash"],
        "role_contract_id": reviewer_rc["lineage_id"],
        "role_contract_revision": 1,
        "role_contract_hash": reviewer_rc["hash"],
        "snapshot_id": env["snapshot_id"],
        "view_manifest_hash": "sha256:view-manifest-req15",
        "request_id": f"req-{tag}-verdict-1",
        "phase": "blind_first_pass", "overall": "pass",
        "attestation": "independent review completed",
        "clause_results": [], "findings": [],
        "identity": reviewer,
        "lease_token": rl["token"], "fencing_counter": rl["fencing_counter"],
    })
    verdict_id = verdict.get("verdict_id")
    assert verdict_id, f"verdict.submit 未返回 verdict_id: {verdict}"
    adjudicator = _adjudicator_identity()
    al = client.call("lease.acquire", {
        "task_id": task_id, "role": "adjudicator", "identity": adjudicator,
        "ttl_seconds": 3600.0,
    })
    vp = client.call("task.handoff", {
        "task_id": task_id, "from_role": "reviewer", "outcome": "reviewer_pass",
        "next_role": "adjudicator", "next_action": "adjudicate",
        "reason": f"{tag} reviewer pass", "independence_requirement": "required",
        "request_id": f"req-{tag}-vp-1", "step_id": step_id,
        "report_request_id": report_request_id,
        "evidence_path": evidence_rel, "evidence_hash": ev_hash,
        "identity": reviewer,
        "lease_token": rl["token"], "fencing_counter": rl["fencing_counter"],
    })
    assert vp["replayed"] is False, vp
    aa = None
    if with_adjudicator_accepted:
        aa = client.call("task.handoff", {
            "task_id": task_id, "from_role": "adjudicator",
            "outcome": "adjudicator_accepted", "next_role": "complete",
            "next_action": "complete_task", "reason": f"{tag} accepted",
            "independence_requirement": "not_applicable",
            "request_id": f"req-{tag}-aa-1", "step_id": step_id,
            "report_request_id": report_request_id,
            "evidence_path": evidence_rel, "evidence_hash": ev_hash,
            "identity": adjudicator,
            "lease_token": al["token"], "fencing_counter": al["fencing_counter"],
        })
        assert aa["replayed"] is False, aa
    return {
        "step_id": step_id, "report_request_id": report_request_id,
        "evidence_rel": evidence_rel, "evidence_hash": ev_hash,
        "reviewer": reviewer, "adjudicator": adjudicator,
        "reviewer_lease": rl, "adjudicator_lease": al,
        "verdict_id": verdict_id, "vp": vp, "aa": aa,
        "created": created,
    }


def _apply(env, task_id, ctx):
    """Chain 凭据 apply（无 verdict_waiver → 激活证据门禁）。"""
    return env["client"].call("task.apply", {
        "task_id": task_id, "reviewer": "reviewer", "identity": ctx["reviewer"],
        "lease_token": ctx["reviewer_lease"]["token"],
        "fencing_counter": ctx["reviewer_lease"]["fencing_counter"],
    })


def _close(env, task_id, ctx):
    return env["client"].call("task.close", {
        "task_id": task_id, "reviewer": "reviewer", "identity": ctx["reviewer"],
        "lease_token": ctx["reviewer_lease"]["token"],
        "fencing_counter": ctx["reviewer_lease"]["fencing_counter"],
    })


# ----------------------------------------------------------------------
# G3：HTTP 外层 id × 业务键分层重放（report / handoff 实际 HTTP 驱动）
# ----------------------------------------------------------------------

def _g3_base_task(env, task_id, tag):
    """create→claim→report，返回 (report_params, step_id)。"""
    client = env["client"]
    evidence_rel = f"evidence/g3/{tag}.md"
    ev_hash = _write_evidence(env["ws_root"], evidence_rel, b"g3 evidence bytes\n")
    client.call("task.create", {
        "task_id": task_id, "title": f"g3-{tag}",
        "steps": [{"action": "实现", "target_file": "f.py"}],
        "workspace_id": env["workspace_id"],
        "workspace_instance_id": env["workspace_instance_id"],
        "role_contracts": _CHILD_ROLE_CONTRACTS,
        "identity_policy": "legacy_identity_v1",
    })
    claim = client.call("task.claim", {
        "task_id": task_id, "agent_session_id": "sess-impl",
        "identity": _executor_identity(),
        "contract_claim": _CHILD_ROLE_CONTRACTS[0],
    })
    step_id = claim["step_id"]
    report_params = {
        "task_id": task_id, "summary": f"g3 {tag} report",
        "agent_session_id": "sess-impl", "success": True,
        "snapshot_id": env["snapshot_id"],
        "evidence_path": evidence_rel, "evidence_hash": ev_hash,
        "step_id": step_id, "request_id": f"req-{tag}-report-1",
        "identity": _executor_identity(),
    }
    return report_params, step_id


class TestG3ReportReplay:
    """task.report：HTTP 外层重放 / 业务层去重 / 篡改拒绝 / 错身份。"""

    def test_report_http_replay_same_envelope_id_zero_delta(self, w3_env):
        """S1 同外层 id（params.request_id 作 envelope id）+ 同 params →
        HTTP dedup Replay：响应与首写逐字段一致，零事件增量。"""
        client = w3_env["client"]
        task_id = "T-G3-REP-REPLAY"
        report_params, _step = _g3_base_task(w3_env, task_id, "rep-replay")
        r1 = client.call("task.report", dict(report_params))
        assert r1["status"] == "review"
        events_after_first = _count_events(client, task_id)
        r2 = client.call("task.report", dict(report_params))
        assert r2 == r1, "HTTP Replay 必须原样返回首写回执"
        assert _count_events(client, task_id) == events_after_first, \
            "HTTP 重放不得新增 task_event"

    def test_report_business_dedup_survives_new_envelope_id(self, w3_env):
        """S2 异外层 id（显式 request_id 覆盖 envelope id）+ 同业务键 →
        越过 HTTP 去重窗口后仍命中业务层内存去重：响应一致、零增量。"""
        client = w3_env["client"]
        task_id = "T-G3-REP-BIZ"
        report_params, _step = _g3_base_task(w3_env, task_id, "rep-biz")
        r1 = client.call("task.report", dict(report_params))
        events_after_first = _count_events(client, task_id)
        # envelope id 换新（HTTP 层按新 id First 放行），业务键 request_id 不变
        r2 = client.call("task.report", dict(report_params),
                         request_id="env-g3-rep-biz-2")
        # 业务重放回执：原结果字段 + event_id（首写事件）+ replayed 标记
        assert r2["replayed"] is True, "业务层去重必须以重放回执返回"
        assert r2["status"] == r1["status"], "重放回执必须核原 status"
        assert r2["request_id"] == r1["request_id"], "重放回执必须核原 request_id"
        assert r2["event_id"] > 0, "重放回执必须携带首写 event_id 供审计"
        assert _count_events(client, task_id) == events_after_first, \
            "业务去重不得新增 task_event"

    def test_report_same_request_id_tampered_params_mismatch(self, w3_env):
        """S3 同外层 id + 篡改 params → E_REQUEST_ID_REUSE_MISMATCH，零增量。"""
        client = w3_env["client"]
        task_db = w3_env["task_db"]
        task_id = "T-G3-REP-TAMPER"
        report_params, _step = _g3_base_task(w3_env, task_id, "rep-tamper")
        client.call("task.report", dict(report_params))
        tampered = dict(report_params)
        tampered["summary"] = "tampered summary"
        _assert_rejected(client, task_db, task_id, "task.report", tampered,
                         "E_REQUEST_ID_REUSE_MISMATCH")

    def test_report_session_mismatch_rejected(self, w3_env):
        """S5 agent_session_id 与 identity.session_id 不一致 →
        E_IDENTITY_SESSION_MISMATCH，零增量。"""
        client = w3_env["client"]
        task_db = w3_env["task_db"]
        task_id = "T-G3-REP-SESS"
        report_params, _step = _g3_base_task(w3_env, task_id, "rep-sess")
        mismatched = dict(report_params)
        mismatched["request_id"] = "req-rep-sess-2"
        mismatched["agent_session_id"] = "sess-other"
        _assert_rejected(client, task_db, task_id, "task.report", mismatched,
                         "E_IDENTITY_SESSION_MISMATCH")


class TestG3HandoffReplay:
    """task.handoff：账本级业务重放（replayed=true 原回执）/ 篡改拒绝 /
    冷启动不存在 step 确定性拒绝。"""

    def _handoff_params(self, env, task_id, step_id, report_request_id,
                        evidence_rel, ev_hash, request_id, lease_token,
                        fencing_counter):
        return {
            "task_id": task_id, "from_role": "executor",
            "outcome": "executor_ready_for_review", "next_role": "reviewer",
            "next_action": "review", "reason": "g3 handoff",
            "independence_requirement": "required", "request_id": request_id,
            "step_id": step_id, "report_request_id": report_request_id,
            "evidence_path": evidence_rel, "evidence_hash": ev_hash,
            "identity": _executor_identity(),
            "lease_token": lease_token, "fencing_counter": fencing_counter,
        }

    def test_handoff_ledger_business_replay_replayed_true(self, w3_env):
        """S2 异外层 id + 同业务键 → 账本级业务重放：replayed=true、
        原 event_id/status、零增量（与 HTTP Replay 的原样回执区分）。"""
        client = w3_env["client"]
        task_id = "T-G3-REPLAY"
        tag = "handoff-replay"
        report_params, step_id = _g3_base_task(w3_env, task_id, tag)
        r1_report = client.call("task.report", dict(report_params))
        la = client.call("lease.acquire", {
            "task_id": task_id, "role": "executor",
            "identity": _executor_identity(), "ttl_seconds": 3600.0,
        })
        ev_hash = report_params["evidence_hash"]
        evidence_rel = report_params["evidence_path"]
        hp = self._handoff_params(w3_env, task_id, step_id,
                                  r1_report["request_id"], evidence_rel,
                                  ev_hash, f"req-{tag}-h1",
                                  la["token"], la["fencing_counter"])
        h1 = client.call("task.handoff", dict(hp))
        assert h1["replayed"] is False
        events_after_first = _count_events(client, task_id)
        # 异 envelope id + 同业务 request_id → 穿透 HTTP 层，命中账本重放
        h2 = client.call("task.handoff", dict(hp),
                         request_id="env-g3-handoff-2")
        assert h2["replayed"] is True, "账本级业务重放必须标记 replayed"
        assert h2["event_id"] == h1["event_id"], "重放必须核原 event_id"
        assert h2["status"] == h1["status"], "重放必须核原 status"
        assert _count_events(client, task_id) == events_after_first, \
            "业务重放不得新增 task_event"

    def test_handoff_same_request_id_tampered_envelope_mismatch(self, w3_env):
        """S3 同业务 request_id + envelope 字段被篡改 →
        E_REQUEST_ID_REUSE_MISMATCH，零增量。"""
        client = w3_env["client"]
        task_db = w3_env["task_db"]
        task_id = "T-G3-H-TAMPER"
        tag = "handoff-tamper"
        report_params, step_id = _g3_base_task(w3_env, task_id, tag)
        r1_report = client.call("task.report", dict(report_params))
        la = client.call("lease.acquire", {
            "task_id": task_id, "role": "executor",
            "identity": _executor_identity(), "ttl_seconds": 3600.0,
        })
        hp = self._handoff_params(w3_env, task_id, step_id,
                                  r1_report["request_id"],
                                  report_params["evidence_path"],
                                  report_params["evidence_hash"],
                                  f"req-{tag}-h1",
                                  la["token"], la["fencing_counter"])
        client.call("task.handoff", dict(hp))
        tampered = dict(hp)
        tampered["reason"] = "tampered reason"
        _assert_rejected(client, task_db, task_id, "task.handoff", tampered,
                         "E_REQUEST_ID_REUSE_MISMATCH")

    def test_handoff_cold_unknown_step_deterministic_reject(self, w3_env):
        """S4 冷（新 request_id）+ 不存在 step → 确定性业务拒绝
        （E_HANDOFF_REPORT_PROVENANCE_MISMATCH），非连接故障、零增量。"""
        client = w3_env["client"]
        task_db = w3_env["task_db"]
        task_id = "T-G3-H-COLD"
        tag = "handoff-cold"
        report_params, step_id = _g3_base_task(w3_env, task_id, tag)
        r1_report = client.call("task.report", dict(report_params))
        la = client.call("lease.acquire", {
            "task_id": task_id, "role": "executor",
            "identity": _executor_identity(), "ttl_seconds": 3600.0,
        })
        hp = self._handoff_params(w3_env, task_id, "S-FAKE-STEP",
                                  r1_report["request_id"],
                                  report_params["evidence_path"],
                                  report_params["evidence_hash"],
                                  f"req-{tag}-h1",
                                  la["token"], la["fencing_counter"])
        _assert_rejected(client, task_db, task_id, "task.handoff", hp,
                         "E_HANDOFF_REPORT_PROVENANCE_MISMATCH")


# ----------------------------------------------------------------------
# G3：重启持久（独立 daemon：HTTP dedup 跨重启 Replay + 账本级业务重放恢复）
# ----------------------------------------------------------------------

def _respawn_daemon(data_root, old_proc):
    """kill 旧 daemon 并同 data_root 重启，返回 (client, proc)。"""
    if old_proc.poll() is None:
        old_proc.terminate()
        try:
            old_proc.wait(timeout=10)
        except Exception:
            old_proc.kill()
    bin_path = find_daemon_binary()
    assert bin_path is not None, "重启前置缺失：daemon 二进制不可用"
    proc, _ = spawn_isolated_daemon(bin_path, data_root)
    m, man_file = wait_manifest(data_root, proc)
    assert m is not None, "重启后 daemon 未落盘 manifest"
    client = HttpDaemonRpcClient(
        endpoint=m["endpoint"], authority_id=get_http_authority_id(),
        manifest_path=man_file)
    return client, proc


class TestG3RestartPersistence:
    """重启后：HTTP dedup 持久（同 id 同 params → Replay 缓存回执）；
    账本级业务重放从 ledger 恢复（内存 dedup 已冷）；冷启动确定性拒绝。"""

    def test_restart_replay_http_cached_and_ledger_business(self):
        prev_pki = os.environ.pop("CW_PKI_DIR", None)
        # module fixture 的隔离 PKI env（CW_CA_CERT 指向其 data_root）仍在：
        # pki_init 视其为"外部 CA 模式"且 CW_CA_KEY 缺失即失败，先清干净。
        os.environ.pop("CW_CA_CERT", None)
        tmp = tempfile.mkdtemp(prefix="cw_req15_restart_")
        ws_root = os.path.join(tmp, "ws_root")
        proc = None
        try:
            client, _inst, _endpoint, proc = setup_w3_client(tmp, ws_root, ws_id=1)
            if client is None:
                pytest.skip("隔离 HTTPS daemon 前置不可用（二进制/PKI/端口）")
            task_db = os.path.join(tmp, "task.db")
            reg = client.call("workspace.register", {
                "name": "req15-restart-ws", "client_view_root": ws_root,
                "description": "req15 restart persistence",
            })
            ws_id = reg["workspace_id"]
            ws_inst = reg["workspace_instance_id"]
            seed_cli_task_authority(task_db, ws_id, "req15-restart-ws",
                                    ws_root, ws_inst)
            seed_cli_task_agent(task_db, "agent-req15-impl",
                                session_id="sess-impl", role="executor")
            cg_db = os.path.join(tmp, "userhome", ".callwarden", "callwarden.db")
            published = client.call("snapshot.publish", {
                "workspace_instance_id": ws_inst, "db_path": cg_db,
            })
            snapshot_id = published["snapshot_id"]
            env = {"client": client, "task_db": task_db, "ws_root": ws_root,
                   "workspace_id": ws_id, "workspace_instance_id": ws_inst,
                   "snapshot_id": snapshot_id}

            task_id = "T-G3-RESTART"
            report_params, step_id = _g3_base_task(env, task_id, "restart")
            r1_report = client.call("task.report", dict(report_params))
            la = client.call("lease.acquire", {
                "task_id": task_id, "role": "executor",
                "identity": _executor_identity(), "ttl_seconds": 3600.0,
            })
            hp = {
                "task_id": task_id, "from_role": "executor",
                "outcome": "executor_ready_for_review", "next_role": "reviewer",
                "next_action": "review", "reason": "restart handoff",
                "independence_requirement": "required",
                "request_id": "req-restart-h1", "step_id": step_id,
                "report_request_id": r1_report["request_id"],
                "evidence_path": report_params["evidence_path"],
                "evidence_hash": report_params["evidence_hash"],
                "identity": _executor_identity(),
                "lease_token": la["token"],
                "fencing_counter": la["fencing_counter"],
            }
            h1 = client.call("task.handoff", dict(hp))
            assert h1["replayed"] is False
            reported_before = len([
                e for e in _events(client, task_id)
                if e.get("reason_code") == "reported"])
            handoff_before = _count_events(client, task_id)

            # ---- kill + respawn（同 data_root，registry/task_db/dedup 持久）----
            client, proc = _respawn_daemon(tmp, proc)

            # 冷启动后同外层 id + 同 params → HTTP dedup Replay（持久缓存）
            r2_report = client.call("task.report", dict(report_params))
            assert r2_report == r1_report, "重启后 HTTP 重放必须复用持久缓存回执"
            reported_after = len([
                e for e in _events(client, task_id)
                if e.get("reason_code") == "reported"])
            assert reported_after == reported_before, "重启重放不得重复写 reported"

            # 内存 dedup 已冷：异 envelope id + 同业务键 → 账本级业务重放恢复
            h2 = client.call("task.handoff", dict(hp),
                             request_id="env-restart-handoff-2")
            assert h2["replayed"] is True, "重启后业务重放必须从账本恢复"
            assert h2["event_id"] == h1["event_id"]
            assert _count_events(client, task_id) == handoff_before, \
                "重启后业务重放不得新增 task_event"

            # 冷启动确定性拒绝：新 request_id + 不存在 step
            bad = dict(hp)
            bad["request_id"] = "req-restart-h3-bad"
            bad["step_id"] = "S-FAKE-STEP"
            with pytest.raises(DaemonRemoteError) as exc:
                client.call("task.handoff", bad)
            assert exc.value.code == "E_HANDOFF_REPORT_PROVENANCE_MISMATCH"
            assert not isinstance(exc.value, DaemonUnavailableError)
        finally:
            if proc is not None and proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=10)
                except Exception:
                    proc.kill()
            shutil.rmtree(tmp, ignore_errors=True)
            restore_w3_env()
            if prev_pki is not None:
                os.environ["CW_PKI_DIR"] = prev_pki


# ----------------------------------------------------------------------
# G3：http_dedup 旧 schema（无 status 列）版本兼容迁移 + 幂等重放
# ----------------------------------------------------------------------

class TestDedupVersionCompat:
    """daemon 启动前把 dedup db 降级为旧 schema（无 status 列）：
    启动迁移须补列 + 按 response_json 回填 done + 清理 in_flight 残留，
    同 request_id 同 params 重放返回旧缓存响应（版本兼容不丢幂等）。"""

    def test_old_schema_migration_backfills_done_and_replays(self):
        prev_pki = os.environ.pop("CW_PKI_DIR", None)
        tmp = tempfile.mkdtemp(prefix="cw_req15_dedupmig_")
        ws_root = os.path.join(tmp, "ws_root")
        proc = None
        try:
            client, _inst, _endpoint, proc = setup_w3_client(tmp, ws_root, ws_id=1)
            if client is None:
                pytest.skip("隔离 HTTPS daemon 前置不可用（二进制/PKI/端口）")
            task_db = os.path.join(tmp, "task.db")
            reg = client.call("workspace.register", {
                "name": "req15-dedupmig-ws", "client_view_root": ws_root,
                "description": "req15 dedup version compat",
            })
            ws_id = reg["workspace_id"]
            ws_inst = reg["workspace_instance_id"]
            seed_cli_task_authority(task_db, ws_id, "req15-dedupmig-ws",
                                    ws_root, ws_inst)
            seed_cli_task_agent(task_db, "agent-req15-impl",
                                session_id="sess-impl", role="executor")
            cg_db = os.path.join(tmp, "userhome", ".callwarden", "callwarden.db")
            published = client.call("snapshot.publish", {
                "workspace_instance_id": ws_inst, "db_path": cg_db,
            })
            snapshot_id = published["snapshot_id"]

            create_params = {
                "task_id": "T-DEDUP-MIG", "title": "dedup migration",
                "steps": [{"action": "实现", "target_file": "f.py"}],
                "workspace_id": ws_id, "workspace_instance_id": ws_inst,
                "role_contracts": _CHILD_ROLE_CONTRACTS,
                "identity_policy": "legacy_identity_v1",
                "request_id": "req-dedup-mig-1",
            }
            r1 = client.call("task.create", dict(create_params))
            assert r1["status"] == "open"

            # ---- kill → 降级 dedup db 为旧 schema（无 status 列）----
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=10)
                except Exception:
                    proc.kill()
            dedup_db = os.path.join(
                tmp, "userhome", ".callwarden", "http-dedup-v1.sqlite")
            assert os.path.exists(dedup_db), "dedup db 应落盘在 manifest 目录"
            conn = sqlite3.connect(dedup_db)
            try:
                conn.executescript(
                    "CREATE TABLE http_dedup_old ("
                    " workspace_instance_id TEXT NOT NULL,"
                    " method TEXT NOT NULL,"
                    " request_id TEXT NOT NULL,"
                    " params_hash TEXT NOT NULL,"
                    " response_json TEXT,"
                    " created_at INTEGER NOT NULL,"
                    " PRIMARY KEY (workspace_instance_id, method, request_id));"
                    "INSERT INTO http_dedup_old SELECT"
                    " workspace_instance_id, method, request_id, params_hash,"
                    " response_json, created_at FROM http_dedup;"
                    "DROP TABLE http_dedup;"
                    "ALTER TABLE http_dedup_old RENAME TO http_dedup;")
                conn.commit()
                cols = [r[1] for r in conn.execute(
                    "PRAGMA table_info(http_dedup)").fetchall()]
                assert "status" not in cols, "降级后不应含 status 列"
            finally:
                conn.close()

            # ---- respawn：启动迁移（ADD COLUMN + backfill done + 清 in_flight）----
            client, proc = _respawn_daemon(tmp, proc)
            r2 = client.call("task.create", dict(create_params))
            assert r2 == r1, "旧 schema 迁移后同 request_id 同 params 必须重放旧缓存"
            conn = sqlite3.connect(task_db)
            try:
                n = conn.execute(
                    "SELECT COUNT(*) FROM tasks WHERE id = 'T-DEDUP-MIG'"
                ).fetchone()[0]
            finally:
                conn.close()
            assert n == 1, "重放不得重复创建任务"
            conn = sqlite3.connect(dedup_db)
            try:
                cols = [r[1] for r in conn.execute(
                    "PRAGMA table_info(http_dedup)").fetchall()]
                assert "status" in cols, "迁移必须补齐 status 列"
                row = conn.execute(
                    "SELECT status, response_json FROM http_dedup"
                    " WHERE request_id = 'req-dedup-mig-1'").fetchone()
                assert row is not None
                assert row[0] == "done", "旧行（response_json 非空）必须回填 done"
                assert row[1] is not None
                stale = conn.execute(
                    "SELECT COUNT(*) FROM http_dedup WHERE status = 'in_flight'"
                ).fetchone()[0]
                assert stale == 0, "启动清理必须删除崩溃残留占位行"
            finally:
                conn.close()
        finally:
            if proc is not None and proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=10)
                except Exception:
                    proc.kill()
            shutil.rmtree(tmp, ignore_errors=True)
            restore_w3_env()
            if prev_pki is not None:
                os.environ["CW_PKI_DIR"] = prev_pki


# ----------------------------------------------------------------------
# G5：两窗口（最后交接至 apply / apply 至恢复 close）证据门禁
# ----------------------------------------------------------------------

class TestG5TwoWindowEvidenceGate:
    """界线任务建 boundary（grace）→ 主体任务 report 钉扎 → 正式交接 →
    apply（Gate 相实读归档）→ close（复核 basis）。缺失/替换/缺交接/漂移
    反例 + 正例 + 合法删除候选对照；拒绝后零增量。"""

    def test_01_boundary_task_first_chain_apply_writes_boundary(self, w3_env):
        """界线任务：首个 Chain apply 懒式落账 workspace 界线（grace 不验
        证据），apply/close 绿；boundary 事件在账且唯一。"""
        client = w3_env["client"]
        task_db = w3_env["task_db"]
        task_id = "T-G5-BOUNDARY"
        ctx = _drive_chain(w3_env, task_id, "boundary")
        before_boundary = _count_boundary_events(task_db)
        res = _apply(w3_env, task_id, ctx)
        assert res["status"] == "applied", f"界线任务 grace apply 放行: {res}"
        assert _close(w3_env, task_id, ctx)["status"] == "closed"
        after_boundary = _count_boundary_events(task_db)
        assert after_boundary == before_boundary + 1, \
            "首个 Chain apply 必须恰好落账 1 条 workspace 界线"
        # 界线前 grace：basis 不声明证据校验
        basis = _read_basis(task_db, task_id)
        assert basis["mode"] == "verdict_chain"
        assert basis.get("evidence_verified") is not True, \
            "界线前 grace 不得声明 evidence_verified"

    def test_02_post_boundary_positive_apply_close_and_candidate_removed(
            self, w3_env):
        """正例 + 合法删除候选对照：主体任务 report 钉扎（归档）→ 交接 →
        删除候选原件 → apply 绿（读归档副本）→ close 绿；basis 留存
        evidence_verified=true 与两条 origin 引用。"""
        client = w3_env["client"]
        task_db = w3_env["task_db"]
        task_id = "T-G5-POS"
        ctx = _drive_chain(w3_env, task_id, "pos")
        # 合法删除候选：候选原件移除后，归档副本仍可复算（apply/close 读归档）
        candidate = os.path.join(
            w3_env["ws_root"], *ctx["evidence_rel"].split("/"))
        os.remove(candidate)
        assert not os.path.exists(candidate)
        res = _apply(w3_env, task_id, ctx)
        assert res["status"] == "applied", f"删除候选后 apply 仍须绿: {res}"
        basis = _read_basis(task_db, task_id)
        assert basis["evidence_verified"] is True, \
            "post-boundary apply 必须留存证据校验标记"
        evidence = basis["evidence"]
        origins = sorted(e["origin"] for e in evidence)
        assert origins == ["adjudicator_accepted", "reviewer_pass"], origins
        for item in evidence:
            assert item["path"] == _archive_rel(task_id, ctx["evidence_rel"]), \
                "basis 证据必须绑定归档相对路径"
            assert item["sha256"] == ctx["evidence_hash"].removeprefix("sha256:")
        assert _close(w3_env, task_id, ctx)["status"] == "closed"

    def test_03_w1_apply_missing_archive_rejected(self, w3_env):
        """W1（最后交接至 apply）缺失：apply 前删除归档副本 →
        E_REVIEW_EVIDENCE_MISSING，零增量。"""
        client = w3_env["client"]
        task_db = w3_env["task_db"]
        task_id = "T-G5-W1-MISSING"
        ctx = _drive_chain(w3_env, task_id, "w1-missing")
        archive = _archive_abs(w3_env["ws_root"], task_id, ctx["evidence_rel"])
        assert os.path.exists(archive), "report 钉扎必须已落归档副本"
        os.remove(archive)
        _assert_rejected(client, task_db, task_id, "task.apply",
                         {"task_id": task_id, "reviewer": "reviewer",
                          "identity": ctx["reviewer"],
                          "lease_token": ctx["reviewer_lease"]["token"],
                          "fencing_counter": ctx["reviewer_lease"]["fencing_counter"]},
                         "E_REVIEW_EVIDENCE_MISSING")

    def test_04_w1_apply_replaced_archive_rejected(self, w3_env):
        """W1（最后交接至 apply）替换：apply 前篡改归档副本字节 →
        E_REVIEW_EVIDENCE_HASH_MISMATCH（声明哈希与实际不符），零增量。"""
        client = w3_env["client"]
        task_db = w3_env["task_db"]
        task_id = "T-G5-W1-REPLACED"
        ctx = _drive_chain(w3_env, task_id, "w1-replaced")
        archive = _archive_abs(w3_env["ws_root"], task_id, ctx["evidence_rel"])
        with open(archive, "wb") as f:
            f.write(b"tampered archive bytes\n")
        _assert_rejected(client, task_db, task_id, "task.apply",
                         {"task_id": task_id, "reviewer": "reviewer",
                          "identity": ctx["reviewer"],
                          "lease_token": ctx["reviewer_lease"]["token"],
                          "fencing_counter": ctx["reviewer_lease"]["fencing_counter"]},
                         "E_REVIEW_EVIDENCE_HASH_MISMATCH")

    def test_05_w2_close_missing_archive_rejected(self, w3_env):
        """W2（apply 至恢复 close）缺失：apply 绿后删除归档副本 →
        close 拒 E_REVIEW_EVIDENCE_MISSING，任务保持 applied、零增量。"""
        client = w3_env["client"]
        task_db = w3_env["task_db"]
        task_id = "T-G5-W2-MISSING"
        ctx = _drive_chain(w3_env, task_id, "w2-missing")
        assert _apply(w3_env, task_id, ctx)["status"] == "applied"
        archive = _archive_abs(w3_env["ws_root"], task_id, ctx["evidence_rel"])
        os.remove(archive)
        _assert_rejected(client, task_db, task_id, "task.close",
                         {"task_id": task_id, "reviewer": "reviewer",
                          "identity": ctx["reviewer"],
                          "lease_token": ctx["reviewer_lease"]["token"],
                          "fencing_counter": ctx["reviewer_lease"]["fencing_counter"]},
                         "E_REVIEW_EVIDENCE_MISSING")

    def test_06_w2_close_replaced_archive_rejected(self, w3_env):
        """W2（apply 至恢复 close）替换：apply 绿后篡改归档副本 →
        close 拒 E_REVIEW_EVIDENCE_HASH_MISMATCH，零增量。"""
        client = w3_env["client"]
        task_db = w3_env["task_db"]
        task_id = "T-G5-W2-REPLACED"
        ctx = _drive_chain(w3_env, task_id, "w2-replaced")
        assert _apply(w3_env, task_id, ctx)["status"] == "applied"
        archive = _archive_abs(w3_env["ws_root"], task_id, ctx["evidence_rel"])
        with open(archive, "wb") as f:
            f.write(b"tampered after apply\n")
        _assert_rejected(client, task_db, task_id, "task.close",
                         {"task_id": task_id, "reviewer": "reviewer",
                          "identity": ctx["reviewer"],
                          "lease_token": ctx["reviewer_lease"]["token"],
                          "fencing_counter": ctx["reviewer_lease"]["fencing_counter"]},
                         "E_REVIEW_EVIDENCE_HASH_MISMATCH")

    def test_07_missing_adjudicator_accepted_handoff_rejected(self, w3_env):
        """缺交接：只做 reviewer_pass、缺 adjudicator_accepted → apply 拒
        E_ADJUDICATOR_ACCEPTED_HANDOFF_REQUIRED（链不完整不得落豁免分支），
        零增量。"""
        client = w3_env["client"]
        task_db = w3_env["task_db"]
        task_id = "T-G5-NO-AA"
        ctx = _drive_chain(w3_env, task_id, "no-aa",
                           with_adjudicator_accepted=False)
        assert ctx["aa"] is None
        _assert_rejected(client, task_db, task_id, "task.apply",
                         {"task_id": task_id, "reviewer": "reviewer",
                          "identity": ctx["reviewer"],
                          "lease_token": ctx["reviewer_lease"]["token"],
                          "fencing_counter": ctx["reviewer_lease"]["fencing_counter"]},
                         "E_ADJUDICATOR_ACCEPTED_HANDOFF_REQUIRED")

    def test_08_drift_same_path_new_hash_without_revision_rejected(self, w3_env):
        """漂移对照：候选原件被换 + 新哈希声明（无显式改版）→ reviewer_pass
        handoff 拒 E_EVIDENCE_DRIFT_REJECTED，零钉扎增量、零状态推进。"""
        client = w3_env["client"]
        task_db = w3_env["task_db"]
        task_id = "T-G5-DRIFT"
        tag = "drift"
        evidence_rel = f"evidence/r2/{tag}.md"
        ev_hash = _write_evidence(w3_env["ws_root"], evidence_rel,
                                  b"drift original bytes\n")
        created = client.call("task.create", {
            "task_id": task_id, "title": f"g5-{tag}",
            "steps": [{"action": "实现", "target_file": "f.py"}],
            "workspace_id": w3_env["workspace_id"],
            "workspace_instance_id": w3_env["workspace_instance_id"],
            "role_contracts": _CHILD_ROLE_CONTRACTS,
            "identity_policy": "legacy_identity_v1",
        })
        # verdict 合同参数从 governance_projection 取（与 _drive_chain 同源）
        proj = created["governance_projection"]
        reviewer_rc = next(
            rc for rc in proj["role_contracts"] if rc["role"] == "reviewer")
        claim = client.call("task.claim", {
            "task_id": task_id, "agent_session_id": "sess-impl",
            "identity": _executor_identity(),
            "contract_claim": _CHILD_ROLE_CONTRACTS[0],
        })
        step_id = claim["step_id"]
        report_request_id = f"req-{tag}-report-1"
        client.call("task.report", {
            "task_id": task_id, "summary": f"{tag} done",
            "agent_session_id": "sess-impl", "success": True,
            "snapshot_id": w3_env["snapshot_id"],
            "evidence_path": evidence_rel, "evidence_hash": ev_hash,
            "step_id": step_id, "request_id": report_request_id,
            "identity": _executor_identity(),
        })
        reviewer = _reviewer_identity()
        rl = client.call("lease.acquire", {
            "task_id": task_id, "role": "reviewer", "identity": reviewer,
            "ttl_seconds": 3600.0,
        })
        # reviewer_pass 前置：verdict.submit 持久化 pass 判决（同 _drive_chain）
        # F1 确定性整改：同秒竞态会使 reviewer_pass 交接的 R2 钉扎激活被误判
        # 界线前 grace，漂移拒绝将不再触发——verdict 前先跨过界线所在秒。
        _wait_past_boundary_second(task_db)
        client.call("verdict.submit", {
            "task_id": task_id, "step_id": step_id,
            "contract_id": proj["contract_id"], "contract_revision": 1,
            "contract_hash": proj["contract_hash"],
            "role_contract_id": reviewer_rc["lineage_id"],
            "role_contract_revision": 1,
            "role_contract_hash": reviewer_rc["hash"],
            "snapshot_id": w3_env["snapshot_id"],
            "view_manifest_hash": "sha256:view-manifest-req15",
            "request_id": f"req-{tag}-verdict-1",
            "phase": "blind_first_pass", "overall": "pass",
            "attestation": "independent review completed",
            "clause_results": [], "findings": [],
            "identity": reviewer,
            "lease_token": rl["token"], "fencing_counter": rl["fencing_counter"],
        })
        # 漂移：候选原件被换（同路径异字节），handoff 声明新哈希、无改版声明
        drifted_hash = _write_evidence(w3_env["ws_root"], evidence_rel,
                                       b"drifted bytes\n")
        assert drifted_hash != ev_hash
        hp = {
            "task_id": task_id, "from_role": "reviewer", "outcome": "reviewer_pass",
            "next_role": "adjudicator", "next_action": "adjudicate",
            "reason": "drift probe", "independence_requirement": "required",
            "request_id": f"req-{tag}-vp-1", "step_id": step_id,
            "report_request_id": report_request_id,
            "evidence_path": evidence_rel, "evidence_hash": drifted_hash,
            "identity": reviewer,
            "lease_token": rl["token"], "fencing_counter": rl["fencing_counter"],
        }
        _assert_rejected(client, task_db, task_id, "task.handoff", hp,
                         "E_EVIDENCE_DRIFT_REJECTED")
        # 零钉扎增量：漂移拒绝后归档目录不出现新版本
        assert not os.path.exists(_archive_abs(
            w3_env["ws_root"], task_id, evidence_rel, version=2)), \
            "漂移拒绝不得追加钉扎版本"
