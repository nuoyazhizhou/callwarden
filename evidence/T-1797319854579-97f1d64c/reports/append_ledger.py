"""Append OBS-001 commit ledger entry (idempotent, byte-preserving LF insert)."""
from __future__ import annotations

import json
from pathlib import Path

WT = Path(r"C:\Users\wanpi\WorkBuddy\Worktrees\callwarden\obs-001-1797319854579")
LEDGER = WT / "cw_task_commit_ledger.json"
KEY = "t1797319854579_obs001_20261214"

entry = {
    "task_id": "T-1797319854579-97f1d64c",
    "commit_id": "2d7367d7078ebf7f28cafb629652b7c31a5ace62",
    "status": "isolated_candidate_not_in_master",
    "scope": "OBS-001: TOOLS.md 基准报告入口修正 + docs/architecture.md HTTPS+mTLS 传输段修正",
    "report_request_id": "req-23ddcccddf64",
    "evidence_path": "C:/Users/wanpi/WorkBuddy/Worktrees/callwarden/master-aa37a096/evidence/T-1797319854579-97f1d64c/evidence-summary.md",
    "evidence_sha256": "008346a3290b13cdd0ac7319bcff9c11b425e6aabc92f9567ef2cf3a29283e1b",
    "snapshot_id": "0112b5ba221694a1",
    "note": "message 内嵌 task_id；独立 worktree detached HEAD，隔离候选，未合并/推送/安装/重启/部署；集成发布延期。",
    "recorded_by": "workbuddy-obs001-executor-20261214 / workbuddy-obs001-executor-inst-20261214 / sess-20261214-obs001-executor-01",
    "recorded_at": "2026-12-14",
}

text = LEDGER.read_text(encoding="utf-8")
if f'"{KEY}"' in text:
    print("ledger entry already present (idempotent)")
else:
    body = text.rstrip("\n")
    assert body.endswith("}"), "unexpected ledger tail"
    prefix = body[:-1].rstrip()
    block = f'"{KEY}": ' + json.dumps(entry, ensure_ascii=False, indent=2)
    block = "\n".join("  " + line for line in block.splitlines())
    new_text = prefix + ",\n" + block + "\n}\n"
    with LEDGER.open("w", encoding="utf-8", newline="\n") as fh:
        fh.write(new_text)
    print("ledger entry appended (LF preserved)")
print(json.dumps(entry, ensure_ascii=False, indent=2))
