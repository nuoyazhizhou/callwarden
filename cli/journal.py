"""cw journal：SQLite 可查询运行日志（cron worker 运行事件记录）——CLI 薄壳。

方案 b'（T-1796187953825-70595ac9 step#0）：sqlite3 持久层已搬出 cli/
（scripts/check_client_purity.py 软门禁：cli/ 薄壳禁触 sqlite3，只减不加），
落位 ``callwarden.journal_store``（仓库根，不在门禁扫描违例面内）。
本模块保留 CLI 命令面转发与既有公共符号（``append_event`` /
``list_events`` / ``default_db_path``）的薄壳 re-export，行为零变化。

替代 runs/journal.jsonl 纯文本追加方案（持久层实现见 journal_store.py）：
- 结构化字段（ts/run_id/event/task_id/detail），支持按 run/event/task 过滤、
  --since（ISO8601）与 --limit；
- WAL + busy_timeout=5000ms 支持多进程并发追加（见 tests/test_cli_journal.py
  并发用例：8 进程 x 50 次追加无丢失、无损坏行）；
- 数据库默认 ``~/.callwarden/run-journal.db``，可用环境变量
  ``CW_RUN_JOURNAL_DB`` 覆盖（测试隔离与多工作区场景）。

边界：权威任务状态以 daemon assignment 为准，本表只是尽力而为的可见性
记录，不参与任何任务状态机判定；不删除、不改写现有 journal.jsonl。
"""

from __future__ import annotations

# 薄壳转发：sqlite3 持久层实现已整体搬至 callwarden.journal_store（门禁
# 扫描面之外），此处仅 re-export 既有公共符号，保持
# ``from callwarden.cli.journal import append_event`` 等调用面零回归。
from callwarden.journal_store import (  # noqa: F401 —— re-export 属 CLI 薄壳转发面
    append_event,
    default_db_path,
    list_events,
)

__all__ = ["append_event", "default_db_path", "list_events"]
