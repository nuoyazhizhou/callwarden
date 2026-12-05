# CG-A1 端到端双读对拍：daemon query.file RPC（K 层切面）vs 旧库 callwarden.db 直查
#
# 前置：已部署含 CG-A1 切面的 daemon（query.file 走 K 层 view_api::file_symbols）
# 口径：name/kind/start_line/end_line 集合差异 0（已披露字段差异见 view_symbol_json 注释）
#
# 用法：python cga1_dual_read_compare.py
import os
import sys
import json
import sqlite3

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

client = get_daemon_client()


def call_daemon_rpc(method: str, params: dict):
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call(method, params)

HOME = os.path.expanduser("~")
REGISTRY = os.path.join(HOME, ".callwarden", "daemon", "registry.db")
GOV = os.path.join(HOME, ".callwarden", "governance.db")
LEGACY = os.path.join(HOME, ".callwarden", "callwarden.db")

WORKSPACE_ROOT = r"c:\git_work\callwarden"

# 对拍文件：选择本次改动未触及、两边投影均稳定的文件
TARGET_FILES = [
    r"rust_ext\src\daemon\graph_store\blob_store.rs",
    r"rust_ext\src\daemon\workspace.rs",
    r"rust_ext\src\cli\file_query.rs",
]


def norm_win(path: str) -> str:
    p = path
    if p.startswith("\\\\?\\"):
        p = p[4:]
    return p.replace("/", "\\").lower()


def pick_workspace_instance() -> str:
    conn = sqlite3.connect(f"file:{REGISTRY}?mode=ro", uri=True)
    try:
        rows = conn.execute(
            "SELECT workspace_instance_id, client_view_root, status FROM daemon_workspaces"
        ).fetchall()
    finally:
        conn.close()
    for wid, root, status in rows:
        if norm_win(root) == norm_win(WORKSPACE_ROOT) and status == "active":
            return wid
    raise SystemExit("no active registry workspace matching callwarden root")


def gov_repo_and_scope() -> tuple:
    conn = sqlite3.connect(f"file:{GOV}?mode=ro", uri=True)
    try:
        rows = conn.execute(
            "SELECT id, repo_id, scope_prefix, root_path, status FROM workspaces WHERE repo_id IS NOT NULL"
        ).fetchall()
    finally:
        conn.close()
    want = norm_win(WORKSPACE_ROOT)
    matched = [
        r for r in rows if norm_win(r[3]) == want
    ]
    matched.sort(key=lambda r: (0 if r[4] == "active" else 1, r[0]))
    if not matched:
        raise SystemExit("no governance workspace matching callwarden root")
    return matched[0][1], matched[0][2]


def legacy_symbols(rel_path_posix: str) -> set:
    conn = sqlite3.connect(f"file:{LEGACY}?mode=ro", uri=True)
    try:
        rows = conn.execute(
            """
            SELECT s.name, s.kind, s.start_line, s.end_line
            FROM symbols s
            JOIN file_instances fi ON s.file_instance_id = fi.id
            JOIN workspaces w ON fi.workspace_id = w.id
            WHERE LOWER(REPLACE(REPLACE(w.root_path, '\\\\?\\', ''), '/', '\\')) = ?
              AND fi.rel_path = ?
              AND fi.status != 'archived'
            """,
            (norm_win(WORKSPACE_ROOT), rel_path_posix),
        ).fetchall()
    finally:
        conn.close()
    return set(rows)


def k_layer_symbols(instance_id: str, file_path: str) -> list:
    result = call_daemon_rpc(
        "query.file",
        {"workspace_instance_id": instance_id, "file_path": file_path},
    )
    if not isinstance(result, list):
        raise SystemExit(f"query.file returned non-list: {type(result)}: {result!r}")
    return result


def main() -> int:
    instance_id = pick_workspace_instance()
    repo_id, scope = gov_repo_and_scope()
    print(f"workspace_instance_id={instance_id} repo_id={repo_id} scope_prefix={scope!r}")

    all_ok = True
    for rel_win in TARGET_FILES:
        rel_posix = rel_win.replace("\\", "/")
        k_rows = k_layer_symbols(instance_id, rel_win)
        k_set = {
            (r["name"], r["kind"], r["start_line"], r["end_line"])
            for r in k_rows
        }
        l_set = legacy_symbols(rel_posix)
        missing = l_set - k_set
        extra = k_set - l_set
        status = "OK" if not missing and not extra else "MISMATCH"
        if status != "OK":
            all_ok = False
        print(f"[{status}] {rel_posix}: k={len(k_set)} legacy={len(l_set)} "
              f"missing={len(missing)} extra={len(extra)}")
        for m in sorted(missing)[:10]:
            print(f"  legacy-only: {m}")
        for e in sorted(extra)[:10]:
            print(f"  k-only: {e}")

    print("DUAL_READ_COMPARE:", "PASS" if all_ok else "FAIL")
    return 0 if all_ok else 1


if __name__ == "__main__":
    sys.exit(main())
