"""`cw graph-model`：ADR 图模型 CLI 薄适配（tasks.md 17.2 / design §3.3）。

职责边界（Req 1.3、1.5）：只做 **参数解析 → daemon RPC 调用 → 输出格式化**；
不含路径规范化、去重、忽略规则等业务逻辑，全部由 daemon
（`graph_model.*` RPC，tasks.md 17.1）实现。daemon 不可用时
`call_daemon` fail-closed 抛 `DaemonUnavailableError`，绝不降级本地 SQLite。

命令面（与 RPC 一一对应）：

    cw graph-model repo identify <path>
    cw graph-model repo list [--data-class C] [--limit N]
    cw graph-model workspace register <root> [--allow-external]
    cw graph-model workspace resolve <workspace_id>
    cw graph-model workspace list [--repo-id N] [--include-inactive]
    cw graph-model project create <name>
    cw graph-model project list
    cw graph-model snapshot build <repo_root> --repo-id N [--commit REF]
    cw graph-model snapshot refresh-overlay <root> --workspace-id N

阶段 3 执行入口（tasks.md 18-remediation-A，`graph_model.migration.*`）：

    cw graph-model migration status --legacy <db> --graph <db>
    cw graph-model migration plan --legacy <db> --graph <db> [--tolerance 0.01]
    cw graph-model migration execute --legacy <db> --graph <db>      # 别名 migrate
    cw graph-model migration compare --legacy <db> --graph <db> --governance <db>
    cw graph-model migration switch --config <daemon.json> --graph <db> [--restart]
    cw graph-model migration rollback --config <daemon.json>

阶段 2 治理库 bootstrap（stage3-checkpoint-G5 整改，`graph_model.migration.governance.*`）：

    cw graph-model migration governance status --legacy <db> --governance <db>
    cw graph-model migration governance plan --legacy <db> --registry <db> --governance <db>
    cw graph-model migration governance execute --legacy <db> --registry <db> \
        --governance <db> --confirmed-by <who> --note <why>
"""
from __future__ import annotations

import argparse
import io
import json
import sys
from contextlib import redirect_stdout
from typing import Any, Dict, List, Optional, Tuple

from .dispatcher import call_daemon

# 写方法（与 daemon Protected_Mutation 清单一致）
_WRITE_ACTIONS = {
    ("workspace", "register"),
    ("project", "create"),
    ("snapshot", "build"),
    ("snapshot", "refresh-overlay"),
    ("migration", "execute"),
    ("migration", "switch"),
    ("migration", "rollback"),
}

# argparse 别名 → 规范 action（别名只为命令可读性，不改变 RPC 映射）
_ACTION_ALIASES = {"migrate": "execute", "reindex-compare": "compare"}

# 顶层快捷写法：cw graph-model migrate/... 等价于 cw graph-model migration ...
_TOP_LEVEL_SHORTCUTS = {"migrate", "reindex-compare", "switch", "rollback"}

JSON_FLAG_HELP = "以 JSON 输出（脚本/Agent 消费）"


def _build_parser() -> argparse.ArgumentParser:
    """构建 `cw graph-model` 参数解析器（仅声明参数，不触达数据库）。"""
    parser = argparse.ArgumentParser(
        prog="cw graph-model",
        description="ADR 图模型：repo / workspace view / project / snapshot（经 daemon RPC）",
    )
    parser.add_argument("--json", action="store_true", help=JSON_FLAG_HELP)
    groups = parser.add_subparsers(dest="group", required=True)

    repo = groups.add_parser("repo", help="repo 身份识别与查询")
    repo_sub = repo.add_subparsers(dest="action", required=True)
    identify = repo_sub.add_parser("identify", help="识别路径所属 repo 身份")
    identify.add_argument("path", help="仓库路径")
    repo_list = repo_sub.add_parser("list", help="列出已登记 repos")
    repo_list.add_argument("--data-class", dest="data_class", help="按 data_class 过滤（production/test）")
    repo_list.add_argument("--limit", type=int, default=200, help="返回条数上限（默认 200）")
    repo_list.add_argument("--json", action="store_true", help=JSON_FLAG_HELP)

    workspace = groups.add_parser("workspace", help="workspace view 注册/解析/列表")
    ws_sub = workspace.add_subparsers(dest="action", required=True)
    register = ws_sub.add_parser("register", help="注册或幂等刷新 workspace view")
    register.add_argument("root", help="workspace 根路径")
    register.add_argument("--allow-external", action="store_true",
                          help="允许登记 data_root 之外的外部路径")
    resolve = ws_sub.add_parser("resolve", help="解析 workspace 别名/tombstone")
    resolve.add_argument("workspace_id", type=int, help="workspace id")
    ws_list = ws_sub.add_parser("list", help="列出 workspace view")
    ws_list.add_argument("--repo-id", dest="repo_id", type=int, help="按 repo 过滤")
    ws_list.add_argument("--include-inactive", action="store_true", help="包含已失效 workspace")
    ws_list.add_argument("--limit", type=int, default=200, help="返回条数上限（默认 200）")
    ws_list.add_argument("--json", action="store_true", help=JSON_FLAG_HELP)

    project = groups.add_parser("project", help="project 创建与查询")
    project_sub = project.add_subparsers(dest="action", required=True)
    create = project_sub.add_parser("create", help="按名称幂等创建 project")
    create.add_argument("name", help="project 名称")
    project_sub.add_parser("list", help="列出 projects")

    snapshot = groups.add_parser("snapshot", help="repo snapshot 构建与 overlay 刷新")
    snap_sub = snapshot.add_subparsers(dest="action", required=True)
    build = snap_sub.add_parser("build", help="构建 repo snapshot（写入 graph.db）")
    build.add_argument("repo_root", help="repo 根路径")
    build.add_argument("--repo-id", dest="repo_id", type=int, required=True, help="治理库 repo id")
    build.add_argument("--commit", default="HEAD", help="git commit / ref（默认 HEAD）")
    overlay = snap_sub.add_parser("refresh-overlay", help="刷新 workspace overlay")
    overlay.add_argument("root", help="workspace 根路径")
    overlay.add_argument("--workspace-id", dest="workspace_id", type=int, required=True,
                         help="workspace id")

    migration = groups.add_parser(
        "migration", help="阶段 3 执行入口（H 层迁移 / 重新索引比对 / 图谱切换与回退）",
    )
    mig_sub = migration.add_subparsers(dest="action", required=True)
    for name, help_text, aliases in (
        ("status", "只读：三库存在性与 H 层逐表行数", []),
        ("plan", "只读：迁移表清单、阻断项与可执行判定", []),
        ("execute", "执行 H 层迁移并用旧库计数复核", ["migrate"]),
        ("compare", "只读：重新索引后符号数偏差比对", ["reindex-compare"]),
    ):
        leaf = mig_sub.add_parser(name, aliases=aliases, help=help_text)
        leaf.add_argument("--legacy", dest="legacy_path", required=True,
                          help="旧库路径（callwarden.db）")
        leaf.add_argument("--graph", dest="graph_path", required=True,
                          help="目标图库路径（graph.db）")
        if name == "compare":
            leaf.add_argument("--governance", dest="governance_path", required=True,
                              help="治理库路径（governance.db）")
        elif name == "plan":
            leaf.add_argument("--governance", dest="governance_path",
                              help="治理库路径（仅记录，不打开）")
        else:
            leaf.add_argument("--governance", dest="governance_path",
                              help="治理库路径（仅状态展示存在性）")
        if name in ("plan", "compare"):
            leaf.add_argument("--tolerance", type=float, default=None,
                              help="符号数允许偏差（默认 0.01 = 1%%）")
        leaf.add_argument("--json", action="store_true", help=JSON_FLAG_HELP)

    switch = mig_sub.add_parser("switch", help="切换 daemon 配置图谱路径到 graph.db")
    switch.add_argument("--config", dest="config_path", required=True,
                        help="daemon 配置文件路径（在其旁生成 .stage3-backup）")
    switch.add_argument("--graph", dest="graph_path", required=True, help="目标 graph.db 路径")
    switch.add_argument(
        "--restart",
        action="store_true",
        help="写配置后受控重启 daemon 并校验生效；失败自动 rollback 并再次重启（Req 15.9）",
    )
    switch.add_argument(
        "--restart-timeout",
        dest="restart_timeout",
        type=float,
        default=60.0,
        help="重启后等待 daemon 就绪的秒数（默认 60）",
    )
    switch.add_argument("--json", action="store_true", help=JSON_FLAG_HELP)
    rollback = mig_sub.add_parser("rollback", help="按 .stage3-backup 回退图谱路径")
    rollback.add_argument("--config", dest="config_path", required=True,
                          help="daemon 配置文件路径")
    rollback.add_argument("--json", action="store_true", help=JSON_FLAG_HELP)

    # 阶段 2 治理库 bootstrap（stage3-checkpoint-G5）：split 走旧库只读 attach，
    # 目标 governance.db 必须不存在；execute 需显式确认人/说明（Req 17.12）。
    governance = mig_sub.add_parser(
        "governance", help="阶段 2 治理库 bootstrap（schema 引导 / split / 合并 / B2）",
    )
    gov_sub = governance.add_subparsers(dest="gov_action", required=True)
    gov_status = gov_sub.add_parser("status", help="只读：治理库存在性与 ADR schema 逐表行数")
    gov_plan = gov_sub.add_parser("plan", help="只读：合并计划渲染、未映射引用与阻断项")
    gov_execute = gov_sub.add_parser("execute", help="执行 split/合并/校验/B2（写）")
    for leaf in (gov_status, gov_plan, gov_execute):
        leaf.add_argument("--legacy", dest="legacy_path", required=True,
                          help="旧库路径（callwarden.db，只读 attach）")
        leaf.add_argument("--governance", dest="governance_path", required=True,
                          help="目标治理库路径（governance.db，必须不存在）")
        leaf.add_argument("--json", action="store_true", help=JSON_FLAG_HELP)
    for leaf in (gov_plan, gov_execute):
        leaf.add_argument("--registry", dest="registry_path", required=True,
                          help="daemon registry.db 路径（只读；不存在按空输入处理）")
        leaf.add_argument("--b2", dest="b2_path", default=None,
                          help="B2 基线备份输出路径（默认同目录 b2-<unix>.db）")
    gov_execute.add_argument("--confirmed-by", dest="confirmed_by", required=True,
                             help="计划确认人（Req 17.12）")
    gov_execute.add_argument("--note", dest="note", required=True,
                             help="确认说明（随迁移证据留档）")

    return parser


def _collect(args: argparse.Namespace) -> Tuple[str, Dict[str, Any]]:
    """把 argparse 结果映射为（RPC 方法, 参数），不做任何业务处理。"""
    group, action = args.group, args.action
    if group == "repo" and action == "identify":
        return "graph_model.repo.identify", {"path": args.path}
    if group == "repo" and action == "list":
        params: Dict[str, Any] = {"limit": args.limit}
        if args.data_class:
            params["data_class"] = args.data_class
        return "graph_model.repo.list", params
    if group == "workspace" and action == "register":
        return "graph_model.workspace.register", {
            "root": args.root,
            "allow_external": bool(args.allow_external),
        }
    if group == "workspace" and action == "resolve":
        return "graph_model.workspace.resolve", {"workspace_id": args.workspace_id}
    if group == "workspace" and action == "list":
        params = {"limit": args.limit, "include_inactive": bool(args.include_inactive)}
        if args.repo_id is not None:
            params["repo_id"] = args.repo_id
        return "graph_model.workspace.list", params
    if group == "project" and action == "create":
        return "graph_model.project.create", {"name": args.name}
    if group == "project" and action == "list":
        return "graph_model.project.list", {}
    if group == "snapshot" and action == "build":
        return "graph_model.snapshot.build", {
            "repo_root": args.repo_root,
            "repo_id": args.repo_id,
            "commit": args.commit,
        }
    if group == "snapshot" and action == "refresh-overlay":
        return "graph_model.snapshot.refresh_overlay", {
            "root": args.root,
            "workspace_id": args.workspace_id,
        }
    if group == "migration" and action in ("status", "plan", "execute", "compare"):
        params = _migration_paths(args)
        tolerance = getattr(args, "tolerance", None)
        if tolerance is not None:
            params["tolerance"] = tolerance
        return f"graph_model.migration.{action}", params
    if group == "migration" and action == "switch":
        return "graph_model.migration.switch", {
            "config_path": args.config_path,
            "graph_path": args.graph_path,
        }
    if group == "migration" and action == "rollback":
        return "graph_model.migration.rollback", {"config_path": args.config_path}
    if group == "migration" and action == "governance":
        params = {
            "legacy_path": args.legacy_path,
            "governance_path": args.governance_path,
        }
        registry = getattr(args, "registry_path", None)
        if registry:
            params["registry_path"] = registry
        b2 = getattr(args, "b2_path", None)
        if b2:
            params["b2_path"] = b2
        if args.gov_action == "execute":
            params["confirmed_by"] = args.confirmed_by
            params["note"] = args.note
        return f"graph_model.migration.governance.{args.gov_action}", params
    raise SystemExit(f"ERROR: 未接线的 graph-model 子命令: {group} {action}")


def _migration_paths(args: argparse.Namespace) -> Dict[str, Any]:
    """阶段 3 路径参数原样透传（客户端不做任何规范化/默认值推导）。"""
    params: Dict[str, Any] = {
        "legacy_path": args.legacy_path,
        "graph_path": args.graph_path,
    }
    governance = getattr(args, "governance_path", None)
    if governance:
        params["governance_path"] = governance
    return params


# 列表类响应的列定义（键, 标题）；未列出的键按出现顺序保底输出
_TABLE_COLUMNS: Dict[str, List[Tuple[str, str]]] = {
    "repos": [
        ("repo_id", "ID"),
        ("kind", "KIND"),
        ("identity_key", "IDENTITY"),
        ("data_class", "CLASS"),
        ("status", "STATUS"),
    ],
    "workspaces": [
        ("workspace_id", "ID"),
        ("repo_id", "REPO"),
        ("kind", "KIND"),
        ("display_root", "ROOT"),
        ("workspace_instance_id", "INSTANCE"),
    ],
    "projects": [
        ("project_id", "ID"),
        ("name", "NAME"),
        ("created_at", "CREATED_AT"),
    ],
}


def _print_rows(rows: List[Dict[str, Any]], columns: List[Tuple[str, str]]) -> None:
    """按列定义打印简单对齐表格（客户端只做展示）。"""
    if not rows:
        print("(empty)")
        return
    widths = [len(title) for _, title in columns]
    rendered: List[List[str]] = []
    for row in rows:
        cells = [str(row.get(key, "")) for key, _ in columns]
        rendered.append(cells)
        widths = [max(w, len(c)) for w, c in zip(widths, cells)]
    print("  ".join(title.ljust(w) for (_, title), w in zip(columns, widths)))
    for cells in rendered:
        print("  ".join(cell.ljust(w) for cell, w in zip(cells, widths)))


def _format(result: Any, as_json: bool, list_key: Optional[str]) -> None:
    """输出格式化：JSON 原样透传，文本模式按列表键/键值对展示。"""
    if as_json:
        print(json.dumps(result, ensure_ascii=False, indent=2, sort_keys=True))
        return
    if list_key and isinstance(result, dict) and isinstance(result.get(list_key), list):
        rows = result[list_key]
        _print_rows(rows, _TABLE_COLUMNS.get(list_key, []))
        print(f"({len(rows)} {list_key})")
        return
    if isinstance(result, dict):
        for key, value in result.items():
            if isinstance(value, (dict, list)):
                value = json.dumps(value, ensure_ascii=False)
            print(f"{key}: {value}")
        return
    print(result)


def _same_path(left: str, right: str) -> bool:
    """路径等价比较（Windows 忽略大小写与分隔符差异，避免误判触发回退）。"""
    def norm(value: str) -> str:
        value = value.strip().replace("\\", "/").rstrip("/")
        return value.lower() if sys.platform == "win32" else value

    return norm(left) == norm(right)


def _restart_daemon(wait_seconds: float) -> None:
    """受控重启本机 HTTP daemon（stop → start --wait）。

    daemon 生命周期命令的 JSON 输出被抑制，避免与本命令结果混淆；
    非 0 退出码原样转为异常，由调用方决定是否回退。
    """
    from .daemon_commands import run_daemon_command

    buffer = io.StringIO()
    with redirect_stdout(buffer):
        stop_rc = run_daemon_command(["stop"])
        start_rc = run_daemon_command(["start", "--wait", str(wait_seconds)]) if stop_rc == 0 else 1
    if stop_rc != 0:
        raise RuntimeError(f"E_DAEMON_STOP_FAILED: cw daemon stop 返回 {stop_rc}")
    if start_rc != 0:
        raise RuntimeError(f"E_DAEMON_START_FAILED: cw daemon start 返回 {start_rc}")


def _verify_effective_config(config_path: str, graph_path: str) -> None:
    """校验配置文件里的生效图谱路径与切换目标一致（Req 15.9 健康校验）。"""
    try:
        with open(config_path, "r", encoding="utf-8") as fh:
            cfg = json.load(fh)
    except (OSError, ValueError) as exc:
        raise RuntimeError(f"E_STAGE_SWITCH_CONFIG_UNREADABLE: {exc}") from exc
    effective = str(cfg.get("codegraph_db_path_template", ""))
    if not _same_path(effective, graph_path):
        raise RuntimeError(
            f"E_STAGE_SWITCH_NOT_EFFECTIVE: 配置生效值 {effective!r} 与目标 {graph_path!r} 不符"
        )


def _run_switch_with_restart(args: argparse.Namespace) -> int:
    """配置切换 → 受控重启 → 生效校验；任一步失败自动 rollback 并再次重启。

    Req 15.9：切换后服务不可用或配置未生效时，必须恢复原配置路径并重启。
    返回 0 表示切换已生效；1 表示已尝试回退（`rolled_back` 字段说明回退是否完整）。
    """
    switch_result = call_daemon(
        "graph_model.migration.switch",
        {"config_path": args.config_path, "graph_path": args.graph_path},
        "PROTECTED_MUTATION",
    )
    try:
        _restart_daemon(args.restart_timeout)
        _verify_effective_config(args.config_path, args.graph_path)
    except Exception as exc:  # 编排层需捕获任意失败并回退，不得静默继续
        rollback_errors: List[str] = []
        try:
            call_daemon(
                "graph_model.migration.rollback",
                {"config_path": args.config_path},
                "PROTECTED_MUTATION",
            )
        except Exception as rb_exc:  # 回退失败必须留痕，不能掩盖原始失败
            rollback_errors.append(f"rollback: {rb_exc}")
        try:
            _restart_daemon(args.restart_timeout)
        except Exception as restart_exc:  # 回退后的重启失败同样留痕
            rollback_errors.append(f"restart: {restart_exc}")
        print(json.dumps({
            "ok": False,
            "action": "switch_restart",
            "stage": "verify",
            "error": str(exc),
            "rolled_back": not rollback_errors,
            "rollback_errors": rollback_errors,
            "switch": switch_result,
        }, ensure_ascii=False, indent=2, sort_keys=True))
        return 1
    print(json.dumps({
        "ok": True,
        "action": "switch_restart",
        "verified": True,
        "switch": switch_result,
    }, ensure_ascii=False, indent=2, sort_keys=True))
    return 0


def run_graph_model_command(argv: List[str]) -> int:
    """入口：解析参数 → 调用 daemon RPC → 格式化输出。"""
    parser = _build_parser()
    argv = list(argv)
    # 顶层快捷写法：cw graph-model migrate/... → cw graph-model migration migrate/...
    if argv and argv[0] in _TOP_LEVEL_SHORTCUTS:
        argv = ["migration", *argv]
    args = parser.parse_args(argv)
    args.action = _ACTION_ALIASES.get(args.action, args.action)
    # G-6：switch --restart 走受控重启编排（写配置 → 重启 → 校验 → 失败回退）
    if (
        args.group == "migration"
        and args.action == "switch"
        and getattr(args, "restart", False)
    ):
        return _run_switch_with_restart(args)
    method, params = _collect(args)
    governance_execute = (
        args.group == "migration"
        and args.action == "governance"
        and getattr(args, "gov_action", None) == "execute"
    )
    op_class = (
        "PROTECTED_MUTATION"
        if (args.group, args.action) in _WRITE_ACTIONS or governance_execute
        else "READ_ONLY"
    )
    result = call_daemon(method, params, op_class)
    list_key = {
        "repo.list": "repos",
        "workspace.list": "workspaces",
        "project.list": "projects",
    }.get(f"{args.group}.{args.action}")
    as_json = bool(getattr(args, "json", False))
    _format(result, as_json, list_key)
    return 0
