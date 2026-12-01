r"""M7 Lease Gate 实证（任务 T-1786499847862-77260874）。

验证 daemon 权威路径下 `task.apply` / `task.close` 必须持有完整 reviewer lease
凭证（lease_token + fencing_counter），缺凭证 / 只提供其一一律 fail-closed 返回
`E_LEASE_REQUIRED`，并保持既有结构化错误码（E_LEASE_CLOCK_UNAVAILABLE /
E_LEASE_NOT_FOUND / E_LEASE_TOKEN_MISMATCH / E_LEASE_EXPIRED /
E_LEASE_FENCING_STALE / E_LEASE_HOLDER_MISMATCH）。

全程启动真实 `cw-daemon.exe`（隔离临时数据目录 + task DB），通过 HTTPS + mTLS
（`HttpDaemonRpcClient`，ADR-002 单轨）进程级 RPC 往返验证，**禁 mock**；
每个拒绝场景都证明 task status / task_events / action_identities 未被错误修改。

覆盖矩阵：
- 成功路径：create → claim → report(review) → lease.acquire →
  task.apply(applied) → task.close(closed)，核验 task_events 与 action_identities
- apply 拒绝（7）：无 lease_token / 无 fencing_counter / 只提供 lease_token /
  错误 token / 旧 fencing_counter / 已过期 lease / 错误 holder identity
- close 拒绝（6）：无 lease_token / 无 fencing_counter / 错误 token /
  旧 fencing_counter / 已过期 lease / 错误 holder identity
- 额外门禁：request_id 重放不产生重复事件 / 双 reviewer 竞争单 holder /
  close 保留父任务子任务关闸 / 业务错误原样返回（不包装为连接失败）/
  enterprise/auto daemon 不可用 fail-closed（不静默回退本地 DB）

前置条件：
1. 已构建 `cw-daemon.exe` 且存在可用的 mTLS PKI；缺失时由 `setup_w3_client`
   归一为前置缺失并 skip。
"""

import hashlib
import json
import os
import shutil
import sqlite3
import sys
import tempfile

import pytest

from callwarden.server.daemon_protocol import DaemonRemoteError
from callwarden.server.daemon_client import DaemonUnavailableError
from _w3_harness import (
    restore_w3_env,
    seed_cli_task_agent,
    seed_cli_task_authority,
    setup_w3_client,
)

pytestmark = pytest.mark.skipif(
    sys.platform != "win32",
    reason="进程级 Lease 门禁 round-trip 需要 Windows 隔离 daemon",
)


@pytest.fixture(scope="class")
def lease_env():
    """启动隔离 HTTPS daemon，返回 (client, tmp, task_db, proc, ws)。"""
    # §9.42：不钉真实用户 PKI。真实 enrolled 身份 kind=agent 且 grants 只覆盖
    # 本机历史 workspace id，对隔离 workspace 一律 E_PRINCIPAL_WORKSPACE_FORBIDDEN；
    # 走 ADR-002 隔离 PKI 的 service owner 身份（workspace 不限）。
    prev_pki = os.environ.pop("CW_PKI_DIR", None)
    tmp = tempfile.mkdtemp(prefix="cw_lease_gate_")
    ws_root = os.path.join(tmp, "ws_root")
    proc = None
    try:
        client, _inst, _endpoint, proc = setup_w3_client(tmp, ws_root, ws_id=1)
        if client is None:
            pytest.skip("隔离 HTTPS daemon 前置不可用（二进制/PKI/端口）")
        task_db = os.path.join(tmp, "task.db")

        # BR-01/BR-02：task.create 必须显式携带 (workspace_id,
        # workspace_instance_id)，且 task-DB workspaces 表存在对应 canonical
        # capture。workspace.register 返回 registry 整数 id / instance /
        # snapshot_id，这里同插 task-DB workspaces 并补 canonical authority。
        reg = client.call("workspace.register", {
            "name": "lease-gate-e2e-ws", "client_view_root": ws_root,
            "description": "lease gate empirical",
        })
        ws_id = reg["workspace_id"]
        ws_inst = reg["workspace_instance_id"]
        assert isinstance(ws_id, int) and ws_id > 0, reg
        assert isinstance(ws_inst, str) and ws_inst.strip(), reg
        seed_cli_task_authority(task_db, ws_id, "lease-gate-e2e-ws", ws_root, ws_inst)
        seed_cli_task_agent(task_db, "agent-gate-impl",
                            session_id="session-impl", role="executor")
        # snapshot_id 由 daemon 发布空 codegraph 生成（task.report 必需）。
        cg_db = os.path.join(tmp, "userhome", ".callwarden", "callwarden.db")
        published = client.call("snapshot.publish", {
            "workspace_instance_id": ws_inst, "db_path": cg_db,
        })
        snapshot_id = published.get("snapshot_id") if isinstance(published, dict) else None
        assert isinstance(snapshot_id, str) and snapshot_id.strip(), published

        yield client, tmp, task_db, proc, {
            "workspace_id": ws_id,
            "workspace_instance_id": ws_inst,
            "snapshot_id": snapshot_id,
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


def _task_status(client, task_id):
    return client.call("task.status", {"task_id": task_id})


def _task_events(client, task_id):
    return client.call("task.events", {"task_id": task_id})


def _lease_acquire(client, task_id, role, identity, ttl_seconds):
    return client.call("lease.acquire", {
        "task_id": task_id, "role": role, "identity": identity,
        "ttl_seconds": ttl_seconds,
    })


def _lease_release(client, task_id, role, token, identity):
    return client.call("lease.release", {
        "task_id": task_id, "role": role, "token": token, "identity": identity,
    })


_VERDICT_WAIVER = {"reason": "lease-gate empirical test"}


def _task_apply(client, task_id, reviewer, identity, token, counter):
    return client.call("task.apply", {
        "task_id": task_id, "reviewer": reviewer, "identity": identity,
        "lease_token": token, "fencing_counter": counter,
        "verdict_waiver": _VERDICT_WAIVER,
    })


def _task_close(client, task_id, reviewer, identity, token, counter):
    return client.call("task.close", {
        "task_id": task_id, "reviewer": reviewer, "identity": identity,
        "lease_token": token, "fencing_counter": counter,
        "verdict_waiver": _VERDICT_WAIVER,
    })


# ----------------------------------------------------------------------
# helpers
# ----------------------------------------------------------------------

def _reviewer_identity(tag: str) -> dict:
    return {
        "agent_id": f"agent-gate-{tag}",
        "session_id": f"session-gate-{tag}",
        "model_id": f"model-gate-{tag}",
        "role": "reviewer",
    }


# GATE-1A：parent-aware child.create 必须携带非空 role_contracts（frozen spec
# §13.3；缺省 → E_TASK_PARENT_CONTRACT_REQUIRED）。insert_role_contracts 仅强制
# 每项含非空 role，其余字段缺省降级为空串，故最小合法形状为单角色 executor 合同。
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


def _implementer_identity(session: str = "session-impl") -> dict:
    return {
        "agent_id": "agent-gate-impl",
        "session_id": session,
        "model_id": "model-gate-impl",
        "role": "executor",
    }


def _write_report_evidence(tmp_dir: str, task_id: str) -> tuple:
    """生成 task.report 进 review 所需的 evidence 临时产物。

    daemon E_REPORT_EVIDENCE_REQUIRED 门禁（rust_ext/src/daemon/
    task_collab_lifecycle.rs）要求推进 review 的 task.report 携带非空
    evidence_path/evidence_hash。这里写一份最小证据清单 JSON 到隔离临时
    目录并计算 sha256，满足门禁而不改变被测断言语义。
    """
    evidence = {
        "task_id": task_id,
        "kind": "step_report_evidence",
        "summary": "lease-gate empirical test report evidence",
    }
    evidence_path = os.path.join(tmp_dir, f"report_evidence_{task_id}.json")
    with open(evidence_path, "w", encoding="utf-8") as f:
        json.dump(evidence, f, ensure_ascii=False, indent=2)
    with open(evidence_path, "rb") as f:
        evidence_hash = "sha256:" + hashlib.sha256(f.read()).hexdigest()
    return evidence_path, evidence_hash


def _prepare_task_review(lease_env, task_id: str, session: str = "session-impl",
                         steps: list = None) -> dict:
    """create(open) → claim(in_progress) → report(review)。返回 claim 响应。

    env 为 lease_env 5 元组；task.create 必须携带 BR-01/BR-02 的显式
    (workspace_id, workspace_instance_id) 配对（旧版缺此配对 → E_TASK_WORKSPACE_UNBOUND）。
    """
    client = lease_env[0]
    ws = lease_env[4]
    evidence_path, evidence_hash = _write_report_evidence(lease_env[1], task_id)
    client.call("task.create", {
        "task_id": task_id,
        "title": f"lease-gate-{task_id}",
        "steps": steps if steps is not None else [{"action": "实现", "target_file": "f.py"}],
        "workspace_id": ws["workspace_id"],
        "workspace_instance_id": ws["workspace_instance_id"],
        "role_contracts": _CHILD_ROLE_CONTRACTS,
        "identity_policy": "legacy_identity_v1",
    })
    claim = client.call("task.claim", {
        "task_id": task_id,
        "agent_session_id": session,
        "identity": _implementer_identity(session),
        "contract_claim": _CHILD_ROLE_CONTRACTS[0],
    })
    report_params = {"task_id": task_id, "summary": "done", "agent_session_id": session,
                     "success": True,
                     "snapshot_id": ws["snapshot_id"],
                     "evidence_path": evidence_path,
                     "evidence_hash": evidence_hash}
    if claim.get("step_id"):
        report_params["step_id"] = claim["step_id"]
    client.call("task.report", report_params)
    assert _task_status(client, task_id)["status"] == "review", "任务未推进到 review"
    return claim


def _acquire_reviewer_lease(client, task_id: str, tag: str) -> dict:
    return _lease_acquire(client, task_id, "reviewer", _reviewer_identity(tag), 3600.0)


def _prepare_task_applied(lease_env, task_id: str, tag: str) -> dict:
    """推进到 applied（review + acquire + apply），返回 acquire 响应。"""
    client = lease_env[0]
    _prepare_task_review(lease_env, task_id)
    acq = _acquire_reviewer_lease(client, task_id, tag)
    res = _task_apply(client, task_id, "reviewer", _reviewer_identity(tag),
                      acq["token"], acq["fencing_counter"])
    assert res["status"] == "applied", f"apply 失败: {res}"
    return acq


def _count_actions(task_db: str, task_id: str) -> int:
    conn = sqlite3.connect(task_db)
    try:
        return conn.execute(
            "SELECT COUNT(*) FROM action_identities WHERE task_id = ?", (task_id,)
        ).fetchone()[0]
    finally:
        conn.close()


def _assert_rejected(client, task_db: str, task_id: str, method: str, params: dict,
                     expect_code: str):
    """断言拒绝：返回 expect_code，且 task status / task_events / action_identities 均不变。"""
    before_status = _task_status(client, task_id)["status"]
    before_events = len(_task_events(client, task_id)["events"])
    before_actions = _count_actions(task_db, task_id)
    with pytest.raises(DaemonRemoteError) as exc:
        client.call(method, params)
    assert exc.value.code == expect_code, f"{method}: {exc.value}"
    after_status = _task_status(client, task_id)["status"]
    assert after_status == before_status, f"状态被错误修改: {before_status} -> {after_status}"
    after_events = len(_task_events(client, task_id)["events"])
    assert after_events == before_events, f"拒绝后新增了 task_event: {before_events} -> {after_events}"
    after_actions = _count_actions(task_db, task_id)
    assert after_actions == before_actions, f"拒绝后写入了 action_identity: {before_actions} -> {after_actions}"


# ----------------------------------------------------------------------
# 成功路径
# ----------------------------------------------------------------------

class TestLeaseGateSuccessPath:
    """合法 reviewer lease 下 apply/close 全链路成功，事件与身份落库。"""

    def test_apply_close_full_success_with_lease_identity_events(self, lease_env):
        client, _tmp, task_db, _proc, _ws = lease_env
        task_id = "T-GATE-SUCCESS"
        tag = "ok"
        acq = _prepare_task_applied(lease_env, task_id, tag)

        # close 使用同一有效 lease
        res = _task_close(client, task_id, "reviewer", _reviewer_identity(tag),
                          acq["token"], acq["fencing_counter"])
        assert res["status"] == "closed"
        assert res.get("closed_at", 0) > 0, "closed_at 必须为非零真实时间戳"
        assert _task_status(client, task_id)["status"] == "closed"

        # task_events：存在 applied / closed 状态流转事件
        events = _task_events(client, task_id)["events"]
        to_statuses = [e["to_status"] for e in events]
        assert "applied" in to_statuses, f"缺少 applied 事件: {to_statuses}"
        assert "closed" in to_statuses, f"缺少 closed 事件: {to_statuses}"

        # action_identities：apply/close 各写一条 state_transition，身份与 lease holder 一致
        conn = sqlite3.connect(task_db)
        try:
            rows = conn.execute(
                "SELECT action_type, agent_id, session_id, model_id, role FROM action_identities "
                "WHERE task_id = ? ORDER BY id",
                (task_id,),
            ).fetchall()
        finally:
            conn.close()
        transitions = [r for r in rows if r[0] == "state_transition"]
        assert len(transitions) >= 2, f"apply/close 应各写一条 action_identity: {rows}"
        expect = ("state_transition", f"agent-gate-{tag}", f"session-gate-{tag}",
                  f"model-gate-{tag}", "reviewer")
        assert transitions[-1] == expect, f"close 身份记录不匹配: {transitions[-1]}"

        # lease 审计：acquire 后 release（幂等收尾）
        rel = _lease_release(client, task_id, "reviewer", acq["token"],
                             _reviewer_identity(tag))
        assert rel["status"] == "released"


# ----------------------------------------------------------------------
# apply 拒绝路径
# ----------------------------------------------------------------------

class TestLeaseGateApplyRejections:
    """apply 缺/错凭证全部 fail-closed，状态与事件零改动。"""

    def test_apply_rejects_missing_lease_token(self, lease_env):
        client, _tmp, task_db, _proc, _ws = lease_env
        task_id = "T-GATE-AP-NO-TOKEN"
        # 不 acquire：无凭证场景
        _prepare_task_review(lease_env, task_id)
        _assert_rejected(client, task_db, task_id, "task.apply", {
            "task_id": task_id, "reviewer": "reviewer", "fencing_counter": 1,
        }, "E_LEASE_REQUIRED")

    def test_apply_rejects_missing_fencing_counter(self, lease_env):
        client, _tmp, task_db, _proc, _ws = lease_env
        task_id = "T-GATE-AP-NO-COUNTER"
        _prepare_task_review(lease_env, task_id)
        _assert_rejected(client, task_db, task_id, "task.apply", {
            "task_id": task_id, "reviewer": "reviewer", "lease_token": "any-token",
        }, "E_LEASE_REQUIRED")

    def test_apply_rejects_partial_lease_token_only(self, lease_env):
        client, _tmp, task_db, _proc, _ws = lease_env
        task_id = "T-GATE-AP-PARTIAL"
        _prepare_task_review(lease_env, task_id)
        acq = _acquire_reviewer_lease(client, task_id, "partial")
        _assert_rejected(client, task_db, task_id, "task.apply", {
            "task_id": task_id, "reviewer": "reviewer",
            "identity": _reviewer_identity("partial"),
            "lease_token": acq["token"],  # 只提供 token，缺 fencing_counter
        }, "E_LEASE_REQUIRED")

    def test_apply_rejects_wrong_token(self, lease_env):
        client, _tmp, task_db, _proc, _ws = lease_env
        task_id = "T-GATE-AP-WRONG-TOKEN"
        _prepare_task_review(lease_env, task_id)
        acq = _acquire_reviewer_lease(client, task_id, "wt")
        _assert_rejected(client, task_db, task_id, "task.apply", {
            "task_id": task_id, "reviewer": "reviewer",
            "identity": _reviewer_identity("wt"),
            "lease_token": "wrong-token", "fencing_counter": acq["fencing_counter"],
        }, "E_LEASE_TOKEN_MISMATCH")

    def test_apply_rejects_stale_fencing_counter(self, lease_env):
        client, _tmp, task_db, _proc, _ws = lease_env
        task_id = "T-GATE-AP-STALE"
        _prepare_task_review(lease_env, task_id)
        acq = _acquire_reviewer_lease(client, task_id, "stale")
        _assert_rejected(client, task_db, task_id, "task.apply", {
            "task_id": task_id, "reviewer": "reviewer",
            "identity": _reviewer_identity("stale"),
            "lease_token": acq["token"], "fencing_counter": 0,  # 旧 counter（当前为 1）
        }, "E_LEASE_FENCING_STALE")

    def test_apply_rejects_expired_lease(self, lease_env):
        client, _tmp, task_db, _proc, _ws = lease_env
        task_id = "T-GATE-AP-EXPIRED"
        _prepare_task_review(lease_env, task_id)
        acq = _acquire_reviewer_lease(client, task_id, "exp")
        conn = sqlite3.connect(task_db)
        try:
            conn.execute("UPDATE task_leases SET expires_at = 1.0 WHERE task_id = ?", (task_id,))
            conn.commit()
        finally:
            conn.close()
        _assert_rejected(client, task_db, task_id, "task.apply", {
            "task_id": task_id, "reviewer": "reviewer",
            "identity": _reviewer_identity("exp"),
            "lease_token": acq["token"], "fencing_counter": acq["fencing_counter"],
        }, "E_LEASE_EXPIRED")

    def test_apply_rejects_wrong_holder_identity(self, lease_env):
        client, _tmp, task_db, _proc, _ws = lease_env
        task_id = "T-GATE-AP-HOLDER"
        _prepare_task_review(lease_env, task_id)
        acq = _acquire_reviewer_lease(client, task_id, "holder-a")
        # 持有合法 token/counter，但 identity 与 lease holder 不一致
        _assert_rejected(client, task_db, task_id, "task.apply", {
            "task_id": task_id, "reviewer": "reviewer",
            "identity": _reviewer_identity("holder-b"),
            "lease_token": acq["token"], "fencing_counter": acq["fencing_counter"],
        }, "E_LEASE_HOLDER_MISMATCH")


# ----------------------------------------------------------------------
# close 拒绝路径
# ----------------------------------------------------------------------

class TestLeaseGateCloseRejections:
    """close 缺/错凭证全部 fail-closed，状态与事件零改动。"""

    def test_close_rejects_missing_lease_token(self, lease_env):
        client, _tmp, task_db, _proc, _ws = lease_env
        task_id = "T-GATE-CL-NO-TOKEN"
        _prepare_task_applied(lease_env, task_id, "cl-no-token")
        _assert_rejected(client, task_db, task_id, "task.close", {
            "task_id": task_id, "reviewer": "reviewer", "fencing_counter": 1,
        }, "E_LEASE_REQUIRED")

    def test_close_rejects_missing_fencing_counter(self, lease_env):
        client, _tmp, task_db, _proc, _ws = lease_env
        task_id = "T-GATE-CL-NO-COUNTER"
        _prepare_task_applied(lease_env, task_id, "cl-no-counter")
        _assert_rejected(client, task_db, task_id, "task.close", {
            "task_id": task_id, "reviewer": "reviewer", "lease_token": "any-token",
        }, "E_LEASE_REQUIRED")

    def test_close_rejects_wrong_token(self, lease_env):
        client, _tmp, task_db, _proc, _ws = lease_env
        task_id = "T-GATE-CL-WRONG-TOKEN"
        acq = _prepare_task_applied(lease_env, task_id, "cl-wt")
        _assert_rejected(client, task_db, task_id, "task.close", {
            "task_id": task_id, "reviewer": "reviewer",
            "identity": _reviewer_identity("cl-wt"),
            "lease_token": "wrong-token", "fencing_counter": acq["fencing_counter"],
        }, "E_LEASE_TOKEN_MISMATCH")

    def test_close_rejects_stale_fencing_counter(self, lease_env):
        client, _tmp, task_db, _proc, _ws = lease_env
        task_id = "T-GATE-CL-STALE"
        acq = _prepare_task_applied(lease_env, task_id, "cl-stale")
        _assert_rejected(client, task_db, task_id, "task.close", {
            "task_id": task_id, "reviewer": "reviewer",
            "identity": _reviewer_identity("cl-stale"),
            "lease_token": acq["token"], "fencing_counter": 0,
        }, "E_LEASE_FENCING_STALE")

    def test_close_rejects_expired_lease(self, lease_env):
        client, _tmp, task_db, _proc, _ws = lease_env
        task_id = "T-GATE-CL-EXPIRED"
        acq = _prepare_task_applied(lease_env, task_id, "cl-exp")
        conn = sqlite3.connect(task_db)
        try:
            conn.execute("UPDATE task_leases SET expires_at = 1.0 WHERE task_id = ?", (task_id,))
            conn.commit()
        finally:
            conn.close()
        _assert_rejected(client, task_db, task_id, "task.close", {
            "task_id": task_id, "reviewer": "reviewer",
            "identity": _reviewer_identity("cl-exp"),
            "lease_token": acq["token"], "fencing_counter": acq["fencing_counter"],
        }, "E_LEASE_EXPIRED")

    def test_close_rejects_wrong_holder_identity(self, lease_env):
        client, _tmp, task_db, _proc, _ws = lease_env
        task_id = "T-GATE-CL-HOLDER"
        acq = _prepare_task_applied(lease_env, task_id, "cl-holder-a")
        _assert_rejected(client, task_db, task_id, "task.close", {
            "task_id": task_id, "reviewer": "reviewer",
            "identity": _reviewer_identity("cl-holder-b"),
            "lease_token": acq["token"], "fencing_counter": acq["fencing_counter"],
        }, "E_LEASE_HOLDER_MISMATCH")


# ----------------------------------------------------------------------
# 额外门禁
# ----------------------------------------------------------------------

class TestLeaseGateExtraGates:
    """request_id 重放 / 单 holder 竞争 / 子任务关闸 / 业务错误透传。"""

    def test_request_id_replay_no_duplicate_events(self, lease_env):
        client, _tmp, task_db, _proc, _ws = lease_env
        task_id = "T-GATE-REPLAY"
        tag = "replay"
        _prepare_task_review(lease_env, task_id)
        acq = _acquire_reviewer_lease(client, task_id, tag)
        identity = _reviewer_identity(tag)
        params = {
            "task_id": task_id, "reviewer": "reviewer", "identity": identity,
            "lease_token": acq["token"], "fencing_counter": acq["fencing_counter"],
            "request_id": "req-gate-replay-1",
            "verdict_waiver": _VERDICT_WAIVER,
        }
        r1 = client.call("task.apply", params)
        assert r1["status"] == "applied"
        events_after_first = len(_task_events(client, task_id)["events"])

        # 同 request_id 重放：返回缓存结果，不得产生重复状态事件
        r2 = client.call("task.apply", params)
        assert r2["status"] == "applied"
        events_after_replay = len(_task_events(client, task_id)["events"])
        assert events_after_replay == events_after_first, \
            f"request_id 重放新增了事件: {events_after_first} -> {events_after_replay}"

        applied_events = [e for e in _task_events(client, task_id)["events"]
                          if e["to_status"] == "applied"
                          and e.get("reason_code") != "verdict_waiver"]
        assert len(applied_events) == 1, f"applied 事件应为 1 条: {len(applied_events)}"
        # 状态仍为 applied，可继续 close（不受重放影响）
        res = _task_close(client, task_id, "reviewer", identity,
                          acq["token"], acq["fencing_counter"])
        assert res["status"] == "closed"

    def test_single_active_reviewer_holder_competition(self, lease_env):
        client, _tmp, _task_db, _proc, _ws = lease_env
        task_id = "T-GATE-COMPETITION"
        _prepare_task_review(lease_env, task_id)
        acq_a = _acquire_reviewer_lease(client, task_id, "comp-a")
        # holder 必须已注册且心跳新鲜：daemon 的 orphan-lease 回收语义
        # （task_collab_lease.rs Req 11.2）在 holder_registration_missing /
        # inactive / heartbeat stale 时于同一事务回收旧 lease 并授予新
        # lease——竞争测试会退化为"接管"。注册 comp-a 使双活门禁真正触发。
        ident_a = _reviewer_identity("comp-a")
        client.call("agent.register", {"agent_id": ident_a["agent_id"],
                                       "identity": ident_a})
        # 第二个 reviewer acquire 同 task+role → E_LEASE_ACTIVE_EXISTS
        with pytest.raises(DaemonRemoteError) as exc:
            _lease_acquire(client, task_id, "reviewer", _reviewer_identity("comp-b"), 3600.0)
        assert exc.value.code == "E_LEASE_ACTIVE_EXISTS", exc.value
        # 竞争失败者用他人 token + 自己身份 apply → holder mismatch
        with pytest.raises(DaemonRemoteError) as exc:
            client.call("task.apply", {
                "task_id": task_id, "reviewer": "reviewer",
                "identity": _reviewer_identity("comp-b"),
                "lease_token": acq_a["token"], "fencing_counter": acq_a["fencing_counter"],
            })
        assert exc.value.code == "E_LEASE_HOLDER_MISMATCH", exc.value
        # 唯一有效 holder 正常 apply
        res = _task_apply(client, task_id, "reviewer", _reviewer_identity("comp-a"),
                          acq_a["token"], acq_a["fencing_counter"])
        assert res["status"] == "applied"

    def test_close_keeps_child_gate(self, lease_env):
        client, _tmp, _task_db, _proc, ws = lease_env
        parent_id = "T-GATE-PARENT"
        child_id = "T-GATE-CHILD"
        # 父任务（含步骤，推进到 review） + 未关闭子任务
        _prepare_task_review(lease_env, parent_id)
        # GATE-1A：parent-aware child.create 必须与 parent 同 workspace 且携带
        # 非空 role_contracts（旧版裸建 → E_TASK_PARENT_CONTRACT_REQUIRED）。
        client.call("task.create", {
            "task_id": child_id, "title": "child",
            "steps": [{"action": "y", "target_file": "g.py"}],
            "parent_id": parent_id,
            "workspace_id": ws["workspace_id"],
            "workspace_instance_id": ws["workspace_instance_id"],
            "role_contracts": _CHILD_ROLE_CONTRACTS,
            # 带 role_contracts 时 daemon fail-closed 要求显式
            # identity_policy（task_collab.rs 决策矩阵：envelope 缺失 +
            # 顶层 legacy_identity_v1 → 注入 generic envelope）。
            "identity_policy": "legacy_identity_v1",
        })
        # 父任务 acquire reviewer lease 并 apply
        acq = _acquire_reviewer_lease(client, parent_id, "parent")
        res = _task_apply(client, parent_id, "reviewer", _reviewer_identity("parent"),
                          acq["token"], acq["fencing_counter"])
        assert res["status"] == "applied"

        # 带合法 lease 关闭父任务 → 子任务门禁拒绝（业务错误，非连接故障）
        before_events = len(_task_events(client, parent_id)["events"])
        with pytest.raises(DaemonRemoteError) as exc:
            client.call("task.close", {
                "task_id": parent_id, "reviewer": "reviewer",
                "identity": _reviewer_identity("parent"),
                "lease_token": acq["token"], "fencing_counter": acq["fencing_counter"],
            })
        assert exc.value.code == "E_CHILD_TASKS_NOT_CLOSED", exc.value
        assert not isinstance(exc.value, DaemonUnavailableError), "业务错误不得包装为连接故障"
        assert _task_status(client, parent_id)["status"] == "applied", "子任务未关闭时父任务状态被改动"
        assert len(_task_events(client, parent_id)["events"]) == before_events

    def test_apply_close_business_error_not_wrapped_as_connection_failure(self, lease_env):
        client, _tmp, _task_db, _proc, _ws = lease_env
        task_id = "T-GATE-NOTWRAP"
        tag = "nw"
        _prepare_task_review(lease_env, task_id)
        acq = _acquire_reviewer_lease(client, task_id, tag)
        # 错误 token 是业务结论（E_LEASE_TOKEN_MISMATCH），必须是 DaemonRemoteError，
        # 不得被包装成 DaemonUnavailableError（连接故障），客户端才能区分。
        with pytest.raises(DaemonRemoteError) as exc:
            client.call("task.apply", {
                "task_id": task_id, "reviewer": "reviewer",
                "identity": _reviewer_identity(tag),
                "lease_token": "wrong-token", "fencing_counter": acq["fencing_counter"],
            })
        assert exc.value.code == "E_LEASE_TOKEN_MISMATCH"
        assert not isinstance(exc.value, DaemonUnavailableError)


class TestLeaseGateRoutePolicy:
    """enterprise/auto 模式下 daemon 不可用时 fail-closed，不静默回退本地 DB。

    纯 Python 层单测（monkeypatch route_task_write 的依赖），不依赖真实 daemon。
    """

    def _run_fail_closed_case(self, monkeypatch, mode: str):
        import callwarden.server.daemon_client as dc
        fallback_calls = []

        def _fallback():
            fallback_calls.append(1)
            return {"local": "ok"}

        class _FakeFailClient:
            """构造成功、call 阶段抛连接错误（贴近真实 HttpDaemonRpcClient）。"""

            def call(self, method, params):
                raise OSError("endpoint 不可连接")

        def _fail_client(*args, **kwargs):
            return _FakeFailClient()

        monkeypatch.setattr(dc, "get_daemon_mode", lambda: mode)
        monkeypatch.setattr(dc, "get_task_write_policy", lambda: "shared")
        monkeypatch.setattr(dc, "is_daemon_required", lambda: mode == "enterprise")
        # transport 无关 seam：route_task_write 默认走 HttpDaemonRpcClient，
        # 直接替 `_get_rpc_client_for_route` 避免命中真实 HTTP 端点。
        monkeypatch.setattr(dc, "_get_rpc_client_for_route",
                            lambda *a, **kw: _FakeFailClient())
        # 显式 workspace_id 使故障落在 route_task_write 的 try 块内：
        # _inject_workspace_id 在 try 之外，未带 workspace_id 时注入阶段
        # 即抛原始文案（无 "daemon 连接失败" 包装）。
        with pytest.raises(DaemonUnavailableError) as exc:
            dc.route_task_write("task.apply",
                                {"task_id": "T-UNAVAIL", "workspace_id": 1},
                                _fallback)
        assert "daemon 连接失败" in str(exc.value), exc.value
        assert fallback_calls == [], f"{mode} 模式不得静默回退本地 SQLite"
        # 拒绝路径同样 fail-closed
        with pytest.raises(DaemonUnavailableError):
            dc.route_task_write("task.close",
                                {"task_id": "T-UNAVAIL", "workspace_id": 1},
                                _fallback)
        assert fallback_calls == [], f"{mode} 模式 close 不得回退本地"

    def test_enterprise_daemon_unavailable_fail_closed_no_local_fallback(self, monkeypatch):
        self._run_fail_closed_case(monkeypatch, "enterprise")

    def test_auto_daemon_unavailable_fail_closed_no_local_fallback(self, monkeypatch):
        self._run_fail_closed_case(monkeypatch, "auto")
