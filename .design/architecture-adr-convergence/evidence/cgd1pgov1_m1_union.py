#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""CG-D1P-GOV-1-M1：callwarden.db → governance.db 幂等并集迁移。

规则（见 cgd1pgov1-m1-precheck.md §4）：
- 源库只读（mode=ro），目标库只增不删；
- 文本主键表按 PK upsert；tasks / task_steps 同键且 A 侧更新时 UPDATE；
- 自增主键表按自然唯一键判定，插入时排除主键列（id / event_id）由 SQLite 分配；
- task_events 按 (task_id, monotonic_seq) 只增；
- workspace_authority_captures 按语义复合键去重：A 侧 capture 与 B 侧
  (workspace_id, workspace_instance_id, registry_identity_hash, capture_revision) 相同即视为同一条，
  不插入，并把 task_workspace_bindings.workspace_capture_id 重映射到 B 侧 capture id；
- 单事务提交，失败回滚；`--dry-run` 只统计不写。

用法：
    python cgd1pgov1_m1_union.py --dry-run
    python cgd1pgov1_m1_union.py
"""
from __future__ import annotations

import argparse
import json
import os
import sqlite3
import sys
from typing import Dict, List, Sequence, Tuple

HOME = os.path.expanduser("~")
SRC = os.path.join(HOME, ".callwarden", "callwarden.db")
DST = os.path.join(HOME, ".callwarden", "governance.db")

# (表名, 自然键列, 主键类型)
#   pk="text"  → 插入包含主键列
#   pk="auto"  → 插入排除 SQLite 整数主键列，由 SQLite 分配
TABLES: Sequence[Tuple[str, Sequence[str], str]] = (
    ("tasks", ("id",), "text"),
    ("task_steps", ("id",), "text"),
    ("workspace_authority_captures", ("workspace_capture_id",), "text"),
    ("task_workspace_bindings", ("task_id",), "text"),
    ("role_contract_lineages", ("role_contract_lineage_id",), "text"),
    ("role_contract_revisions", ("role_contract_revision_id",), "text"),
    ("role_contracts", ("contract_id",), "text"),
    ("task_contract_revisions", ("contract_id", "revision"), "auto"),
    ("task_verdict_events", ("verdict_id",), "auto"),
    ("task_leases", ("lease_id",), "auto"),
    ("task_lease_events", ("event_id",), "auto"),
    ("task_assignments", ("assignment_id",), "auto"),
    ("task_events", ("task_id", "monotonic_seq"), "auto"),
    ("task_evidence_events", ("evidence_id",), "auto"),
    ("task_step_role_contract_bindings", ("binding_id",), "text"),
    ("task_supersede_events", ("superseded_task_id", "superseding_task_id"), "auto"),
    ("task_supersede_relations", ("superseded_task_id", "superseding_task_id"), "text"),
    ("task_operation_ledger", ("workspace_instance_id", "method", "request_id"), "text"),
)

# 同键冲突时允许用 A 覆盖 B 的表及其时间列
UPDATE_ON_NEWER = {
    "tasks": "updated_at",
    "task_steps": "completed_at",
}

CAPTURE_COMPOSITE = (
    "workspace_id", "workspace_instance_id", "registry_identity_hash", "capture_revision",
)


def columns(conn: sqlite3.Connection, table: str) -> List[str]:
    return [row[1] for row in conn.execute(f'PRAGMA table_info("{table}")')]


def pk_columns(conn: sqlite3.Connection, table: str) -> List[str]:
    rows = [r for r in conn.execute(f'PRAGMA table_info("{table}")') if r[5] > 0]
    return [r[1] for r in sorted(rows, key=lambda r: r[5])]


def is_newer(a, b) -> bool:
    """比较时间列：数值按 float，文本按字典序（ISO 时间可比较）。"""
    if a is None:
        return False
    if b is None:
        return True
    try:
        return float(a) > float(b)
    except (TypeError, ValueError):
        return str(a) > str(b)


def read_rows(conn: sqlite3.Connection, table: str, cols: Sequence[str],
              key: Sequence[str]) -> Dict[Tuple, Tuple]:
    sel = ", ".join(f'"{c}"' for c in cols)
    out: Dict[Tuple, Tuple] = {}
    for row in conn.execute(f'SELECT {sel} FROM "{table}"'):
        key_vals = tuple(row[cols.index(k)] for k in key)
        if any(v is None for v in key_vals):
            continue
        out[key_vals] = tuple(row)
    return out


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--report", default="")
    args = parser.parse_args()

    src = sqlite3.connect("file:" + SRC + "?mode=ro", uri=True)
    src.execute("PRAGMA query_only=1")
    dst = sqlite3.connect(DST)
    dst.execute("PRAGMA busy_timeout=15000")
    dst.execute("PRAGMA foreign_keys=ON")

    report: Dict[str, dict] = {}
    conflicts: List[dict] = []
    capture_remap: Dict[str, str] = {}
    inserted_total = updated_total = 0

    try:
        dst.execute("BEGIN IMMEDIATE")
        for table, key, pk in TABLES:
            src_cols = columns(src, table)
            dst_cols = columns(dst, table)
            pk_cols = pk_columns(dst, table)
            common = [
                c for c in dst_cols
                if c in src_cols and (pk == "text" or c not in pk_cols)
            ]
            insert_cols = list(common)
            a_rows = read_rows(src, table, common, key)
            b_rows = read_rows(dst, table, common, key)
            inserted = updated = skipped = 0
            sql_cols = ", ".join(f'"{c}"' for c in insert_cols)
            placeholders = ", ".join("?" for _ in insert_cols)
            insert_sql = f'INSERT INTO "{table}" ({sql_cols}) VALUES ({placeholders})'
            update_sql = (
                f'UPDATE "{table}" SET '
                + ", ".join(f'"{c}" = ?' for c in insert_cols if c not in key)
                + " WHERE " + " AND ".join(f'"{c}" = ?' for c in key)
            )
            ts_col = UPDATE_ON_NEWER.get(table)

            if table == "workspace_authority_captures":
                # 语义去重：以复合键判定同一份 workspace 权威快照
                b_comp: Dict[Tuple, str] = {}
                sel = ", ".join(f'"{c}"' for c in ("workspace_capture_id",) + CAPTURE_COMPOSITE)
                for r in dst.execute(f'SELECT {sel} FROM workspace_authority_captures'):
                    b_comp[tuple(r[1:])] = r[0]
                b_ids = {r[0] for r in dst.execute(
                    "SELECT workspace_capture_id FROM workspace_authority_captures")}
                remapped = 0
                supersede_nulls = 0
                for key_vals, row in a_rows.items():
                    cid = key_vals[0]
                    row_map = dict(zip(common, row))
                    comp = tuple(row_map.get(c) for c in CAPTURE_COMPOSITE)
                    if cid in b_ids:
                        skipped += 1
                        continue
                    if comp in b_comp and all(v is not None for v in comp):
                        capture_remap[cid] = b_comp[comp]
                        remapped += 1
                        skipped += 1
                        continue
                    sup = row_map.get("supersedes_capture_id")
                    if sup and sup in b_ids:
                        row_map["supersedes_capture_id"] = None
                        supersede_nulls += 1
                    if not args.dry_run:
                        dst.execute(insert_sql, [row_map[c] for c in insert_cols])
                    inserted += 1
                report[table] = {
                    "a_rows": len(a_rows), "b_rows_before": len(b_rows),
                    "inserted": inserted, "updated": updated, "skipped": skipped,
                    "remapped_to_b": remapped, "supersedes_nulled": supersede_nulls,
                }
                inserted_total += inserted
                continue

            for key_vals, row in a_rows.items():
                row_map = dict(zip(common, row))
                if table == "task_workspace_bindings":
                    cap_id = row_map.get("workspace_capture_id")
                    if cap_id in capture_remap:
                        row_map["workspace_capture_id"] = capture_remap[cap_id]
                if key_vals not in b_rows:
                    if not args.dry_run:
                        try:
                            dst.execute(insert_sql, [row_map[c] for c in insert_cols])
                        except sqlite3.IntegrityError as exc:
                            raise RuntimeError(f"insert failed table={table} key={key_vals}: {exc}") from exc
                    inserted += 1
                    continue
                b_map = dict(zip(common, b_rows[key_vals]))
                if b_map == row_map:
                    skipped += 1
                    continue
                if ts_col and ts_col in row_map:
                    if is_newer(row_map.get(ts_col), b_map.get(ts_col)):
                        conflicts.append({
                            "table": table, "key": list(key_vals), "resolution": "A_newer",
                            "fields": [c for c in common if row_map.get(c) != b_map.get(c)],
                        })
                        if not args.dry_run:
                            params = [row_map[c] for c in insert_cols if c not in key]
                            params.extend(key_vals)
                            dst.execute(update_sql, params)
                        updated += 1
                        continue
                conflicts.append({
                    "table": table, "key": list(key_vals), "resolution": "keep_B",
                    "fields": [c for c in common if row_map.get(c) != b_map.get(c)],
                })
                skipped += 1
            report[table] = {
                "a_rows": len(a_rows), "b_rows_before": len(b_rows),
                "inserted": inserted, "updated": updated, "skipped": skipped,
            }
            inserted_total += inserted
            updated_total += updated
        if args.dry_run:
            dst.rollback()
        else:
            dst.commit()
    except Exception:
        dst.rollback()
        raise
    finally:
        fk = []
        if not args.dry_run:
            fk = dst.execute("PRAGMA foreign_key_check").fetchall()
        result = {
            "dry_run": args.dry_run,
            "src": SRC, "dst": DST,
            "inserted_total": inserted_total,
            "updated_total": updated_total,
            "capture_remapped_total": len(capture_remap),
            "tables": report,
            "conflicts": conflicts,
            "foreign_key_check_violations": len(fk),
            "foreign_key_check_sample": [list(r) for r in fk[:5]],
        }
        text = json.dumps(result, ensure_ascii=False, indent=2)
        if args.report:
            with open(args.report, "w", encoding="utf-8", newline="\n") as fh:
                fh.write(text + "\n")
        print(text)
        src.close()
        dst.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
