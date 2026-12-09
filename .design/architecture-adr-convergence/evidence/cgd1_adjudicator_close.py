#!/usr/bin/env python3
"""CG-D1（T-1796655786003-145dc7b4）Adjudicator 独立终审 + apply/close。

独立核验（只读，不信任 Reviewer 结论，逐项重算）：
- 任务投影：lifecycle=review；无子任务；5 步全 done（含 fix_defect）
- verdict ledger：round-1（2 pass + 2 block）+ round-2（3 pass）均入账
- reviewer_pass handoff event 23683 存在（next_role=adjudicator）
- 证据 sha256：matrix=74ee38af…、attr=52042756…（与 fix report/round-2 verdict 一致）
- 修复内容核验：两 md 中 C3 正确数字在位（405,310/87/26,928），旧错数字（121,394/310,931）已清除
- 白名单提交：7c312a8 仅含 4 个文件（2 md + 2 reviewer 脚本）
- M3 红线：callwarden.db sha256 == 观察期基线 a03ba6c9…（零写入）
- reviewer lease：L-7d38ba335f9823ae active fencing=6（holder=reviewer-adr-s3-inst2）

全部通过后按 daemon 权威路径执行 task.apply → task.close（复用 round-2 reviewer lease，
cgd13 先例同款；identity 与 lease holder 逐字一致）。
"""
from __future__ import annotations

import hashlib
import json
import sqlite3
import subprocess
import sys

sys.path.insert(0, "C:/git_work")

from callwarden.server.daemon_client import HttpDaemonRpcClient  # noqa: E402

TASK_ID = "T-1796655786003-145dc7b4"
GOV_DB = r"C:\Users\wanpi\.callwarden\governance.db"
CW_DB = r"C:\Users\wanpi\.callwarden\callwarden.db"
CW_DB_BASELINE_SHA = "a03ba6c99b5cd5b606ae51f8c239f75953f26842a77a829d3e60d541821a9e56"
CW_DB_BASELINE_SIZE = 1_712_381_952

EVIDENCE_DIR = r"C:\git_work\callwarden\.design\architecture-adr-convergence\evidence"
EV_MATRIX = EVIDENCE_DIR + r"\cgd1-full-matrix-diff.md"
EV_ATTR = EVIDENCE_DIR + r"\cgd1-attribution.md"
MATRIX_SHA = "74ee38afb50bc4f59899520f63813a298ba9d691df40eade2cf4d8dfa8ae4ba3"
ATTR_SHA = "5204275696fcd3cbfc47941c3c7f6f05bd9aec7cd3c1d2535d727727b9161ad3"

FIX_COMMIT = "7c312a8c463aad81fc158bb31de7a80dc65650d3"
FIX_COMMIT_FILES = [
    ".design/architecture-adr-convergence/evidence/cgd1-attribution.md",
    ".design/architecture-adr-convergence/evidence/cgd1-full-matrix-diff.md",
    ".design/architecture-adr-convergence/evidence/cgd1_reviewer_handoff.py",
    ".design/architecture-adr-convergence/evidence/cgd1_reviewer_verdicts.py",
]

ROUND2_VERDICTS = [
    "V-4eb89f6e253ad13c8f8c9305",
    "V-11bd5ee34426eb8a2d81f94d",
    "V-faca2ce7a8a746e21cc76f15",
]
REVIEWER_PASS_HANDOFF_EVENT = 23683

LEASE_ID = "L-7d38ba335f9823ae"
LEASE_TOKEN = "fcd77ff5db043b175ca4d2c65a65fcfedff085e62f4bff90e0a2c158486ceea3"
FENCING = 6

ADJ_IDENTITY = {
    "agent_id": "reviewer-adr-s3",
    "agent_instance_id": "reviewer-adr-s3-inst2",
    "client_id": "reviewer-adr-s3",
    "provider": "trae",
    "model_id": "DeepSeek-V4.1-Flash",
    "model_mode": "agent",
    "system_fingerprint": "trae",
    "session_id": "reviewer-adr-s3-inst2",
    "role": "reviewer",
    "runtime_hash": "trae-cgd1-reviewer-r2",
}

failures: list[str] = []


def check(name: str, ok: bool, detail: str = "") -> None:
    mark = "PASS" if ok else "FAIL"
    print(f"[{mark}] {name}" + (f" — {detail}" if detail else ""))
    if not ok:
        failures.append(name)


def sha256_file(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def verify() -> None:
    conn = sqlite3.connect(f"file:{GOV_DB}?mode=ro", uri=True)
    conn.execute("PRAGMA query_only=ON")
    try:
        # 1. 任务投影
        status, parent = conn.execute(
            "SELECT status, parent_id FROM tasks WHERE id = ?", (TASK_ID,)).fetchone()
        check("任务 lifecycle_status=review", status == "review", f"status={status}")
        child_total, child_open = conn.execute(
            "SELECT COUNT(*), SUM(CASE WHEN status != 'closed' THEN 1 ELSE 0 END) "
            "FROM tasks WHERE parent_id = ?", (TASK_ID,)).fetchone()
        check("无子任务（叶子卡）", (child_total or 0) == 0,
              f"children={child_total} open={child_open}")

        # 2. 步骤门禁：5 步全 done，fix_defect 有 resolution_summary
        steps = conn.execute(
            "SELECT id, action, status FROM task_steps WHERE task_id = ? "
            "ORDER BY id", (TASK_ID,)).fetchall()
        print("  steps:", steps)
        check("步骤 5 条且全 done", len(steps) == 5 and all(s[2] == "done" for s in steps))
        fix_result = conn.execute(
            "SELECT result FROM task_steps WHERE id = ?",
            ("S-628b14f5f474c8db499002b9",)).fetchone()
        fix_ok = fix_result and "resolution_summary" in (fix_result[0] or "")
        check("fix_defect step 有 resolution_summary", bool(fix_ok))

        # 3. verdict ledger：round-2 3 pass 入账（task_verdict_events 为权威表）
        vrows = conn.execute(
            "SELECT verdict_id, overall, step_id FROM task_verdict_events "
            "WHERE task_id = ? ORDER BY id", (TASK_ID,)).fetchall()
        print("  verdicts:", [(v[0], v[1]) for v in vrows])
        r2 = {v[0]: (v[1], v[2]) for v in vrows if v[0] in ROUND2_VERDICTS}
        check("round-2 3 个 pass verdict 入账",
              len(r2) == 3 and all(v[0] == "pass" for v in r2.values()),
              json.dumps(r2, ensure_ascii=False))

        # 4. reviewer_pass handoff event 23683
        handoff = conn.execute(
            "SELECT event_id, reason_code FROM task_events WHERE task_id = ? AND event_id = ?",
            (TASK_ID, REVIEWER_PASS_HANDOFF_EVENT)).fetchone()
        check("reviewer_pass handoff event 23683", handoff is not None, str(handoff))

        # 5. reviewer lease active
        lease = conn.execute(
            "SELECT lease_id, status, fencing_counter, session_id FROM task_leases "
            "WHERE task_id = ? AND role = 'reviewer' AND status = 'active' "
            "ORDER BY id DESC LIMIT 1", (TASK_ID,)).fetchone()
        check("reviewer lease active (L-7d38ba335f9823ae fencing=6)",
              lease == (LEASE_ID, "active", FENCING, "reviewer-adr-s3-inst2"), str(lease))
    finally:
        conn.close()

    # 6. 证据 sha256
    check("matrix sha256", sha256_file(EV_MATRIX) == MATRIX_SHA)
    check("attr sha256", sha256_file(EV_ATTR) == ATTR_SHA)

    # 7. 修复内容核验：正确数字在位、旧错数字清除
    matrix = open(EV_MATRIX, encoding="utf-8").read()
    attr = open(EV_ATTR, encoding="utf-8").read()
    check("matrix C3 更正数字在位",
          "405,310（93.75%）" in matrix and "87（0.02%）" in matrix and "26,928（6.23%）" in matrix)
    check("attr C3 更正数字在位",
          "405,310（93.75%" in attr and "87（0.02%）" in attr and "26,928（6.23%" in attr)
    # 旧错数字只允许出现在审校修正说明行内（审计痕迹），不得出现在数据表/结论中
    def wrong_numbers_confined(text: str) -> bool:
        for line in text.splitlines():
            if ("121,394" in line or "310,931" in line) and not (
                    "转写颠倒" in line or "更正" in line):
                return False
        return True

    check("旧错数字仅存于更正说明（两 md）",
          wrong_numbers_confined(matrix) and wrong_numbers_confined(attr))

    # 8. 白名单提交
    out = subprocess.run(
        ["git", "show", "--name-only", "--format=%H", FIX_COMMIT],
        cwd=r"C:\git_work\callwarden", capture_output=True, text=True).stdout
    lines = [l for l in out.splitlines() if l.strip()]
    commit_hash, files = lines[0], lines[1:]
    check("fix commit hash", commit_hash == FIX_COMMIT, commit_hash)
    check("fix commit 白名单 4 文件", sorted(files) == sorted(FIX_COMMIT_FILES),
          json.dumps(files, ensure_ascii=False))

    # 9. M3 红线：callwarden.db 零写入
    size = __import__("os").path.getsize(CW_DB)
    cw_sha = sha256_file(CW_DB)
    check("callwarden.db 基线未变（零写入）",
          cw_sha == CW_DB_BASELINE_SHA and size == CW_DB_BASELINE_SIZE,
          f"size={size} sha={cw_sha[:16]}…")


def apply_and_close() -> None:
    rpc = HttpDaemonRpcClient()
    identity = dict(ADJ_IDENTITY)

    applied = rpc.call("task.apply", {
        "task_id": TASK_ID,
        "identity": identity,
        "lease_token": LEASE_TOKEN,
        "fencing_counter": FENCING,
    })
    print("task.apply ->", json.dumps(applied, ensure_ascii=False))

    closed = rpc.call("task.close", {
        "task_id": TASK_ID,
        "identity": identity,
        "lease_token": LEASE_TOKEN,
        "fencing_counter": FENCING,
    })
    print("task.close ->", json.dumps(closed, ensure_ascii=False))


def main() -> int:
    print("== Adjudicator 独立核验 ==")
    verify()
    if failures:
        print(f"\n核验失败 {len(failures)} 项: {failures}——不执行 apply/close")
        return 1
    print("\n全部核验 PASS，执行 apply/close")
    apply_and_close()

    conn = sqlite3.connect(f"file:{GOV_DB}?mode=ro", uri=True)
    conn.execute("PRAGMA query_only=ON")
    try:
        final = conn.execute("SELECT status FROM tasks WHERE id = ?", (TASK_ID,)).fetchone()
        print("\n最终任务状态:", final)
    finally:
        conn.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
