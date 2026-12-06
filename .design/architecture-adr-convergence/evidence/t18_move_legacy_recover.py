# -*- coding: utf-8 -*-
"""移库后服务恢复：snapshot.publish（db_path=旧库副本）→ 发布到内存缓存 → 验证。

根因：daemon 47904 重启后 snapshot_cache 为空，query.status 走冷加载
（snapshot_state.rs get_store_or_load），其前置判据要求 resolve_codegraph_db_path
指向的主库（旧 callwarden.db）存在且有 file_instances 数据——旧库已移入 backups/
导致冷加载必失败。graph_model.snapshot.build 只写 graph.db，不发布内存缓存。

恢复路径：snapshot.publish（SnapshotDaemonState 重写版，接收 db_path）→
wal_checkpoint → build_and_publish_blocking → 发布到 snapshot_cache。db_path 用
backups 存档的临时副本（publish 会 checkpoint，不能动存档字节）。
"""
import json
import os
import shutil
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))))

from callwarden.server.daemon_client import get_daemon_client  # noqa: E402

HOME = os.path.expanduser("~")
BACKUP_DB = os.path.join(HOME, ".callwarden", "backups",
                         "callwarden.pre-cutover-20261206_085954")
TMP_DIR = os.path.join(HOME, ".callwarden", "tmp_publish_20261206")
TMP_DB = os.path.join(TMP_DIR, "callwarden.db")
ROOT = r"c:\git_work\callwarden"
WS_INSTANCE = "4baea3ff12c2ea5c"


def call_rpc(method, params):
    client = get_daemon_client()
    if getattr(client, "is_http_client", False) and hasattr(client, "call_with_autostart"):
        return client.call_with_autostart(method, params)
    call = getattr(client, "call", None) or getattr(client, "_rpc").call
    return call(method, params)


def main() -> int:
    # 1. 复制备份到临时目录（不动存档字节）
    os.makedirs(TMP_DIR, exist_ok=True)
    for suffix in ("", "-wal", "-shm"):
        src = f"{BACKUP_DB}{suffix}"
        dst = f"{TMP_DB}{suffix}"
        if os.path.exists(src):
            shutil.copy2(src, dst)
            print(f"copied: {os.path.basename(src)}")
    if not os.path.exists(TMP_DB):
        print("FATAL: backup db missing")
        return 1

    # 2. snapshot.publish（protected mutation；db_path=临时副本）
    try:
        pub = call_rpc("snapshot.publish", {
            "workspace_instance_id": WS_INSTANCE,
            "db_path": TMP_DB,
        })
        print(json.dumps(pub, ensure_ascii=False, indent=1))
    except Exception as exc:  # noqa: BLE001
        print(f"snapshot.publish failed: {exc}")
        return 1

    # 3. 验证 K 层查询
    status = call_rpc("query.status", {"workspace_instance_id": WS_INSTANCE})
    print(f"query.status: rpc_status={status.get('status')} file_count={status.get('file_count')}")

    # 4. 验证 search / file / task show
    search = subprocess.run(
        [sys.executable, os.path.join(ROOT, "cw.py"), "search", "handle_metrics_summary"],
        capture_output=True, text=True, cwd=ROOT, timeout=120)
    search_lines = [l for l in (search.stdout or "").splitlines() if l.strip()]
    print(f"cw search rc={search.returncode} lines={len(search_lines)}")

    task_show = subprocess.run(
        [sys.executable, os.path.join(ROOT, "cw.py"), "task", "show",
         "T-1796110611001-a2144a64"],
        capture_output=True, text=True, cwd=ROOT, timeout=120)
    print(f"cw task show rc={task_show.returncode}")

    verify_ok = (
        status.get("status") == "ok"
        and isinstance(status.get("file_count"), int)
        and status["file_count"] >= 1000
        and search.returncode == 0
        and len(search_lines) > 0
        and task_show.returncode == 0
    )
    print(json.dumps({
        "verify": "移库后服务恢复（snapshot.publish db_path=旧库副本）",
        "publish": pub,
        "k_file_count": status.get("file_count"),
        "rpc_status": status.get("status"),
        "search_rc": search.returncode,
        "search_lines": len(search_lines),
        "task_show_rc": task_show.returncode,
        "verify_ok": verify_ok,
    }, ensure_ascii=False, indent=1))
    return 0 if verify_ok else 1


if __name__ == "__main__":
    sys.exit(main())
