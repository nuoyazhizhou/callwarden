# -*- coding: utf-8 -*-
"""CG-A3 台账登记：向 cw_task_commit_ledger.json 追加 delivery 条目（只增量，不改既有条目）。"""
import json
import os
import subprocess

LEDGER = os.path.join(
    os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(
        os.path.abspath(__file__))))), "cw_task_commit_ledger.json")

ENTRY_KEY = "t1796108999469_cga3_delivery_20261206"
ENTRY = {
    "task_id": "T-1796108999469-6b442af4-sub-3",
    "commit_id": "fd1c62625dc528916e9b24033807ddcf4477f686",
    "status": "new_in_master",
    "scope": (
        "CG-A3 metrics stats 计数切面：metrics_handlers.rs handle_status/"
        "handle_metrics_summary 的 file_count 在提供 workspace_instance_id 时走 K 层 "
        "view_files（registry→governance→graph.db→snapshot）；4 个私有 helper "
        "（normalize_windows_path_key/graph_db_path_for_metrics/"
        "k_layer_file_count_from_paths/k_layer_file_count）+ 6 个路径参数化单测"
    ),
    "evidence_commit_id": None,  # 由脚本回填
    "report_request_id": "req-3aa33ed28850",
    "evidence_sha256": "74c8044d9016c4d5c0009fc6e10be1d6f53d4a47c0d5f14f51a99c96793b8afc",
    "verified_status": "in_progress; 2/2 steps reported; 四角色闭环待执行",
    "note": (
        "message includes task_id; 模块 13/13 绿; 全量 2818 passed/4 failed"
        "（4 失败均为既有基线）; daemon 新二进制 PID 9664"
        "（备份 previous-20261206_080930）; 双读对拍 K 层双 RPC 一致"
        "（1381=1381, status=ok）; legacy 旧表 2563 为历史累积口径差异（已披露）"
    ),
    "executor": "trae-executor / inst-1793414579172-exec / sess-1793414579172",
    "updated_at": "2026-12-06",
}


def main() -> int:
    with open(LEDGER, "r", encoding="utf-8") as f:
        data = json.load(f)
    if ENTRY_KEY in data:
        print(f"entry {ENTRY_KEY} already exists, skip")
        return 0
    ev = subprocess.run(
        ["git", "-C", os.path.dirname(LEDGER), "rev-parse", "HEAD"],
        capture_output=True, text=True).stdout.strip()
    ENTRY["evidence_commit_id"] = ev
    data[ENTRY_KEY] = ENTRY
    with open(LEDGER, "w", encoding="utf-8") as f:
        json.dump(data, f, ensure_ascii=False, indent=2)
        f.write("\n")
    print(f"entry added: {ENTRY_KEY}, evidence_commit_id={ev}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
