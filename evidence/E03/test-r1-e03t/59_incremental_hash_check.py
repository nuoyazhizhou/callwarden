# -*- coding: utf-8 -*-
"""E03-T manifest 后增量哈希对照 + 脱敏事件留痕（不重冻结已落账 manifest）。"""
import hashlib
import json
from datetime import datetime, timezone
from pathlib import Path

ev = Path(r"C:\git_work\callwarden\evidence\E03\test-r1-e03t")
man = json.loads((ev / "manifest.json").read_text(encoding="utf-8"))
declared = man["evidence_files"]


def sha(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


mism = {rel: {"declared": v, "actual_now": sha(ev / rel)}
        for rel, v in sorted(declared.items())
        if (ev / rel).is_file() and sha(ev / rel) != v}
missing = [rel for rel in declared if not (ev / rel).is_file()]
extra = {p.relative_to(ev).as_posix(): sha(p)
         for p in sorted(ev.rglob("*"))
         if p.is_file() and p.name != "manifest.json"
         and p.relative_to(ev).as_posix() not in declared}
red = {
    "schema": "e03t-redaction-event/v1",
    "generated_at_utc": datetime.now(timezone.utc).isoformat(),
    "event": "54_cli_report_raw.txt 在 manifest 冻结后脱敏：CLI report 的 argv 含 "
             "--lease-token raw 值被落盘（违反 token 禁入证据红线）；已将 token 字节"
             "替换为占位符并全目录复扫零残留；泄漏 token 对应租约 L-f9e90847d681b3e0 "
             "已于同刻 released（已失效）。",
    "corrective_action": "未重冻结已落账 manifest（report 引用 evidence_hash="
                         "d146a095fab6399491929d42f5d162e82968c19ed974a5ee5574f9c406b759f5 "
                         "保持一致）；以本件与 declared_mismatch_now 留痕，交独立 Reviewer 核。",
    "declared_mismatch_now": mism,
    "declared_missing": missing,
    "undeclared_new_files_now": extra,
}
(ev / "58_redaction_event.json").write_text(
    json.dumps(red, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
print(json.dumps({"mismatch_files": list(mism), "missing": missing,
                  "undeclared_new": sorted(extra)}, ensure_ascii=False))
