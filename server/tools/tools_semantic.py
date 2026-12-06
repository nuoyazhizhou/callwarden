"""语义与外部符号面：语义搜索/外部符号/GC 备份审计

拆分自 server/mcp_server.py（1260-1590 行区间），由 register(mcp) 注册。

H4B-C（T-1786590214634-9e740cdc-h4b-compat-read）：compatibility read HTTP cutover
- H0 capability registry（.trae-cn/evidence/http-daemon-capability-matrix.json）：
  本模块 19 个工具全部 backend=python_compat、daemon_rpc_method=none。
- dispatch.rs 无任何 semantic.* / ownership.* / gc_* 等 RPC 分支（DaemonStateExt
  trait 默认返回 method_not_found）。因此 HTTP 模式下禁止调用 _call_daemon_rpc
  指向不存在的 RPC——伪路由会在 HTTP 模式抛 method_not_found，违反 fail-closed 契约。
- 本模块工具在 HTTP 模式下 fail-closed：经 _http_unsupported() 返回结构化
  unsupported 错误，不直连本地 SQLite（不构造 CodeGraphDB，无 SQLite fallback）；
  非 HTTP（legacy）模式保持本地 get_db() 执行，公开方法语义不变。
- compat_route 扩展（把 python_compat 方法注册到 H3 compat worker）由
  h4b-registry-docs（...h4b-registry-docs）承接；本任务不触碰 Rust/compat_registry。
"""

# [L2] 语义搜索工具（semantic_search / find_similar_functions / embed_*）
# [L11] 外部符号与 GC 备份审计工具（get_project_dependencies / gc_archive_list 等）

from typing import Any, Dict

from .._mcp_common import get_db  # noqa: F401 —— re-export facade：测试与 legacy HTTP 路径经本模块访问（lint 第三批曾误删）

from mcp.server.fastmcp import FastMCP


from ..daemon_client import route_rpc as _route


def register(mcp: FastMCP) -> None:
    @mcp.tool()
    def semantic_search(query: str, top_k: int = 5) -> list:
        """语义搜索：用自然语言查找相关函数

        Args:
            query: 自然语言查询（如"处理用户认证的函数"）
            top_k: 返回结果数量（默认 5）

        Returns:
            匹配函数列表，含 qualified_name、file_path、相似度分数
        """
        return _route('semantic_search', {"query": query, "top_k": top_k}, 'READ_ONLY')

    @mcp.tool()
    def find_similar_functions(qualified_name: str, threshold: float = 0.8, top_k: int = 20) -> list:
        """查找与指定函数语义相似的其他函数

        用于发现重复代码、隐式依赖和可合并函数。

        Args:
            qualified_name: 函数限定名
            threshold: 相似度阈值（默认 0.8）
            top_k: 返回数量限制

        Returns:
            相似函数列表
        """
        return _route('find_similar_functions', {"qualified_name": qualified_name, "threshold": threshold, "top_k": top_k}, 'READ_ONLY')

    @mcp.tool()
    def embed_symbols(force: bool = False) -> dict:
        """为所有函数生成向量嵌入（首次使用前需执行）

        Args:
            force: 是否强制重新嵌入已有函数

        Returns:
            嵌入统计（总数、成功、跳过、失败）
        """
        _res = _route('task.job_submit', {**{"force": force}, "job_type": "embed", "sync": True}, 'PROTECTED_MUTATION')
        return _res.get("result") if isinstance(_res, dict) and "result" in _res else _res

    @mcp.tool()
    def embed_single_symbol(symbol_hash: str) -> dict:
        """为单个函数生成向量嵌入

        Args:
            symbol_hash: 函数的内容哈希

        Returns:
            {"success": bool, "symbol_hash": str, "message": str}
        """
        _res = _route('task.job_submit', {**{"symbol_hash": symbol_hash}, "job_type": "embed_single", "sync": True}, 'PROTECTED_MUTATION')
        return _res.get("result") if isinstance(_res, dict) and "result" in _res else _res

    @mcp.tool()
    def get_symbol_commit_history(symbol_hash: str, limit: int = 20) -> list:
        """获取符号的 Git 变更历史

        查询 git_symbol_changes 表，返回该符号的所有 commit 变更记录。

        Args:
            symbol_hash: 符号内容哈希
            limit: 返回数量限制

        Returns:
            变更历史列表（commit_hash / timestamp / author / message / change_type）
        """
        return _route('get_symbol_commit_history', {"symbol_hash": symbol_hash, "limit": limit}, 'READ_ONLY')

    @mcp.tool()
    def parse_codeowners(file_path: str = "") -> list:
        """解析 CODEOWNERS 文件，返回所有权规则列表（不写入数据库）

        用于预览 CODEOWNERS 文件内容，不执行导入。

        Args:
            file_path: CODEOWNERS 文件路径（为空则使用默认路径 .github/CODEOWNERS）

        Returns:
            所有权规则列表（pattern / owners）
        """
        return _route('parse_codeowners', {"file_path": file_path}, 'READ_ONLY')

    @mcp.tool()
    def import_codeowners() -> dict:
        """从 CODEOWNERS 文件导入所有权到数据库

        解析 .github/CODEOWNERS 或 CODEOWNERS 文件，将路径模式与所有者关联写入 file_owners 表。

        Returns:
            导入统计（规则数 / 已关联文件数 / 未匹配文件数）
        """
        _res = _route('task.job_submit', {**{}, "job_type": "codeowners", "sync": True}, 'PROTECTED_MUTATION')
        return _res.get("result") if isinstance(_res, dict) and "result" in _res else _res

    @mcp.tool()
    def import_git_blame() -> dict:
        """从 git log 导入每个文件最近一次提交者信息作为所有权补充

        对每个 file_instance 执行 git log -1 获取最近提交者，写入 file_owners 表（source=git_blame）。
        适用于没有 CODEOWNERS 文件的项目，或作为 CODEOWNERS 的补充。

        Returns:
            导入统计（文件数 / 成功 / 失败）
        """
        _res = _route('task.job_submit', {**{}, "job_type": "git_blame", "sync": True}, 'PROTECTED_MUTATION')
        return _res.get("result") if isinstance(_res, dict) and "result" in _res else _res

    @mcp.tool()
    def get_project_dependencies(languages: list = None) -> dict:
        """读取项目直接依赖清单，不展开传递依赖"""
        return _route('get_project_dependencies', {"languages": languages}, 'READ_ONLY')

    @mcp.tool()
    def import_project_dependencies() -> dict:
        """导入项目直接依赖的第一层外部符号"""
        _res = _route('task.job_submit', {**{}, "job_type": "project_deps", "sync": True}, 'PROTECTED_MUTATION')
        return _res.get("result") if isinstance(_res, dict) and "result" in _res else _res

    @mcp.tool()
    def prune_external_symbols(keep_project_deps: bool = True,
                               package_names: list = None,
                               vacuum: bool = False) -> dict:
        """清理外部符号；可保留项目直接依赖并可 VACUUM 释放空间"""
        _res = _route('task.job_submit', {**{"keep_project_deps": keep_project_deps, "package_names": package_names, "vacuum": vacuum}, "job_type": "prune_external", "sync": True}, 'PROTECTED_MUTATION')
        return _res.get("result") if isinstance(_res, dict) and "result" in _res else _res

    @mcp.tool()
    def gc_retention(older_than_days: int = None,
                     keep_versions: int = None,
                     include_external: bool = None,
                     external_stale_days: int = None,
                     dry_run: bool = True,
                     backup: bool = None,
                     vacuum: bool = None,
                     save_policy: bool = False) -> dict:
        """按冷热策略清理旧版本/外部符号；默认只预演，应用前压缩备份整库"""
        return _route('admin.gc_retention', {"older_than_days": older_than_days, "keep_versions": keep_versions, "include_external": include_external, "external_stale_days": external_stale_days, "dry_run": dry_run, "backup": backup, "vacuum": vacuum, "save_policy": save_policy}, 'READ_ONLY')

    @mcp.tool()
    def gc_policy_get() -> dict:
        """读取当前 workspace 的 GC retention 策略"""
        return _route('admin.gc_policy_get', {}, 'READ_ONLY')

    @mcp.tool()
    def gc_policy_set(older_than_days: int = None,
                      keep_versions: int = None,
                      include_external: bool = None,
                      external_stale_days: int = None,
                      backup_enabled: bool = None,
                      vacuum_enabled: bool = None) -> dict:
        """更新当前 workspace 的 GC retention 策略"""
        return _route('admin.gc_policy_set', {"older_than_days": older_than_days, "keep_versions": keep_versions, "include_external": include_external, "external_stale_days": external_stale_days, "backup_enabled": backup_enabled, "vacuum_enabled": vacuum_enabled}, 'PROTECTED_MUTATION')

    @mcp.tool()
    def gc_archive_list(limit: int = 20) -> list:
        """列出当前数据库目录下的 gc_archives/*.db.gz 备份文件

        Args:
            limit: 最多返回多少条（默认 20，按 mtime 倒序）

        Returns:
            备份文件列表，每条含 path/name/size/mtime/reason
        """
        return _route('admin.gc_archive_list', {"limit": limit}, 'READ_ONLY')

    @mcp.tool()
    def gc_archive_inspect(path: str) -> dict:
        """检查 GC 备份文件内容（只读模式，不解压到磁盘永久位置）

        Args:
            path: 备份文件路径（.db.gz，支持相对 gc_archives 目录的简写）

        Returns:
            备份文件元信息与内容摘要，含 schema_version/tables 列表/
            workspace_count/file_version_count/symbol_count/call_count/
            gc_runs_count/archived_files_count
        """
        return _route('admin.gc_archive_inspect', {"path": path}, 'READ_ONLY')

    @mcp.tool()
    def gc_audit_list(limit: int = 20, operation: str = None) -> list:
        """查询 GC 审计历史记录

        Args:
            limit: 最多返回多少条（默认 20，钳制到 [1, 500]）
            operation: 按操作类型过滤（retention/archive/purge）；None 表示不过滤

        Returns:
            审计记录列表，按 started_at 倒序，每条含 id/operation/dry_run/
            policy_json/candidate_counts/deleted_counts/backup_path/backup_size/
            started_at/completed_at/status/error/operator
        """
        return _route('admin.gc_audit_list', {"limit": limit, "operation": operation}, 'READ_ONLY')

    @mcp.tool()
    def gc_audit_get(audit_id: int) -> dict:
        """查询单条 GC 审计记录详情

        Args:
            audit_id: gc_runs.id

        Returns:
            审计记录 dict（含反序列化的 JSON 字段），不存在返回空 dict
        """
        return _route('admin.gc_audit_get', {"audit_id": audit_id}, 'READ_ONLY')

    @mcp.tool()
    def gc_archive_import(path: str, file_path: str = "",
                         package_name: str = "", dry_run: bool = True) -> dict:
        """从 GC 备份文件导入历史数据到当前库

        设计原则：只 INSERT OR IGNORE，绝不覆盖现有事实（当前库优先）。

        Args:
            path: 备份文件路径（.db.gz，支持相对 gc_archives 目录的简写）
            file_path: 要导入的文件相对路径（如 'src/a.py'）；
                       file_path 与 package_name 至少指定一个
            package_name: 要导入的外部包名
            dry_run: True=只统计不实际导入（默认）

        Returns:
            {
                "path": str, "dry_run": bool, "target": str, "target_value": str,
                "imported": dict, "skipped": dict, "candidate": dict, "errors": list
            }
        """
        return _route('admin.gc_archive_import', {"path": path, "file_path": file_path, "package_name": package_name, "dry_run": dry_run}, 'PROTECTED_MUTATION')


# 语义组只读白名单：P0-COMPAT-v3 起清空，空常量保留供退役断言
# 引用（tests/test_mcp_compat_tools_*_http_rpc.py 断言 == {}）。
# 退役 handler、_bind_readonly_db、_SEMANTIC_COMPAT_SCOPE 与 compat_registry
# 旧 import 已于 T-1796110768178-3a8e23cc（20.6-C2 本地模式退役）删除。
_SEMANTIC_READ_ONLY_METHODS: Dict[str, Any] = {}

