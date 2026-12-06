"""github_action.py
=================

GitHub Actions 集成入口。

在 CI 中由 workflow 调用 `cw cicd github-action` 触发，
完成以下工作：
1. 从环境变量读取 PR 上下文（base / head / workspace）
2. 构造 daemon 薄客户端（20.6-C3：不构造 CodeGraphDB、不打开本地数据库）
3. 运行 PRChecker.run_pr_check（findings 经 daemon RPC 聚合）
4. 导出 SARIF 报告到 $GITHUB_WORKSPACE/callwarden_results.sarif
5. 若有阻断发现，打印错误并以 exit code 1 退出
"""

from __future__ import annotations

import os
import sys

from ..i18n import t

from .pr_check import PRChecker


# SARIF 报告默认输出文件名
_SARIF_FILENAME = "callwarden_results.sarif"

# semgrep 持久化 findings 单次拉取上限（客户端按 PR 变更文件过滤）
_SEMGREP_FINDINGS_LIMIT = 5000


def _env(key: str, default: str = "") -> str:
    """读取环境变量，缺失返回默认值"""
    val = os.environ.get(key)
    return val if val else default


class _DaemonPrCheckDb:
    """PR 检查的 daemon 薄客户端（20.6-C3）。

    - ``check_before_edit`` → ``guardrail_check_edit`` 只读 RPC，findings 缓存
      供 ``_DaemonPRChecker`` 聚合（等价旧 db_guardrail 检测引擎）；
    - ``scan_semgrep_incremental`` → ``scan_semgrep_incremental`` RPC
      （写面，daemon 侧串行化并负责清理 stale findings）；
    - ``conn`` 恒 None：本地 SQLite 权威已退役，持久化 findings 一律走 RPC。
    """

    conn = None

    def __init__(self) -> None:
        self._guardrail_findings: dict = {}

    def check_before_edit(self, file_path: str):
        """单文件编辑前检查（daemon RPC），并缓存 findings"""
        from ..server.daemon_client import route_rpc

        res = route_rpc("guardrail_check_edit", {"file_path": file_path}, "READ_ONLY")
        if isinstance(res, dict):
            self._guardrail_findings[file_path] = res.get("findings") or []
        return res

    def scan_semgrep_incremental(
        self,
        base_branch: str = "main",
        head: str = "HEAD",
        config: str = "p/default",
        languages=None,
        timeout: int = 180,
    ):
        """增量 Semgrep 扫描（daemon RPC）"""
        from ..server.daemon_client import route_rpc

        params = {
            "base_branch": base_branch,
            "head": head,
            "config": config,
            "timeout": timeout,
        }
        if languages:
            params["languages"] = languages
        return route_rpc("scan_semgrep_incremental", params, "PROTECTED_MUTATION")


class _DaemonPRChecker(PRChecker):
    """PRChecker 的 daemon 变体：open findings 经 RPC 聚合，不读本地 SQLite。"""

    def _query_open_findings(self, changed_files):
        """聚合 guardrail（编辑前检查结果）+ semgrep（持久化表）open findings

        与基类的差异：数据源从本地 SQLite 查询改为 daemon RPC；异常仍写入
        ``self._findings_query_errors``，由 ``run_pr_check`` 转成 run_errors →
        ``scan_complete=False``（fail-closed，绝不静默放行）。
        """
        self._findings_query_errors = []
        if not changed_files:
            return []

        normalized = [fp.replace("\\", "/").strip() for fp in changed_files if fp]
        if not normalized:
            return []

        findings = []

        # (1) guardrail：复用 check_before_edit 阶段缓存的检测结果（同一检测引擎）
        cache = getattr(self.db, "_guardrail_findings", {}) or {}
        for fp in normalized:
            for row in cache.get(fp, []) or []:
                item = dict(row) if isinstance(row, dict) else {}
                item["file_path"] = fp
                item["status"] = "open"
                item["source"] = "guardrail"
                findings.append(item)

        # (2) semgrep：持久化 findings（query.semgrep_findings RPC），按变更文件过滤
        try:
            from ..server.daemon_client import route_rpc

            rows = route_rpc(
                "query.semgrep_findings",
                {"limit": _SEMGREP_FINDINGS_LIMIT},
                "READ_ONLY",
            )
        except Exception as exc:
            self._findings_query_errors.append(
                f"semgrep_findings 查询失败: {type(exc).__name__}: {str(exc)[:200]}"
            )
            rows = []

        changed = set(normalized)
        for row in rows if isinstance(rows, list) else []:
            if not isinstance(row, dict):
                continue
            fp = str(row.get("file_path") or "").replace("\\", "/").strip()
            if fp not in changed:
                continue
            findings.append({
                "id": row.get("id"),
                "rule_id": row.get("rule_id"),
                "file_path": fp,
                "severity": row.get("severity"),
                "status": "open",
                "message": row.get("message"),
                "detected_at": row.get("scanned_at"),
                "source": "semgrep",
            })

        return findings


def run_github_action() -> int:
    """GitHub Action 入口函数

    Returns:
        退出码：0 表示通过，1 表示有阻断发现或致命错误
    """
    # 1. 读取 PR 上下文环境变量
    base_ref = _env("GITHUB_BASE_REF", "main")
    head_ref = _env("GITHUB_HEAD_REF", "HEAD")
    workspace = _env("GITHUB_WORKSPACE", os.getcwd())

    print("=" * 60)
    print(t("cli.messages.github_action_title"))
    print("=" * 60)
    print(t("cli.messages.github_action_base_ref", ref=base_ref))
    print(t("cli.messages.github_action_head_ref", ref=head_ref))
    print(t("cli.messages.github_action_workspace", workspace=workspace))
    print("-" * 60)

    # 2. 构造 daemon 薄客户端（20.6-C3：不构造 CodeGraphDB、不打开本地数据库）
    db = _DaemonPrCheckDb()

    # 3. 运行 PR 检查
    checker = _DaemonPRChecker(db)
    try:
        result = checker.run_pr_check(base_branch=base_ref, head=head_ref)
    except Exception as e:
        print(t("cli.messages.github_action_pr_check_failed", error=e))
        return 1

    # 4. 导出 SARIF 报告（run_pr_check 已生成 sarif_report，这里直接落盘）
    sarif_path = os.path.join(workspace, _SARIF_FILENAME)
    try:
        import json
        from ..config import atomic_write_file
        sarif_report = result.get("sarif_report", {})
        atomic_write_file(
            sarif_path,
            json.dumps(sarif_report, ensure_ascii=False, indent=2),
        )
        print(t("cli.messages.github_action_sarif_written", path=sarif_path))
    except Exception as e:
        print(t("cli.messages.github_action_sarif_write_failed", error=e))

    # 5. 打印摘要
    passed = bool(result.get("passed"))
    total = result.get("total_findings", 0)
    errors = result.get("errors", 0)
    warnings = result.get("warnings", 0)
    scan_complete = bool(result.get("scan_complete", True))
    run_errors = result.get("run_errors", []) or []

    print("-" * 60)
    print(t("cli.messages.github_action_pr_summary"))
    print(t("cli.messages.github_action_pass_status", status='PASSED' if passed else 'BLOCKED'))
    print(t("cli.messages.github_action_total_findings", count=total))
    print(t("cli.messages.github_action_errors", count=errors))
    print(t("cli.messages.github_action_warnings", count=warnings))
    if not scan_complete:
        # 复审回退修复（2026-07-21 P1-1）：扫描未完成时明确提示
        print(f"  scan_complete: False ({len(run_errors)} run errors)")
        for idx, err in enumerate(run_errors[:5], 1):
            print(f"    [{idx}] {err}")
        if len(run_errors) > 5:
            print(f"    ... and {len(run_errors) - 5} more")

    # 6. 阻断判定：未通过则打印错误并 exit 1
    # 复审回退修复（2026-07-21 P1-1）：passed 现已纳入 scan_complete，
    # 即使零 finding 但扫描失败也会被阻断（避免 fail-open 放行 PR）
    if not passed:
        print("-" * 60)
        print(t("cli.messages.github_action_pr_blocked"))
        print("=" * 60)
        return 1

    print("=" * 60)
    return 0


def main() -> None:
    """命令行入口：供 `cw cicd github-action` 调用"""
    sys.exit(run_github_action())


if __name__ == "__main__":
    main()
