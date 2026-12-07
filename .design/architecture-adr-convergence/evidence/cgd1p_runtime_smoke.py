#!/usr/bin/env python3
"""CG-D1P-RUNTIME 能力冒烟：C1 正文三级回源 + C2 trigram/LIKE 检索 + D2 观测面。"""
from __future__ import annotations

import json
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402


def call(client, method, params):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call_fn = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call_fn(method, params)


WSI = "4baea3ff12c2ea5c"


def main() -> int:
    client = get_daemon_client()

    # D2 观测面：query.status 的 codegraph_source
    status = call(client, "query.status", {"workspace_instance_id": WSI})
    src = status.get("codegraph_source")
    print("query.status.codegraph_source:", json.dumps(src, ensure_ascii=False))

    # C1：符号正文三级回源（workspace.file.symbol_content）
    c1 = call(client, "workspace.file.symbol_content", {
        "workspace_instance_id": WSI,
        "file_path": "rust_ext/src/daemon/services/search.rs",
        "symbol_name": "query_graph_search",
    })
    body = c1.get("content") or c1.get("text") or ""
    print("C1 symbol_content keys:", sorted(c1.keys()))
    print("C1 content_len:", len(body))
    print("C1 head:", body[:160].replace("\n", "\\n"))

    # C2：search_symbols（graph 库或 legacy 库的符号检索）
    c2 = call(client, "mcp.daemon_client.sql_fallback_search_symbols", {
        "query": "query_graph_search",
        "limit": 5,
        "workspace_instance_id": WSI,
        "workspace_id": 1,
        "cwd": "c:/git_work/callwarden",
    })
    results = c2.get("symbols") if isinstance(c2, dict) else c2
    print("C2 results_count:", len(results) if results is not None else None)
    print("C2 first:", json.dumps(results[0], ensure_ascii=False)[:300] if results else None)
    return 0


if __name__ == "__main__":
    sys.exit(main())
