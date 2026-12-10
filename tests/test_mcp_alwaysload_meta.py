"""alwaysLoad 元数据锁定：仅 3 个核心工具在 wire `_meta` 中声明 alwaysLoad。

背景：MCP 工具面 257 个，Claude Code 等宿主默认把 MCP 工具藏在 ToolSearch 后；
服务端在工具 `_meta['anthropic/alwaysLoad']=true` 声明后，对应工具常驻可见。

注意字段名：Python SDK 属性名是 `meta`，但 wire 序列化 alias 是 `_meta`
（mcp.types.Tool.model_fields['meta'].alias == '_meta'），正是 Claude Code 读取的字段。
本测试同时验证属性层与 wire 序列化层，防止 SDK 升级改 alias 后静默失效。
"""

from __future__ import annotations

import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))

EXPECTED_ALWAYS_LOAD = {
    "search_symbols",
    "work_next_job",
    "blast_radius",
}


def _registered_tools():
    """进程内注册全部工具（不需要 daemon：list_tools 不触发工具调用）。"""
    asyncio = pytest.importorskip("asyncio")
    mcp_pkg = pytest.importorskip("mcp.server.fastmcp")
    tools_mod = pytest.importorskip("callwarden.server.tools")

    async def collect():
        server = mcp_pkg.FastMCP("alwaysload-probe")
        tools_mod.register_all(server)
        return await server.list_tools()

    return asyncio.run(collect())


def test_only_three_tools_carry_alwaysload():
    tools = _registered_tools()
    marked = {
        t.name for t in tools
        if (getattr(t, "meta", None) or {}).get("anthropic/alwaysLoad") is True
    }
    assert marked == EXPECTED_ALWAYS_LOAD, (
        f"alwaysLoad 标记不符：expected={sorted(EXPECTED_ALWAYS_LOAD)}, got={sorted(marked)}"
    )


def test_wire_serialization_uses__meta_alias():
    """wire 字段名必须是 `_meta`（alias），否则 Claude Code 读不到。"""
    tools = _registered_tools()
    work = next(t for t in tools if t.name == "work_next_job")
    wire = work.model_dump(by_alias=True, exclude_none=True)
    assert wire.get("_meta") == {"anthropic/alwaysLoad": True}
    assert "meta" not in wire, "wire 不应同时出现未别名的 meta 字段"


def test_other_tools_have_no_meta():
    tools = _registered_tools()
    others = [t for t in tools if t.name not in EXPECTED_ALWAYS_LOAD]
    assert all(not getattr(t, "meta", None) for t in others), (
        f"非核心工具不应带 meta: {[t.name for t in others if t.meta][:10]}"
    )


def test_tool_count_unchanged():
    """加元数据不得改变工具面数量。"""
    assert len(_registered_tools()) == 257
