"""A5 台账追加：cw_task_commit_ledger.json 顶层键（同 A6 isolated-candidate 格式）。"""
import json
from pathlib import Path

LEDGER = Path(r"C:/git_work/callwarden/cw_task_commit_ledger.json")
KEY = "t17982546697129c7367bc_6e836db7"

entry = {
    "task_id": "T-1798254669712-9c7367bc",
    "step_id": "S-1798254737171-e8bebb68",
    "commit_id": "6e836db7926dcae383eaf9e871888b4a01fa55a6",
    "base_commit": "05f1a7f6956a95a31866df0f981db19bd54798d1",
    "scope": "rust_ext/src/daemon/route_matrix.rs（仅 #[cfg(test)] 手写区 +181/−6："
             "test_coverage_is_248/test_meta_tools_length 硬编码 248 → "
             "test_coverage_matches_matrix/test_meta_tools_matches_matrix 以独立矩阵为唯一期望来源；"
             "生成区+运行代码前 418 行逐字节同基线）",
    "status": "isolated_candidate_not_merged",
    "candidate_tree": "C:/git_work/cw-a5-t1798254669712 (worktree branch candidate/a5-t1798254669712-9c7367bc @ 05f1a7f6)",
    "report_request_id": "req-a5-t1798254-report-e4e426107181",
    "snapshot_id": "e1edc9a198a73205",
    "evidence_sha256": "0d52004ab75d2fe94f70d0e7f42730e2440be200f90b7189b4d9285ccc0024ed",
    "evidence_path": "evidence/A5/v1/manifest.json",
    "note": "仅交付隔离候选及证据：不合并/不推送/不部署/不作共享刷新。"
            "最终正向 5 passed/0 failed rc=0（专属 CARGO_TARGET_DIR 冷构建）；"
            "负向注入漏项/重复/错误 RPC/同数异名四类全检出；gen --check 与 verify 七门禁全过。"
            "positive-run2 共享 target 陈旧产物作废留痕（incident-stale-artifact.json），候选树源未污染。",
    "recorded_by": "wb-exec-t1798254-r1（executor 棒，独立会话）",
    "recorded_at": "2026-12-26",
}

data = json.loads(LEDGER.read_text(encoding="utf-8"))
assert KEY not in data, f"{KEY} 已存在"
# 插到 task_commit_entries 之前（保持 A6 之后紧跟的追加位置语义）
keys = list(data.keys())
insert_at = keys.index("task_commit_entries")
items = list(data.items())
items.insert(insert_at, (KEY, entry))
out = dict(items)
LEDGER.write_text(json.dumps(out, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print("ledger entry appended:", KEY)
