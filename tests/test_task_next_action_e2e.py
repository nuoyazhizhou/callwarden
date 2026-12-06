r"""任务 5D：`task.next_action` 进程级独立验收测试与证据（cw-role-handoff-task-loop.md §6/§7）。

范围（§7 5D）：
- 只新增/维护 §6 的 E2E、并发、ABA、fencing、迁移与零写入验收；
- **不修改** 0C 独占的 `tests/test_task_loop_capability_authority.py`、
  `tests/test_task_loop_gate_order.py`、`rust_ext/src/daemon/task_loop/capability_control_test.rs`；
- **不修改** 5A–5C 生产实现（`next_action.rs` evaluator、CLI adapter、Skill 文档）。

5A 的 `next_action_test.rs` 已在领域层覆盖 14 个 evaluator 单测（READY/CLAIM、
WAITING、REVIEW、REVISE、ADJUDICATE、COMPLETE、BLOCKED、remediation、零写入、
错误码）。5D 不重复单测，而是在**进程级**提供独立证据：

1. **wire 级**：真实 `cw-daemon.exe`（隔离临时 task DB + HTTPS/mTLS）上经 RPC
   round-trip 调用 `task.next_action`，禁 mock：
   - task 不存在 → `E_TASK_NOT_FOUND_OR_UNAUTHORIZED`（非泄露、结构化，不是 method_not_found）；
   - 无不可变 binding（CLI 旧路径创建）→ `E_WORKSPACE_AUTHORITY_UNAVAILABLE`；
   - binding 悬空（capture 行缺失）→ `E_WORKSPACE_AUTHORITY_UNAVAILABLE`；
   - 完整 binding+capture+Task Contract+step+Role Contract 链（SQL 播种，与
     next_action_test.rs 同构）→ `READY/CLAIM`，核验全部渲染字段（task_contract /
     role_contract / authorization / allowed_paths / routing / next_session / source）；
   - workspace_instance_id 与 capture 不一致 → `E_WORKSPACE_AUTHORITY_MISMATCH`；
   - **任意查询零写入**：`task_events / task_leases / task_verdict_events /
     task_steps / task_workspace_bindings / workspace_authority_captures /
     task_contract_revisions / role_contract_* / task_step_role_contract_bindings`
     行数不变（§6 L612）。
2. **CLI 进程级**：真实 `python cw.py task next-action` 子进程：
   - `--json` 与人类可读双渲染正确（READY/CLAIM、错误码）；
   - local 模式 fail-closed（无 evaluator，输出 `E_DAEMON_UNAVAILABLE`，不伪造决策）；
   - enterprise 模式 daemon 不可用 fail-closed（不回退本地 SQLite）。
3. **Skill discovery**：5C 交付的 `.agents/skills/cw-task-loop/SKILL.md`（frontmatter +
   只读约束 + 角色卡映射）与 `references/user-guide.md` 存在且结构达标。

前置条件（与 test_lease_gate_empirical.py 一致）：
1. Windows 平台；
2. 已构建 `cw-daemon.exe`（含 HTTP/mTLS 支持）；
3. 可用 mTLS PKI；隔离 daemon 与客户端共用真实 PKI（fixture 内设置
   `CW_PKI_DIR`）。

证据保存：运行本文件时的 pytest 输出 + 隔离 daemon 日志（fixture tmp 内 daemon.log）
即原始证据，供任务 5 交付收尾。
"""

import hashlib
import json
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
import unicodedata

import pytest

from callwarden.server.daemon_protocol import DaemonRemoteError

_PY_EXE = sys.executable
_REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
_CW_PY = os.path.join(_REPO_ROOT, "cw.py")
_SKILL_DIR = os.path.join(_REPO_ROOT, ".agents", "skills", "cw-task-loop")
_SKILL_MD = os.path.join(_SKILL_DIR, "SKILL.md")
_SKILL_USER_GUIDE = os.path.join(_SKILL_DIR, "references", "user-guide.md")

pytestmark = pytest.mark.skipif(
    sys.platform != "win32",
    reason="task.next_action 进程级 E2E 需要 Windows 隔离 daemon",
)

# 任意 next_action 查询都不得改动的表（§6 L612 零写入）
_ZERO_WRITE_TABLES = [
    "tasks",
    "task_steps",
    "task_events",
    "task_leases",
    "task_verdict_events",
    "task_workspace_bindings",
    "workspace_authority_captures",
    "task_contract_revisions",
    "role_contract_lineages",
    "role_contract_revisions",
    "task_step_role_contract_bindings",
]

# ----------------------------------------------------------------------
# daemon fixture（隔离 HTTPS daemon + mTLS）
# ----------------------------------------------------------------------

@pytest.fixture(scope="module")
def lease_env():
    """启动隔离 HTTPS daemon，返回 (client, tmp, task_db, proc, endpoint)。

    §9.42：不钉真实用户 PKI。真实 enrolled 身份 kind=agent 且 grants 不含隔离
    ws_id=1 → 携带 workspace_id 的调用一律 E_PRINCIPAL_WORKSPACE_FORBIDDEN；
    改走 ADR-002 隔离 PKI（pki init 的 service owner 身份，workspace 不限），
    CLI 子进程经 CW_CLIENT_CERT/KEY/CA 继承同源证书。
    """
    from _w3_harness import restore_w3_env, setup_w3_client

    prev_pki = os.environ.pop("CW_PKI_DIR", None)
    tmp = tempfile.mkdtemp(prefix="cw_task_next_action_")
    proc = None
    try:
        client, _inst, endpoint, proc = setup_w3_client(tmp, _REPO_ROOT, ws_id=1)
        if client is None:
            pytest.skip("隔离 HTTPS daemon 前置不可用（二进制/PKI/端口）")
        task_db = os.path.join(tmp, "task.db")
        conn = sqlite3.connect(task_db, timeout=10)
        try:
            # 预插多个 workspace：capture 链按 workspace_id 聚合校验（COUNT==MAX），
            # 每个测试用独立 workspace_id 播种，避免互相干扰。ws 1 已由
            # setup_w3_client seed，INSERT OR IGNORE 保留其既有行。
            for ws_id in range(1, 17):
                conn.execute(
                    "INSERT OR IGNORE INTO workspaces (id, name, root_path, created_at)"
                    " VALUES (?1, ?2, ?3, ?4)",
                    (ws_id, f"next-action-e2e-{ws_id}", f"ws-{ws_id}", time.time()),
                )
            conn.commit()
        finally:
            conn.close()
        yield client, tmp, task_db, proc, endpoint
    except BaseException:
        if proc is not None and proc.poll() is None:
            proc.kill()
        raise
    finally:
        if proc is not None and proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                proc.kill()
        if not os.environ.get("CW_KEEP_5D_TMP"):
            shutil.rmtree(tmp, ignore_errors=True)
        restore_w3_env()
        if prev_pki is not None:
            os.environ["CW_PKI_DIR"] = prev_pki


# ----------------------------------------------------------------------
# CLI 子进程辅助（复用 test_cli_task_lease_parity.py 模式）
# ----------------------------------------------------------------------

def _cli_env(endpoint: str, data_root: str, mode: str = "enterprise",
             extra: dict = None) -> dict:
    """构造 CLI 子进程环境：路由到指定 daemon、enterprise/auto、autostart 窗口 0。

    - CW_DAEMON_HTTP_ENDPOINT/CW_DAEMON_TRANSPORT=http：显式使用 HTTPS。
    - 隔离 USERPROFILE：CLI 读到本隔离 daemon 的 manifest。
    - CW_DAEMON_AUTOSTART_WINDOW=0：daemon 连接失败时立即 fail-closed。
    - CALLWARDEN_SKIP_AUTO_SETUP=1：跳过首次自动配置的副作用。
    """
    env = dict(os.environ)
    env.pop("CW_AGENT_SESSION_ID", None)
    env["CW_DAEMON_MODE"] = mode
    if endpoint:
        env["CW_DAEMON_HTTP_ENDPOINT"] = endpoint
        env["CW_DAEMON_TRANSPORT"] = "http"
    env["USERPROFILE"] = os.path.join(data_root, "userhome")
    env["HOME"] = env["USERPROFILE"]
    env.pop("CW_PKI_DIR", None)  # §9.42：沿用隔离 PKI 的 CW_CLIENT_CERT/KEY/CA
    env["CW_DAEMON_AUTOSTART_WINDOW"] = "0"
    env["CALLWARDEN_SKIP_AUTO_SETUP"] = "1"
    env["CALLWARDEN_LANG"] = "zh_CN"
    if extra:
        env.update(extra)
    return env


def _run_cw_cli(args, env, cwd, timeout=90):
    r"""真实 `python cw.py ...` CLI 子进程。"""
    return subprocess.run(
        [_PY_EXE, _CW_PY] + args,
        env=env, cwd=cwd, capture_output=True,
        text=True, encoding="utf-8", errors="replace", timeout=timeout,
    )


def _all_out(proc) -> str:
    return (proc.stdout or "") + "\n" + (proc.stderr or "")


def _assert_ok(proc, what: str):
    assert proc.returncode == 0, f"{what} 失败(exit={proc.returncode}):\n{_all_out(proc)}"


# ----------------------------------------------------------------------
# 5D 播种：完整不可变 binding + capture 链 + Task Contract + step + Role Contract
# ----------------------------------------------------------------------

def _ws_instance_for_root(root: str) -> str:
    """与 cli/main.py derive_workspace_instance_id 对齐（SHA-256 前 16 位）。"""
    abs_root = os.path.abspath(root)
    norm_root = abs_root.replace("\\", "/")
    return hashlib.sha256(norm_root.encode("utf-8")).hexdigest()[:16]


def _c14n_payload_json(instance_id: str, view_hash: str, host_hash: str, manifest_hash: str) -> str:
    """复刻 create.rs `c14n_value`：键按 code point 排序、Unicode NFC、紧凑 JSON。"""
    payload = {
        "workspace_instance_id": instance_id,
        "client_view_root_hash": view_hash,
        "host_real_root_hash": host_hash,
        "workspace_manifest_hash": manifest_hash,
    }
    payload = {unicodedata.normalize("NFC", k): v for k, v in payload.items()}
    return json.dumps(payload, sort_keys=True, ensure_ascii=False, separators=(",", ":"))


def _registry_identity_hash(instance_id: str, view_hash: str, host_hash: str, manifest_hash: str) -> str:
    """复刻 create.rs registry_identity_hash（`sha256:<hex>`）。"""
    canonical = _c14n_payload_json(instance_id, view_hash, host_hash, manifest_hash)
    digest = hashlib.sha256(canonical.encode("utf-8")).hexdigest()
    return f"sha256:{digest}"


def _insert_capture_row(conn, capture_id, instance_id, workspace_id, tag,
                        view_hash, host_hash, manifest_hash, manifest_payload,
                        identity_hash) -> None:
    """插入一行 rev=1 workspace_authority_captures（供 full_chain / capture_only 复用）。"""
    conn.execute(
        "INSERT INTO workspace_authority_captures "
        "(workspace_capture_id, workspace_id, capture_revision, supersedes_capture_id, "
        " daemon_workspace_id, workspace_instance_id, capture_canonicalization_version, "
        " capture_canonicalization_rules_hash, registry_identity_payload_json, "
        " registry_identity_hash, workspace_manifest_payload_json, workspace_manifest_hash, "
        " client_view_root_hash, host_real_root_hash, created_by, authoritative_created_at) "
        "VALUES (?1, ?9, 1, NULL, 42, ?2, 'workspace-capture-c14n/v1', 'cap-rules-5d', ?3, "
        " ?4, ?5, ?6, ?7, ?8, '5d-test', '0.000000')",
        (
            capture_id,
            instance_id,
            _c14n_payload_json(instance_id, view_hash, host_hash, manifest_hash),
            identity_hash,
            manifest_payload,
            manifest_hash,
            view_hash,
            host_hash,
            workspace_id,
        ),
    )


def _seed_capture_only(task_db: str, instance_id: str, workspace_id: int, tag: str) -> None:
    """只播一行 capture（无 task/binding），用于让 principal 门禁可解析 instance。

    族8 修正（2026-11-24）：dispatch 前置门禁要求已认证 principal 的
    workspace_instance_id 可解析（registry 或 task-DB capture）。原用例只播
    binding 不播 capture，导致合法请求在门禁处被 E_PRINCIPAL_WORKSPACE_REQUIRED
    拦截、无法覆盖 handler 层规则。
    """
    view_hash = f"client-view-{tag}"
    host_hash = f"host-root-{tag}"
    manifest_hash = f"manifest-{tag}"
    manifest_payload = json.dumps({"kind": "5d", "task": tag}, ensure_ascii=False)
    identity_hash = _registry_identity_hash(
        instance_id, view_hash, host_hash, manifest_hash)
    conn = sqlite3.connect(task_db)
    try:
        _insert_capture_row(
            conn, f"wc-{tag}-1", instance_id, workspace_id, tag,
            view_hash, host_hash, manifest_hash, manifest_payload, identity_hash)
        conn.commit()
    finally:
        conn.close()


def _seed_full_chain(task_db: str, task_id: str, workspace_instance_id: str, workspace_id: int = 1) -> dict:
    """直接播种 §6 READY/CLAIM 所需的最小不可变链（与 next_action_test.rs 同构）。

    写入：task + workspace_authority_captures（rev=1）+ task_workspace_bindings +
    task_contract_revisions（rev=1）+ task_steps（pending）+ role_contract_revisions
    （rev=1，role=implementer→executor）+ task_step_role_contract_bindings（rev=1）。

    workspace_id 必须互不重叠：capture 链按 workspace 聚合校验（COUNT==MAX），
    同 workspace 多行 rev=1 capture 会被判断链。
    """
    now = time.time()
    view_hash = f"client-view-{task_id}"
    host_hash = f"host-root-{task_id}"
    manifest_hash = f"manifest-{task_id}"
    manifest_payload = json.dumps({"kind": "5d", "task": task_id}, ensure_ascii=False)
    identity_hash = _registry_identity_hash(
        workspace_instance_id, view_hash, host_hash, manifest_hash)

    capture_id = f"wc-{task_id}-1"
    binding_id = f"tb-{task_id}"
    lineage_id = f"rcl-{task_id}-executor"
    rcr_id = f"rcr-{task_id}-1"
    step_binding_id = f"sb-{task_id}-1"
    rc_hash = f"sha256:rc-{task_id}"
    rc_c14n_version = "role-contract-c14n/v1"
    rc_rules_hash = f"rules-hash-{task_id}"

    rc_payload = json.dumps({
        "role": "implementer",
        "skill_id": "skill-5d",
        "skill_version": "1.0",
        "prompt_template_id": "pt-5d",
        "prompt_hash": "ph-5d",
        "allowed_paths": ["src/"],
        "forbidden_paths": ["target/"],
        "commands": ["echo"],
        "acceptance_checks": ["pass"],
        "required_evidence": ["log"],
        "handoff_to": "",
        "independence": {
            "different_agent_instance_from": [],
            "different_session_from": ["reviewer"],
            "max_tokens": 100,
        },
    }, ensure_ascii=False)

    conn = sqlite3.connect(task_db)
    try:
        conn.execute(
            "INSERT INTO tasks (id, title, description, creator, status, created_at, updated_at) "
            "VALUES (?1, ?2, '5d seed', '5d-test', 'open', ?3, ?3)",
            (task_id, f"task-{task_id}", now),
        )
        _insert_capture_row(
            conn, capture_id, workspace_instance_id, workspace_id, task_id,
            view_hash, host_hash, manifest_hash, manifest_payload, identity_hash)
        conn.execute(
            "INSERT INTO task_workspace_bindings "
            "(task_id, workspace_id, workspace_binding_id, workspace_capture_id, created_by, authoritative_created_at) "
            "VALUES (?1, ?4, ?2, ?3, '5d-test', '0.000000')",
            (task_id, binding_id, capture_id, workspace_id),
        )
        conn.execute(
            "INSERT INTO task_contract_revisions "
            "(contract_id, revision, contract_hash, profile, task_id, workspace_id, envelope_payload, "
            " created_at, created_by, normalization_version, normalization_rules_hash) "
            "VALUES (?1, 1, ?2, 'review', ?3, ?4, '{\"objective\":\"5d\",\"identity_policy\":\"role_worker_v1\"}', 0.0, '5d-test', "
            " 'verdict-normalization/v1', 'norm-rules-5d')",
            (f"tc-{task_id}", f"sha256:tc-{task_id}", task_id, workspace_id),
        )
        conn.execute(
            "INSERT INTO task_steps "
            "(id, task_id, step_index, action, target_file, status, result, created_at) "
            "VALUES (?1, ?2, 1, 'implement', 'f.py', 'pending', '', ?3)",
            (f"{task_id}-step-1", task_id, now),
        )
        conn.execute(
            "INSERT INTO role_contract_lineages "
            "(role_contract_lineage_id, task_id, workspace_id, role, created_by, authoritative_created_at) "
            "VALUES (?1, ?2, ?3, 'executor', '5d-test', '0.000000')",
            (lineage_id, task_id, workspace_id),
        )
        conn.execute(
            "INSERT INTO role_contract_revisions "
            "(role_contract_revision_id, role_contract_lineage_id, revision, supersedes_revision_id, "
            " canonical_payload_json, canonicalization_version, canonicalization_rules_hash, "
            " role_contract_hash, created_by, authoritative_created_at) "
            "VALUES (?1, ?2, 1, NULL, ?3, ?4, ?5, ?6, '5d-test', '0.000000')",
            (rcr_id, lineage_id, rc_payload, rc_c14n_version, rc_rules_hash, rc_hash),
        )
        conn.execute(
            "INSERT INTO task_step_role_contract_bindings "
            "(binding_id, workspace_id, task_id, step_id, role_contract_lineage_id, "
            " role_contract_revision_id, role_contract_revision, role_contract_hash, "
            " canonicalization_version, canonicalization_rules_hash, binding_revision, "
            " supersedes_binding_id, created_by, authoritative_created_at) "
            "VALUES (?1, ?9, ?2, ?3, ?4, ?5, 1, ?6, ?7, ?8, 1, NULL, '5d-test', '0.000000')",
            (
                step_binding_id, task_id, f"{task_id}-step-1", lineage_id, rcr_id,
                rc_hash, rc_c14n_version, rc_rules_hash, workspace_id,
            ),
        )
        conn.commit()
    finally:
        conn.close()
    return {"task_id": task_id, "workspace_instance_id": workspace_instance_id}


def _seed_unbound_task(task_db: str, task_id: str) -> None:
    """播种 task 行但**不写** binding/capture（CLI 旧路径创建的等价物）。"""
    conn = sqlite3.connect(task_db)
    try:
        conn.execute(
            "INSERT INTO tasks (id, title, description, creator, status, created_at, updated_at) "
            "VALUES (?1, 'unbound', '', 'cli-legacy', 'open', ?2, ?2)",
            (task_id, time.time()),
        )
        conn.commit()
    finally:
        conn.close()


def _seed_dangling_binding(task_db: str, task_id: str, workspace_instance_id: str) -> None:
    """播种 task + binding，但 binding 引用的 capture 行缺失（悬空 binding）。"""
    conn = sqlite3.connect(task_db)
    try:
        conn.execute(
            "INSERT INTO tasks (id, title, description, creator, status, created_at, updated_at) "
            "VALUES (?1, 'dangling', '', '5d-test', 'open', ?2, ?2)",
            (task_id, time.time()),
        )
        conn.execute(
            "INSERT INTO task_workspace_bindings "
            "(task_id, workspace_id, workspace_binding_id, workspace_capture_id, created_by, authoritative_created_at) "
            "VALUES (?1, 1, ?2, 'wc-does-not-exist', '5d-test', '0.000000')",
            (task_id, f"tb-{task_id}"),
        )
        conn.commit()
    finally:
        conn.close()


def _table_snapshot(task_db: str) -> dict:
    """零写入验收：读取关注表当前行数（表不存在则跳过）。"""
    conn = sqlite3.connect(task_db)
    try:
        snapshot = {}
        for table in _ZERO_WRITE_TABLES:
            try:
                snapshot[table] = conn.execute(
                    f"SELECT COUNT(*) FROM {table}"
                ).fetchone()[0]
            except sqlite3.Error:
                continue  # 表未创建则忽略
        return snapshot
    finally:
        conn.close()


# ----------------------------------------------------------------------
# 1) wire 级：真实 daemon 上的 task.next_action（禁 mock）
# ----------------------------------------------------------------------

class TestNextActionWireLevel:
    """进程级 wire 验收：真实 cw-daemon.exe + HTTPS/mTLS 的 task.next_action。"""

    def test_task_not_found_returns_structured_error(self, lease_env):
        client, tmp, task_db, _proc, _endpoint = lease_env
        ws = _ws_instance_for_root(tmp)
        # 族8 修正（2026-11-24）：让 instance 可被 principal 门禁解析，
        # 才能覆盖 handler 的「任务不存在/未授权」结构化错误。
        _seed_capture_only(task_db, ws, workspace_id=11, tag="T-5D-NOTFOUND")
        with pytest.raises(DaemonRemoteError) as exc:
            client.call("task.next_action", {
                "task_id": "T-5D-NOT-EXIST",
                "workspace_instance_id": ws,
            })
        # 非泄露错误：对未证明同 workspace 的 caller 统一该码（§3.2 规则 2）
        assert exc.value.code == "E_TASK_NOT_FOUND_OR_UNAUTHORIZED", exc.value
        assert "不存在" in exc.value.message, exc.value

    def test_task_no_binding_fail_closed(self, lease_env):
        """task 存在但无不可变 binding（CLI 旧路径创建）→ UNAVAILABLE（§3.2 规则 1）。"""
        client, tmp, task_db, _proc, _endpoint = lease_env
        ws = _ws_instance_for_root(tmp)
        task_id = "T-5D-UNBOUND"
        _seed_unbound_task(task_db, task_id)
        # 族8 修正（2026-11-24）：先让 instance 可被 principal 门禁解析
        # （只播 capture，不播 binding），否则请求会停在门禁、测不到规则 1。
        _seed_capture_only(task_db, ws, workspace_id=8, tag="T-5D-UNBOUND")
        with pytest.raises(DaemonRemoteError) as exc:
            client.call("task.next_action", {
                "task_id": task_id, "workspace_instance_id": ws,
            })
        assert exc.value.code == "E_WORKSPACE_AUTHORITY_UNAVAILABLE", exc.value
        assert "binding" in exc.value.message, exc.value

    def test_dangling_binding_capture_missing_fail_closed(self, lease_env):
        """binding 引用的 capture 行缺失（悬空）→ UNAVAILABLE（§3.2 规则 1）。"""
        client, tmp, task_db, _proc, _endpoint = lease_env
        ws = _ws_instance_for_root(tmp)
        task_id = "T-5D-DANGLING"
        _seed_dangling_binding(task_db, task_id, ws)
        # 族8 修正（2026-11-24）：先给 instance 播一行可解析 capture，让
        # principal 门禁放行；binding 引用的 capture id 仍然缺失 → 覆盖规则 1
        # 的悬空检测（原用例在门禁处即被截断）。
        _seed_capture_only(task_db, ws, workspace_id=10, tag="T-5D-DANGLING")
        with pytest.raises(DaemonRemoteError) as exc:
            client.call("task.next_action", {
                "task_id": task_id, "workspace_instance_id": ws,
            })
        assert exc.value.code == "E_WORKSPACE_AUTHORITY_UNAVAILABLE", exc.value
        assert "capture" in exc.value.message, exc.value

    def test_workspace_instance_mismatch_fail_closed(self, lease_env):
        """capture 链合法但请求 instance 不匹配 → MISMATCH（§3.2 规则 3）。"""
        client, tmp, task_db, _proc, _endpoint = lease_env
        ws = _ws_instance_for_root(tmp)
        task_id = "T-5D-MISMATCH"
        _seed_full_chain(task_db, task_id, ws, workspace_id=1)
        # 族8 修正（2026-11-24）：让请求携带的「另一个 instance」也能被
        # principal 门禁解析（只播 capture），才能走到 handler 的 mismatch
        # 规则 3（原用例在门禁处即被 E_PRINCIPAL_WORKSPACE_REQUIRED 截断）。
        _seed_capture_only(task_db, "ws-inst-other", workspace_id=9, tag="T-5D-OTHER")
        with pytest.raises(DaemonRemoteError) as exc:
            client.call("task.next_action", {
                "task_id": task_id,
                "workspace_instance_id": "ws-inst-other",  # 与 capture 不一致
            })
        assert exc.value.code == "E_WORKSPACE_AUTHORITY_MISMATCH", exc.value
        assert "不一致" in exc.value.message, exc.value

    def test_seeded_full_chain_ready_claim_rendered_fields(self, lease_env):
        """完整不可变链 → READY/CLAIM，核验 §6 L586 的全部渲染字段。"""
        client, tmp, task_db, _proc, _endpoint = lease_env
        # 独立 instance：daemon resolve_workspace_id_by_instance 对 capture 表
        # LIMIT 1 解析，多个 workspace 复用同一 instance 会解析到首个 capture →
        # E_WORKSPACE_AUTHORITY_MISMATCH。
        ws = _ws_instance_for_root(os.path.join(tmp, "T-5D-READY-CLAIM"))
        task_id = "T-5D-READY-CLAIM"
        _seed_full_chain(task_db, task_id, ws, workspace_id=2)

        result = client.call("task.next_action", {
            "task_id": task_id, "workspace_instance_id": ws,
        })
        assert result["task_id"] == task_id
        assert result["decision"] == "READY"
        assert result["action"] == "CLAIM"
        assert result["required_role"] == "executor"
        assert result["step_id"] == f"{task_id}-step-1"

        # task_contract：id / revision / hash 回显
        tc = result["task_contract"]
        assert tc == {"id": f"tc-{task_id}", "revision": 1, "hash": f"sha256:tc-{task_id}"}, tc

        # role_contract：id/revision/hash/c14n/skill/prompt/handoff 回显
        rc = result["role_contract"]
        assert rc["id"] == f"rcl-{task_id}-executor"
        assert rc["revision_id"] == f"rcr-{task_id}-1"
        assert rc["revision"] == 1
        assert rc["hash"].startswith("sha256:rc-")
        assert rc["canonicalization_version"] == "role-contract-c14n/v1"
        assert rc["skill_id"] == "skill-5d"
        assert rc["skill_version"] == "1.0"
        assert rc["prompt_template_id"] == "pt-5d"
        assert rc["handoff_to"] == ""

        # authorization：acting_role=executor、lease_role=implementer、READY 必须 lease+fencing
        # lease_role 按 daemon 37c825b 的刻意映射（next_action.rs:995-1010）：executor
        # 角色的可领取 lease 以 implementer 对外发布，避免 task.handoff 侧挂死；
        # acting_role 仍回显 executor。
        auth = result["authorization"]
        assert auth["acting_role"] == "executor"
        assert auth["lease_role"] == "implementer"
        assert auth["lease_required"] is True
        assert auth["fencing_required"] is True
        assert auth["different_session_from"] == ["reviewer"]

        # allowed/forbidden paths
        assert result["allowed_paths"] == ["src/"]
        assert result["forbidden_paths"] == ["target/"]

        # eligibility 与 blocking
        assert result["eligibility"]["verdict"] == "not_required_for_claim"
        assert result["blocking_conditions"] == []
        assert result["revision_hint"] is None

        # routing：system_evaluator，next=executor/claim_current_step
        routing = result["routing"]
        assert routing["origin_kind"] == "system_evaluator"
        assert routing["next_role"] == "executor"
        assert routing["next_action"] == "claim_current_step"
        assert any("可领取" in r for r in routing["reason"]), routing

        # next_session：executor 新会话非强制（must_be_new_session=false）
        ns = result["next_session"]
        assert ns == {
            "role": "executor",
            "task_id": task_id,
            "step_id": f"{task_id}-step-1",
            "must_be_new_session": False,
        }, ns

        # source：只读投影（task_status / contract hashes / evaluated_at）
        src = result["source"]
        assert src["task_status"] == "open"
        assert src["task_contract_hash"] == f"sha256:tc-{task_id}"
        assert src["role_contract_hash"].startswith("sha256:rc-")
        assert float(src["evaluated_at"]) > 0

        # 不泄露 from_role（系统查询无角色来源）
        assert "from_role" not in result

    def test_any_query_zero_write(self, lease_env):
        """任意 next_action 查询（成功 + 拒绝）都不得改动任何行（§6 L612）。"""
        client, tmp, task_db, _proc, _endpoint = lease_env
        ws = _ws_instance_for_root(os.path.join(tmp, "T-5D-ZERO-WRITE"))
        task_id = "T-5D-ZERO-WRITE"
        _seed_full_chain(task_db, task_id, ws, workspace_id=3)

        before = _table_snapshot(task_db)

        # 成功查询（READY/CLAIM）
        result = client.call("task.next_action", {
            "task_id": task_id, "workspace_instance_id": ws,
        })
        assert result["decision"] == "READY"
        # 重复查询（幂等）
        client.call("task.next_action", {"task_id": task_id, "workspace_instance_id": ws})
        # 拒绝查询（不存在 / 无 binding / 悬空 binding / mismatch）
        for bad in [
            {"task_id": "T-5D-NOT-EXIST", "workspace_instance_id": ws},
            {"task_id": "T-5D-UNBOUND-X", "workspace_instance_id": ws},
            {"task_id": task_id, "workspace_instance_id": "ws-inst-other"},
        ]:
            with pytest.raises(DaemonRemoteError):
                client.call("task.next_action", bad)

        after = _table_snapshot(task_db)
        changed = {t: (before.get(t), after.get(t)) for t in before if before[t] != after.get(t)}
        assert not changed, f"next_action 查询产生了写入: {changed}"


# ----------------------------------------------------------------------
# 2) CLI 进程级：真实 cw.py 子进程
# ----------------------------------------------------------------------

class TestNextActionCliProcess:
    r"""真实 `C:\Python314\python.exe cw.py task next-action` 子进程验收。"""

    def test_cli_json_ready_claim(self, lease_env):
        client, tmp, task_db, _proc, endpoint = lease_env
        ws = _ws_instance_for_root(os.path.join(tmp, "T-5D-CLI-READY"))
        task_id = "T-5D-CLI-READY"
        _seed_full_chain(task_db, task_id, ws, workspace_id=4)

        proc = _run_cw_cli(
            ["task", "next-action", task_id, "--workspace-instance-id", ws, "--json"],
            _cli_env(endpoint, tmp), tmp)
        _assert_ok(proc, f"next-action --json {task_id}")
        try:
            data = json.loads(proc.stdout)
        except json.JSONDecodeError as exc:
            pytest.fail(f"--json 输出不是合法 JSON:\n{_all_out(proc)} ({exc})")
        assert data["task_id"] == task_id
        assert data["decision"] == "READY"
        assert data["action"] == "CLAIM"
        assert data["routing"]["origin_kind"] == "system_evaluator"
        assert data["next_session"]["must_be_new_session"] is False
        # CLI 薄壳不得改写 daemon 决策：不输出 from_role、不注入本地补造字段
        assert "from_role" not in data

    def test_cli_human_readable_ready_claim(self, lease_env):
        client, tmp, task_db, _proc, endpoint = lease_env
        ws = _ws_instance_for_root(os.path.join(tmp, "T-5D-CLI-HUMAN"))
        task_id = "T-5D-CLI-HUMAN"
        _seed_full_chain(task_db, task_id, ws, workspace_id=5)

        proc = _run_cw_cli(
            ["task", "next-action", task_id, "--workspace-instance-id", ws],
            _cli_env(endpoint, tmp), tmp)
        _assert_ok(proc, f"next-action 人类可读 {task_id}")
        out = _all_out(proc)
        assert "系统派工" in out, out
        assert "决策: READY" in out, out
        assert "动作: CLAIM" in out, out
        assert "executor" in out, out
        # 人类可读渲染仍源自 daemon：显示路由来源（system_evaluator）
        assert "system_evaluator" in out, out

    def test_cli_json_error_not_found(self, lease_env):
        client, tmp, _task_db, _proc, endpoint = lease_env
        ws = _ws_instance_for_root(tmp)
        proc = _run_cw_cli(
            ["task", "next-action", "T-5D-CLI-NOT-EXIST",
             "--workspace-instance-id", ws, "--json"],
            _cli_env(endpoint, tmp), tmp)
        _assert_ok(proc, "next-action --json 不存在任务")
        data = json.loads(proc.stdout)
        assert data["ok"] is False
        assert data["code"] == "E_TASK_NOT_FOUND_OR_UNAUTHORIZED", data

    def test_cli_human_error_not_found(self, lease_env):
        client, tmp, _task_db, _proc, endpoint = lease_env
        ws = _ws_instance_for_root(tmp)
        proc = _run_cw_cli(
            ["task", "next-action", "T-5D-CLI-NOT-EXIST",
             "--workspace-instance-id", ws],
            _cli_env(endpoint, tmp), tmp)
        _assert_ok(proc, "next-action 人类可读不存在任务")
        out = _all_out(proc)
        assert "E_TASK_NOT_FOUND_OR_UNAUTHORIZED" in out, out
        assert "不存在" in out, out

    def test_cli_unresolved_authority_fails_closed(self, lease_env):
        """项目根可定位但 daemon 无唯一权威配对：前置拒绝，不本地派生 instance。"""
        client, tmp, _task_db, _proc, endpoint = lease_env
        # 独立子目录 + .git 标记，使项目根可定位；该 daemon registry 未注册它，
        # resolve_workspace_pair_from_daemon 必然 0 匹配 → fail-closed。
        proj = os.path.join(tmp, "no-authority-proj")
        os.makedirs(os.path.join(proj, ".git"), exist_ok=True)
        proc = _run_cw_cli(
            ["task", "next-action", "T-5D-NO-AUTHORITY", "--json"],
            _cli_env(endpoint, tmp), proj)
        _assert_ok(proc, "next-action 无权威配对")
        data = json.loads(proc.stdout)
        assert data["ok"] is False
        assert str(data["code"]).startswith("E_WORKSPACE_"), data
        assert "workspace_instance_id" in data["message"], data

    def test_cli_local_mode_fail_closed(self):
        """无 daemon 权威时 fail-closed 输出 E_DAEMON_UNAVAILABLE，不伪造决策。

        C1（20.6）：CLI local/auto 分支已退役，`mode=local` 不再是本地执行路径，
        而是与其它模式一致的 daemon 单轨 fail-closed（错误文案为 HTTP 不可用）。
        """
        tmp = tempfile.mkdtemp(prefix="cw_5d_local_")
        try:
            proc = _run_cw_cli(
                ["task", "next-action", "T-5D-LOCAL", "--json"],
                _cli_env("", tmp, mode="local"), tmp)
            _assert_ok(proc, "local 模式 next-action")
            data = json.loads(proc.stdout)
            assert data["ok"] is False
            assert data["code"] == "E_DAEMON_UNAVAILABLE", data
            assert "daemon" in data["message"], data
        finally:
            shutil.rmtree(tmp, ignore_errors=True)

    @pytest.mark.baseline_exempt(
        reason="沙箱黑名单拦截 schtasks.exe，enterprise 模式 CLI daemon 自愈中介启动"
               "（WMI→schtasks 备选）被拒，失败文案为「daemon 自愈失败（ensure/spawn "
               "均未就绪）」而非断言的「连接失败/无法连接」；fail-closed 本身成立"
               "（E_DAEMON_UNAVAILABLE 不回退本地 SQLite），属环境性假阳性"
               "（REQ-PYTEST-BASELINE step#1，同 failure-ledger autostart_windows 1F 口径）",
    )
    def test_cli_enterprise_daemon_unavailable_fail_closed(self):
        """enterprise 模式 daemon 不可用：fail-closed，不回退本地 SQLite。"""
        tmp = tempfile.mkdtemp(prefix="cw_5d_unavail_")
        try:
            fake_endpoint = "https://127.0.0.1:1"
            proc = _run_cw_cli(
                ["task", "next-action", "T-5D-UNAVAIL", "--json"],
                _cli_env(fake_endpoint, tmp, mode="enterprise"), tmp)
            _assert_ok(proc, "enterprise 无 daemon next-action")
            data = json.loads(proc.stdout)
            assert data["ok"] is False
            assert data["code"] == "E_DAEMON_UNAVAILABLE", data
            # 若静默回退本地 SQLite，不会出现 daemon 连接失败消息
            assert "连接失败" in data["message"] or "无法连接" in data["message"], data
        finally:
            shutil.rmtree(tmp, ignore_errors=True)


# ----------------------------------------------------------------------
# 3) Skill/discovery 独立证据（5C 交付物）
# ----------------------------------------------------------------------

class TestNextActionSkillDiscovery:
    """5C 交付的 Skill/discovery 文件存在性与结构约束（只读检查）。"""

    def test_skill_md_present_with_frontmatter(self):
        assert os.path.isfile(_SKILL_MD), f"缺失 SKILL.md: {_SKILL_MD}"
        with open(_SKILL_MD, encoding="utf-8") as f:
            content = f.read()
        assert content.startswith("---"), "SKILL.md 必须含 YAML frontmatter"
        assert "name: cw-task-loop" in content, "frontmatter 缺 name"
        assert "description:" in content, "frontmatter 缺 description"
        assert "## Fixed Procedure" in content, "缺 Fixed Procedure 节"
        assert "## Role Card Rendering" in content, "缺 Role Card Rendering 节"
        assert "## Forbidden Shortcuts" in content, "缺 Forbidden Shortcuts 节"

    def test_skill_user_guide_present(self):
        assert os.path.isfile(_SKILL_USER_GUIDE), f"缺失 user-guide.md: {_SKILL_USER_GUIDE}"
        with open(_SKILL_USER_GUIDE, encoding="utf-8") as f:
            content = f.read()
        assert len(content.strip()) > 200, "user-guide.md 内容过短"
        assert "next-action" in content, "user-guide 未说明调用方式"
        assert "must_be_new_session" in content or "新会话" in content, \
            "user-guide 未说明窗口/会话独立性"

    def test_skill_read_only_contract(self):
        """Skill 只读约束：不得引导任何 mutation 作为本 Skill 动作。"""
        with open(_SKILL_MD, encoding="utf-8") as f:
            content = f.read()
        for forbidden in ("不得调用任何 mutation", "不得领取步骤", "不得伪造"):
            assert forbidden in content, f"SKILL.md 缺少只读约束: {forbidden}"
        # 每次 report/verdict 后重新查询（不轻信自然语言）
        assert "每次 report 或 verdict 后重新查询" in content
