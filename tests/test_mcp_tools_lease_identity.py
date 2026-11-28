"""MCP lease 工具 identity 组装契约（T-1795907559955-209aa40c AC-01-3/4/5）

缺陷背景：
- `server/tools/tools_lease.py` 的 lease_acquire/renew/release 曾把
  `agent_id`/`session_id`/`model_id` 作为**顶层扁平字段**透传，从不组装
  `identity`；daemon 侧 `parse_action_identity(params)` 只读
  `params["identity"]`（rust_ext/src/daemon/task_collab_shared.rs:108-112，
  无扁平回退），identity 为 None 时 `task_collab_lease.rs:1295-1301` 直接抛
  `E_IDENTITY_INCOMPLETE`，导致 MCP `lease_acquire` 恒失败。
- CLI 对照实现（cli/main.py:16597）发送 `{**identity, "role": role}`。

本文件锁定修复后的工具壳契约：
1. `agent_instance_id` 非空时并入 `identity`，空串/缺省时不并入；
2. 三个工具的 RPC params 为
   `{task_id, role, identity:{agent_id, session_id, model_id, role}, ...}`
   （renew 额外含 token，release 不含 ttl_seconds），顶层无扁平三键；
3. identity.role 恒等于 `role` 参数（含默认 implementer 与显式 reviewer）；
4. 空字段原样为空串透传，工具壳**不填任何默认值**，且**不本地短路**返回
   `E_IDENTITY_INCOMPLETE`（deny 决策归属 daemon）。

所有用例经 stub `_route` 捕获 params，禁止真连 daemon（共享状态污染）。
"""

import inspect
import socket

import pytest

from callwarden.server.tools import tools_lease

# 工具壳不得使用的「默认身份占位值」（硬约束：禁 or "unknown"/hostname/"mcp"）
_FORBIDDEN_DEFAULT_FILLERS = {"unknown", "mcp", socket.gethostname(), "localhost"}

LEASE_WRITE_TOOLS = ("lease_acquire", "lease_renew", "lease_release")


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

    monkeypatch.setattr(tools_lease, "_route", _fake)
    return calls


@pytest.fixture
def tools(stub_route):
    # stub 必须先于 register 生效并不影响注册本身；注册只读装饰器。
    return _register(tools_lease)


def _identity_of(calls):
    assert len(calls) == 1, f"应恰好一次 _route 调用，实际 {calls}"
    return calls[0][1]["identity"]


# ============================================================
# 1. helper 单元契约：_lease_holder_identity
# ============================================================


class TestLeaseHolderIdentityHelper:
    def test_helper_is_module_level_private_and_shared(self):
        """helper 必须是模块级私有函数，供三个工具共用（不是每工具一份）。"""
        assert callable(tools_lease._lease_holder_identity)
        assert tools_lease._lease_holder_identity.__name__.startswith("_")
        assert inspect.isfunction(tools_lease._lease_holder_identity)
        assert inspect.getmodule(
            tools_lease._lease_holder_identity) is tools_lease

    def test_helper_includes_agent_instance_id_when_non_empty(self):
        identity = tools_lease._lease_holder_identity(
            "agent-1", "sess-1", "model-1", "implementer", "inst-x")
        assert identity == {
            "agent_id": "agent-1",
            "session_id": "sess-1",
            "model_id": "model-1",
            "role": "implementer",
            "agent_instance_id": "inst-x",
        }

    def test_helper_omits_agent_instance_id_when_empty(self):
        for empty in ("", None):
            identity = tools_lease._lease_holder_identity(
                "agent-1", "sess-1", "model-1", "implementer", empty)
            assert "agent_instance_id" not in identity, (
                f"agent_instance_id={empty!r} 不应并入 identity：{identity}")
            assert identity == {
                "agent_id": "agent-1",
                "session_id": "sess-1",
                "model_id": "model-1",
                "role": "implementer",
            }

    def test_helper_omits_agent_instance_id_when_arg_omitted(self):
        identity = tools_lease._lease_holder_identity(
            "agent-1", "sess-1", "model-1", "implementer")
        assert "agent_instance_id" not in identity

    @pytest.mark.parametrize("empty_field", ["agent_id", "session_id", "model_id"])
    def test_helper_does_not_fill_defaults(self, empty_field):
        """空字段原样为空串，绝不补齐 unknown/hostname/mcp 等占位值。"""
        args = {
            "agent_id": "agent-1",
            "session_id": "sess-1",
            "model_id": "model-1",
            "role": "implementer",
        }
        args[empty_field] = ""
        identity = tools_lease._lease_holder_identity(
            args["agent_id"], args["session_id"], args["model_id"], args["role"])
        assert identity[empty_field] == ""
        assert identity[empty_field] not in _FORBIDDEN_DEFAULT_FILLERS
        # 其余字段不受影响（无交叉填充）
        for other in ("agent_id", "session_id", "model_id"):
            if other != empty_field:
                assert identity[other] == args[other]


# ============================================================
# 2. 工具壳：identity 嵌套 + agent_instance_id
# ============================================================


class TestLeaseToolsAssembleNestedIdentity:
    def test_lease_acquire_passes_agent_instance_id(self, tools, stub_route):
        tools["lease_acquire"](
            task_id="T-1", role="implementer", agent_id="agent-1",
            session_id="sess-1", model_id="model-1",
            agent_instance_id="inst-x")
        identity = _identity_of(stub_route)
        assert identity["agent_instance_id"] == "inst-x"

    def test_lease_renew_passes_agent_instance_id(self, tools, stub_route):
        tools["lease_renew"](
            task_id="T-1", role="implementer", token="tok",
            agent_id="agent-1", session_id="sess-1", model_id="model-1",
            agent_instance_id="inst-x")
        identity = _identity_of(stub_route)
        assert identity["agent_instance_id"] == "inst-x"

    def test_lease_release_passes_agent_instance_id(self, tools, stub_route):
        tools["lease_release"](
            task_id="T-1", role="implementer", token="tok",
            agent_id="agent-1", session_id="sess-1", model_id="model-1",
            agent_instance_id="inst-x")
        identity = _identity_of(stub_route)
        assert identity["agent_instance_id"] == "inst-x"

    @pytest.mark.parametrize("tool_name", LEASE_WRITE_TOOLS)
    def test_agent_instance_id_absent_when_not_passed(
            self, tools, stub_route, tool_name):
        kwargs = {
            "task_id": "T-1", "role": "implementer",
            "agent_id": "agent-1", "session_id": "sess-1", "model_id": "model-1",
        }
        if tool_name != "lease_acquire":
            kwargs["token"] = "tok"
        tools[tool_name](**kwargs)
        identity = _identity_of(stub_route)
        assert "agent_instance_id" not in identity or \
            identity.get("agent_instance_id") == ""


# ============================================================
# 3. 工具壳：params 形状（严格 ==，含顶层扁平键缺席）
# ============================================================


class TestLeaseToolsParamsShape:
    def test_lease_acquire_params_exact(self, tools, stub_route):
        tools["lease_acquire"](
            task_id="T-1", role="implementer", agent_id="agent-1",
            session_id="sess-1", model_id="model-1")
        assert stub_route == [
            ("lease.acquire",
             {"task_id": "T-1",
              "role": "implementer",
              "identity": {"agent_id": "agent-1", "session_id": "sess-1",
                           "model_id": "model-1", "role": "implementer"},
              "ttl_seconds": 3600.0},
             "PROTECTED_MUTATION"),
        ]

    def test_lease_renew_params_exact(self, tools, stub_route):
        tools["lease_renew"](
            task_id="T-1", role="implementer", token="tok",
            agent_id="agent-1", session_id="sess-1", model_id="model-1",
            ttl_seconds=120.0)
        assert stub_route == [
            ("lease.renew",
             {"task_id": "T-1",
              "role": "implementer",
              "token": "tok",
              "identity": {"agent_id": "agent-1", "session_id": "sess-1",
                           "model_id": "model-1", "role": "implementer"},
              "ttl_seconds": 120.0},
             "PROTECTED_MUTATION"),
        ]

    def test_lease_release_params_exact_and_has_no_ttl(self, tools, stub_route):
        tools["lease_release"](
            task_id="T-1", role="implementer", token="tok",
            agent_id="agent-1", session_id="sess-1", model_id="model-1")
        assert stub_route == [
            ("lease.release",
             {"task_id": "T-1",
              "role": "implementer",
              "token": "tok",
              "identity": {"agent_id": "agent-1", "session_id": "sess-1",
                           "model_id": "model-1", "role": "implementer"}},
             "PROTECTED_MUTATION"),
        ]
        assert "ttl_seconds" not in stub_route[0][1]

    @pytest.mark.parametrize("tool_name", LEASE_WRITE_TOOLS)
    def test_no_flat_identity_keys_at_top_level(
            self, tools, stub_route, tool_name):
        kwargs = {
            "task_id": "T-1", "role": "implementer",
            "agent_id": "agent-1", "session_id": "sess-1", "model_id": "model-1",
            "agent_instance_id": "inst-x",
        }
        if tool_name != "lease_acquire":
            kwargs["token"] = "tok"
        tools[tool_name](**kwargs)
        params = stub_route[0][1]
        for flat_key in ("agent_id", "session_id", "model_id",
                         "agent_instance_id"):
            assert flat_key not in params, (
                f"{tool_name} 顶层不应含扁平 {flat_key}，实际 {params}")
        assert params["identity"]["agent_instance_id"] == "inst-x"


# ============================================================
# 4. 工具壳：空字段 fail-closed 归属 daemon（不填默认值、不本地短路）
# ============================================================


class TestLeaseToolsFailClosedBelongsToDaemon:
    @pytest.mark.parametrize("tool_name", LEASE_WRITE_TOOLS)
    @pytest.mark.parametrize("empty_field", ["agent_id", "session_id", "model_id"])
    def test_empty_field_passthrough_as_empty_string(
            self, tools, stub_route, tool_name, empty_field):
        kwargs = {
            "task_id": "T-1", "role": "implementer",
            "agent_id": "agent-1", "session_id": "sess-1", "model_id": "model-1",
        }
        kwargs[empty_field] = ""
        if tool_name != "lease_acquire":
            kwargs["token"] = "tok"
        tools[tool_name](**kwargs)

        identity = _identity_of(stub_route)
        assert identity[empty_field] == ""
        assert identity[empty_field] not in _FORBIDDEN_DEFAULT_FILLERS, (
            f"工具壳不得为 {empty_field} 填默认值：{identity}")

    @pytest.mark.parametrize("tool_name", LEASE_WRITE_TOOLS)
    def test_all_identity_fields_empty_does_not_short_circuit(
            self, tools, stub_route, tool_name):
        """四字段全空时工具壳仍照常下发，不本地抛 E_IDENTITY_INCOMPLETE。

        daemon 侧四字段校验（task_collab_shared.rs:149-156）负责 fail-closed。
        """
        kwargs = {"task_id": "T-1", "role": "implementer"}
        if tool_name != "lease_acquire":
            kwargs.update({"token": "tok"})
        # 不应抛任何本地异常（stub _route 无条件成功）
        result = tools[tool_name](**kwargs)
        assert result == {"ok": True}
        identity = _identity_of(stub_route)
        assert identity == {
            "agent_id": "", "session_id": "", "model_id": "",
            "role": "implementer",
        }


# ============================================================
# 5. identity.role 恒等于 role 参数（含默认 implementer / 显式 reviewer）
# ============================================================


class TestLeaseToolsIdentityRoleMirrorsRoleParam:
    def test_acquire_default_role_is_implementer(self, tools, stub_route):
        tools["lease_acquire"](task_id="T-1")
        params = stub_route[0][1]
        assert params["role"] == "implementer"
        assert params["identity"]["role"] == params["role"]

    @pytest.mark.parametrize("tool_name", LEASE_WRITE_TOOLS)
    @pytest.mark.parametrize("role", ["implementer", "reviewer", "tester"])
    def test_identity_role_equals_role_param(
            self, tools, stub_route, tool_name, role):
        kwargs = {
            "task_id": "T-1", "role": role,
            "agent_id": "agent-1", "session_id": "sess-1", "model_id": "model-1",
        }
        if tool_name != "lease_acquire":
            kwargs["token"] = "tok"
        tools[tool_name](**kwargs)
        params = stub_route[0][1]
        assert params["role"] == role
        assert params["identity"]["role"] == role

    def test_acquire_role_override_reviewer(self, tools, stub_route):
        tools["lease_acquire"](task_id="T-1", role="reviewer")
        params = stub_route[0][1]
        assert params["role"] == "reviewer"
        assert params["identity"]["role"] == "reviewer"
