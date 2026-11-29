"""MCP collab 写工具 identity 组装契约（T-1795907562857-cd8df6dc AC-02-1/2/3/4）

缺陷背景：
- `server/tools/tools_collab.py` 的 append_evidence / task_remediation_create /
  task_step_resolve 曾把 `identity_role`/`identity_agent_id`/`identity_session_id`/
  `identity_model_id` 作为**顶层扁平字段**透传；daemon 侧对这些扁平键零引用
  （symbol-anchor §2 反证：`grep identity_agent_id rust_ext/src/daemon/*.rs`
  零命中），`parse_action_identity` 只读 `params["identity"]`
  （rust_ext/src/daemon/task_collab_shared.rs:108-112，无扁平回退），
  故四字段从未到达 daemon，holder 校验被「空 identity」静默绕过。
- 同文件 `submit_verdict`（tools_collab.py:236-243）已是正确样板：
  嵌套 identity dict、agent_instance_id 键恒在。

本文件锁定修复后的工具壳契约：
1. 三工具 identity 键集恰为 5（agent_id/agent_instance_id/session_id/model_id/
   role），**空串字段原样保留**（不省略、不填默认值）——与 lease 工具
   （空 instance 不并入）刻意不同：collab 写路径沿用 submit_verdict 样板；
2. identity.role 恒等于 identity_role 参数（默认 implementer，显式传入覆盖）；
3. wire params 顶层无任何 identity_* 扁平键；
4. 四字段全空时工具壳仍照常透传 _route（**不本地短路** E_IDENTITY_REQUIRED，
   deny 决策归属 daemon fail-closed）。

所有用例经 stub `_route` 捕获 params，禁止真连 daemon（共享状态污染）。
"""

import socket

import pytest

from callwarden.server.tools import tools_collab

# 工具壳不得使用的「默认身份占位值」（硬约束：禁 or "unknown"/hostname/"mcp"）
_FORBIDDEN_DEFAULT_FILLERS = {"unknown", "mcp", socket.gethostname(), "localhost"}

COLLAB_IDENTITY_WRITE_TOOLS = (
    "append_evidence", "task_remediation_create", "task_step_resolve",
)

_IDENTITY_KEYS = {"agent_id", "agent_instance_id", "session_id",
                  "model_id", "role"}

_FLAT_IDENTITY_KEYS = ("identity_role", "identity_agent_id",
                       "identity_agent_instance_id", "identity_session_id",
                       "identity_model_id")


def _register(module):
    """把工具模块注册到极简假 MCP，返回 {tool_name: fn}。"""
    registrations = {}

    class _FakeMCP:
        @staticmethod
        def tool(name=None):
            def decorator(fn):
                registrations[fn.__name__] = fn
                return fn

            return decorator

    module.register(_FakeMCP())
    return registrations


@pytest.fixture
def stub_route(monkeypatch):
    """替换模块级 `_route`，返回捕获列表 [(method, params, op_class)]。"""
    calls = []

    def _fake(method, params, op_class):
        calls.append((method, dict(params), op_class))
        return {"ok": True}

    monkeypatch.setattr(tools_collab, "_route", _fake)
    return calls


@pytest.fixture
def tools(stub_route):
    # stub 必须先于 register 生效并不影响注册本身；注册只读装饰器。
    return _register(tools_collab)


def _identity_of(calls):
    assert len(calls) == 1, f"应恰好一次 _route 调用，实际 {calls}"
    return calls[0][1]["identity"]


def _base_kwargs(tool_name, **overrides):
    """各工具的最小合法调用参数（identity_* 之外的业务必填项）。"""
    kwargs = {
        "append_evidence": {
            "task_id": "T-1", "step_id": "S-1", "evidence_id": "E-1",
            "evidence_type": "test_run",
            "manifest_path": "docs/evidence/e1.json",
        },
        "task_remediation_create": {
            "task_id": "T-1", "source_step_id": "S-fail",
            "request_id": "req-1", "lease_token": "tok-1",
            "fencing_counter": 1,
        },
        "task_step_resolve": {
            "task_id": "T-1", "failed_step_id": "S-fail",
            "remediation_step_id": "S-fix", "request_id": "req-2",
            "evidence_path": "docs/evidence/fix.json",
            "evidence_hash": "sha256:abc", "lease_token": "tok-2",
            "fencing_counter": 2,
        },
    }[tool_name]
    kwargs.update(overrides)
    return kwargs


# ============================================================
# 1. identity 键集严格断言（5 键恒在；instance 空串时也在）
# ============================================================


class TestCollabIdentityKeySet:
    @pytest.mark.parametrize("tool_name", COLLAB_IDENTITY_WRITE_TOOLS)
    def test_identity_has_exactly_five_keys(self, tools, stub_route, tool_name):
        """identity dict 键集恰为 5（submit_verdict 样板同形）。"""
        tools[tool_name](**_base_kwargs(
            tool_name,
            identity_agent_id="agent-1", identity_session_id="sess-1",
            identity_model_id="model-1"))
        identity = _identity_of(stub_route)
        assert set(identity.keys()) == _IDENTITY_KEYS, (
            f"{tool_name} identity 键集应为 5 键，实际 {sorted(identity)}")

    @pytest.mark.parametrize("tool_name", COLLAB_IDENTITY_WRITE_TOOLS)
    def test_agent_instance_id_key_always_present_even_empty(
            self, tools, stub_route, tool_name):
        """agent_instance_id 键恒在：缺省（空串）时保留空串，不省略。"""
        tools[tool_name](**_base_kwargs(
            tool_name,
            identity_agent_id="agent-1", identity_session_id="sess-1",
            identity_model_id="model-1"))
        identity = _identity_of(stub_route)
        assert "agent_instance_id" in identity
        assert identity["agent_instance_id"] == ""

    @pytest.mark.parametrize("tool_name", COLLAB_IDENTITY_WRITE_TOOLS)
    def test_identity_is_real_dict_not_json_string(
            self, tools, stub_route, tool_name):
        """identity 必须是真 dict，不得是 JSON 字符串（工具壳只做形状适配）。"""
        tools[tool_name](**_base_kwargs(tool_name))
        identity = _identity_of(stub_route)
        assert isinstance(identity, dict)


# ============================================================
# 2. identity_agent_instance_id 透传
# ============================================================


class TestAgentInstanceIdPassthrough:
    @pytest.mark.parametrize("tool_name", COLLAB_IDENTITY_WRITE_TOOLS)
    def test_agent_instance_id_passthrough(self, tools, stub_route, tool_name):
        tools[tool_name](**_base_kwargs(
            tool_name,
            identity_agent_id="agent-1", identity_session_id="sess-1",
            identity_model_id="model-1",
            identity_agent_instance_id="inst-t2-20261129-01"))
        identity = _identity_of(stub_route)
        assert identity["agent_instance_id"] == "inst-t2-20261129-01"

    @pytest.mark.parametrize("tool_name", COLLAB_IDENTITY_WRITE_TOOLS)
    def test_agent_instance_id_empty_string_preserved(
            self, tools, stub_route, tool_name):
        """显式传空串 → 原样为空串（不省略、不填默认值）。"""
        tools[tool_name](**_base_kwargs(
            tool_name,
            identity_agent_id="agent-1", identity_session_id="sess-1",
            identity_model_id="model-1", identity_agent_instance_id=""))
        identity = _identity_of(stub_route)
        assert identity["agent_instance_id"] == ""


# ============================================================
# 3. wire 形状：顶层无扁平 identity_* 键
# ============================================================


class TestWireHasNoFlatIdentityKeys:
    @pytest.mark.parametrize("tool_name", COLLAB_IDENTITY_WRITE_TOOLS)
    def test_no_flat_identity_keys_at_top_level(
            self, tools, stub_route, tool_name):
        """wire params 顶层含 dict 型 identity，且无任何 identity_* 扁平键。"""
        tools[tool_name](**_base_kwargs(
            tool_name,
            identity_agent_id="agent-1", identity_session_id="sess-1",
            identity_model_id="model-1", identity_agent_instance_id="inst-1"))
        params = stub_route[0][1]
        assert "identity" in params and isinstance(params["identity"], dict)
        for flat_key in _FLAT_IDENTITY_KEYS:
            assert flat_key not in params, (
                f"{tool_name} 顶层不应含扁平 {flat_key}，实际 {params}")

    @pytest.mark.parametrize("tool_name", COLLAB_IDENTITY_WRITE_TOOLS)
    def test_rpc_method_and_op_class_unchanged(
            self, tools, stub_route, tool_name):
        """identity 改形状不影响 RPC 真名与 op_class。"""
        tools[tool_name](**_base_kwargs(tool_name))
        method, _params, op_class = stub_route[0]
        expected = {
            "append_evidence": ("evidence.append", "GOVERNANCE_WRITE"),
            "task_remediation_create":
                ("task.remediation.create", "PROTECTED_MUTATION"),
            "task_step_resolve": ("task.step.resolve", "PROTECTED_MUTATION"),
        }[tool_name]
        assert (method, op_class) == expected


# ============================================================
# 4. 空值 fail-closed 归属 daemon（不填默认值、不本地短路）
# ============================================================


class TestFailClosedBelongsToDaemon:
    @pytest.mark.parametrize("tool_name", COLLAB_IDENTITY_WRITE_TOOLS)
    @pytest.mark.parametrize("empty_field", ["agent_id", "session_id",
                                             "model_id"])
    def test_empty_field_passthrough_as_empty_string(
            self, tools, stub_route, tool_name, empty_field):
        """空字段原样为空串透传，绝不补齐 unknown/hostname/mcp 等占位值。"""
        kwargs = _base_kwargs(
            tool_name,
            identity_agent_id="agent-1", identity_session_id="sess-1",
            identity_model_id="model-1")
        kwargs[f"identity_{empty_field}"] = ""
        tools[tool_name](**kwargs)

        identity = _identity_of(stub_route)
        assert identity[empty_field] == ""
        assert identity[empty_field] not in _FORBIDDEN_DEFAULT_FILLERS, (
            f"工具壳不得为 {empty_field} 填默认值：{identity}")

    @pytest.mark.parametrize("tool_name", COLLAB_IDENTITY_WRITE_TOOLS)
    def test_all_identity_fields_empty_does_not_short_circuit(
            self, tools, stub_route, tool_name):
        """四字段全空时工具壳仍照常下发，不本地抛 E_IDENTITY_REQUIRED。

        daemon 侧校验（task_collab_evidence.rs:77-83 等）负责 fail-closed；
        工具壳本地短路会让 error shape 与 daemon 不一致。
        """
        # 不应抛任何本地异常（stub _route 无条件成功）
        result = tools[tool_name](**_base_kwargs(tool_name))
        assert result == {"ok": True}
        identity = _identity_of(stub_route)
        assert identity == {
            "agent_id": "", "agent_instance_id": "",
            "session_id": "", "model_id": "", "role": "implementer",
        }

    @pytest.mark.parametrize("tool_name", COLLAB_IDENTITY_WRITE_TOOLS)
    def test_forbidden_default_fillers_not_used(self, tools, stub_route,
                                                tool_name):
        """全空 identity 中不得出现任何占位值（unknown/hostname/mcp/localhost）。"""
        tools[tool_name](**_base_kwargs(tool_name))
        identity = _identity_of(stub_route)
        for key, value in identity.items():
            assert value not in _FORBIDDEN_DEFAULT_FILLERS, (
                f"{tool_name} identity[{key!r}]={value!r} 疑似默认值填充")


# ============================================================
# 5. identity.role 恒等于 identity_role 参数（默认/显式覆盖）
# ============================================================


class TestIdentityRoleMirrorsRoleParam:
    @pytest.mark.parametrize("tool_name", COLLAB_IDENTITY_WRITE_TOOLS)
    def test_default_role_is_implementer(self, tools, stub_route, tool_name):
        """三个工具 identity_role 默认均为 implementer。"""
        tools[tool_name](**_base_kwargs(tool_name))
        identity = _identity_of(stub_route)
        assert identity["role"] == "implementer"

    @pytest.mark.parametrize("tool_name", COLLAB_IDENTITY_WRITE_TOOLS)
    @pytest.mark.parametrize("role", ["implementer", "reviewer", "tester"])
    def test_explicit_role_overrides(self, tools, stub_route, tool_name, role):
        """显式传入 identity_role 时覆盖默认值。"""
        tools[tool_name](**_base_kwargs(tool_name, identity_role=role))
        identity = _identity_of(stub_route)
        assert identity["role"] == role

    @pytest.mark.parametrize("tool_name", COLLAB_IDENTITY_WRITE_TOOLS)
    def test_identity_role_not_clobbered_by_fillers(
            self, tools, stub_route, tool_name):
        """identity.role 与 identity_role 参数一致，不被任何默认值逻辑改写。"""
        tools[tool_name](**_base_kwargs(
            tool_name, identity_role="reviewer",
            identity_agent_id="a", identity_session_id="s",
            identity_model_id="m", identity_agent_instance_id="i"))
        identity = _identity_of(stub_route)
        assert identity["role"] == "reviewer"
        assert identity == {"agent_id": "a", "agent_instance_id": "i",
                            "session_id": "s", "model_id": "m",
                            "role": "reviewer"}
