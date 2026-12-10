"""Phase 4.3: Python 侧 Snapshot Manager —— 协调 snapshot 注册与查询。

20.4 起 callwarden_core 导入（PySnapshotCache/PySnapshotManager/GraphStore）
与 _RUST_AVAILABLE 标记已全部移除：本地 Rust 快照快速路径与快照级差分
任务不再可用，查询由 daemon HTTP RPC（snapshot.publish / query.callers 等）
或调用方既有 SQL 降级路径承接。

职责：
- 管理 workspace_instance_id → snapshot 注册映射
- build_and_publish：优先经 daemon RPC 发布，本地构建已移除
- query：daemon RPC 承接；本地 GraphStore 查询已随 20.2/20.4 移除
- 兼容 local 模式：daemon 不可用时回退到 Python SQL 查询（20.6 删除）

ADR-003：Python 侧为薄客户端，daemon 侧 Rust GraphStore 提供服务；
本文件后续改为纯 RPC 客户端（见 20.1 清单 §2.7 注）。

Phase 4.6: 加入 QueryBudget 控制 depth/limit/timeout/frontier
"""

import logging
import threading
from typing import Optional, List, Dict, Any

from callwarden.server.query_budget import QueryBudget, default_budget

logger = logging.getLogger(__name__)


# ----------------------------------------------------------------------
# Rust 扩展可用性检测（20.4 起移除 callwarden_core 导入）
# ----------------------------------------------------------------------
# 20.4：原 ``_try_import_rust_snapshot``（PySnapshotCache/PySnapshotManager/
# GraphStore 导入）调用点与 _RUST_AVAILABLE 标记已按 ADR-003 移除；
# 进程内缓存语义没有 RPC 等价物（见 20.1 清单 §2.7 注），本文件后续改为
# 纯 RPC 客户端，本地缓存路径随 20.6 一并收敛。


# ----------------------------------------------------------------------
# SnapshotManagerService — 单例服务
# ----------------------------------------------------------------------

class SnapshotManagerService:
    """Python 侧 Snapshot Manager 服务。

    线程安全：通过 threading.Lock 保护 _cache 字段。

    用法：
        svc = SnapshotManagerService.get_instance()
        svc.publish_snapshot("ws_abc", db_path="/path/to/callwarden.db")
        callers = svc.query_callers("ws_abc", "function_name")
    """

    _instance: Optional["SnapshotManagerService"] = None
    _instance_lock = threading.Lock()

    def __init__(self, max_workspaces: int = 32):
        """初始化 SnapshotManagerService。

        Args:
            max_workspaces: 最多同时缓存的 workspace snapshot 数量
        """
        self._max_workspaces = max_workspaces
        self._cache = None
        self._lock = threading.Lock()
        # workspace_id → 查询视图（20.4 起 Rust 后端已移除，恒为空）
        self._rust_stores: Dict[str, Any] = {}
        logger.warning("SnapshotManagerService 初始化（Rust 后端不可用，仅 local 模式）")

    @classmethod
    def get_instance(cls) -> "SnapshotManagerService":
        """获取单例。"""
        if cls._instance is None:
            with cls._instance_lock:
                if cls._instance is None:
                    cls._instance = cls()
        return cls._instance

    @classmethod
    def reset_instance(cls):
        """重置单例（测试用）。"""
        with cls._instance_lock:
            cls._instance = None

    @property
    def rust_available(self) -> bool:
        """Rust 后端是否可用。"""
        return self._cache is not None

    # ------------------------------------------------------------------
    # 发布
    # ------------------------------------------------------------------

    def publish_snapshot(
        self,
        workspace_instance_id: str,
        db_path: str,
        build_context_hash: str = "",
        snapshot_id: Optional[str] = None,
        workspace_id: int = 0,
    ) -> Optional[Dict[str, Any]]:
        """发布 snapshot（恒返回 None，保留签名兼容既有调用方）。

        20.4 移除 PySnapshotCache 后 ``_cache`` 恒为 None，本地构建发布路径
        不可达；发布权威已收敛到 daemon RPC（snapshot.publish，见
        tests/test_workspace_snapshot_rpc_http.py）。本方法仅保留签名，
        恒返回 None。
        """
        logger.debug(
            "本地发布路径不可达（_cache 恒 None），跳过 publish_snapshot（ws=%s）",
            workspace_instance_id,
        )
        return None

    # ------------------------------------------------------------------
    # 查询统计
    # ------------------------------------------------------------------

    def get_snapshot_stats(self, workspace_instance_id: str) -> Optional[Dict[str, Any]]:
        """获取 snapshot 统计信息（恒返回 None，20.4 后本地缓存已移除）。"""
        return None

    def get_current_generation(self, workspace_instance_id: str) -> int:
        """获取当前 generation（恒返回 0，20.4 后本地缓存已移除）。"""
        return 0

    def list_workspaces(self) -> List[str]:
        """列出已发布 snapshot 的 workspace（恒返回空列表，本地缓存已移除）。"""
        return []

    def evict_workspace(self, workspace_instance_id: str) -> bool:
        """移除指定 workspace（恒返回 False，20.4 后本地缓存已移除）。"""
        return False

    def gc_snapshots(self, keep_last: int = 3) -> int:
        """GC 快照：每个 workspace 保留最近 keep_last 个 generation，删除旧的。

        Args:
            keep_last: 每个 workspace 保留的快照数量

        Returns:
            删除的快照总数
        """
        if self._cache is None:
            return 0
        deleted_total = 0
        with self._lock:
            for ws_id in list(self._cache.list_workspaces()):
                mgr = self._cache.get(ws_id)
                if mgr is None:
                    continue
                # SnapshotManager 内部应提供 gc_generations 方法
                # 如果没有，直接跳过（保守策略，不删除）
                gc_fn = getattr(mgr, "gc_generations", None)
                if gc_fn is not None:
                    deleted = gc_fn(keep_last)
                    deleted_total += deleted if deleted else 0
        return deleted_total

    # ------------------------------------------------------------------
    # 查询代理：通过 Rust GraphStore 查询（ArcSwap 读路径无锁）
    # ------------------------------------------------------------------

    def _get_rust_graph_store(self, workspace_instance_id: str) -> Optional[Any]:
        """获取 workspace 对应的 Rust GraphStore 实例。"""
        return self._rust_stores.get(workspace_instance_id)

    def query_callers(
        self,
        workspace_instance_id: str,
        callee_name: str,
        qualified_name: Optional[str] = None,
        budget: Optional[QueryBudget] = None,
    ) -> List[Dict[str, Any]]:
        """查询指定 workspace 中谁调用了 callee_name。

        修复 P4-M2: 补 budget 限制，大仓库可能返回大量 caller 边。

        Args:
            budget: 查询预算（若为 None，使用默认预算）
        """
        store = self._get_rust_graph_store(workspace_instance_id)
        if store is None:
            return []
        b = budget or default_budget()
        result = store.get_callers(callee_name, qualified_name)
        return list(b.truncate_results(result))

    def query_callees(
        self,
        workspace_instance_id: str,
        caller_name: str,
        qualified_name: Optional[str] = None,
        budget: Optional[QueryBudget] = None,
    ) -> List[Dict[str, Any]]:
        """查询指定 workspace 中 caller_name 调用了哪些函数。

        修复 P4-M2: 补 budget 限制，大仓库可能返回大量 callee 边。

        Args:
            budget: 查询预算（若为 None，使用默认预算）
        """
        store = self._get_rust_graph_store(workspace_instance_id)
        if store is None:
            return []
        b = budget or default_budget()
        result = store.get_callees(caller_name, qualified_name)
        return list(b.truncate_results(result))

    def search_symbols(
        self,
        workspace_instance_id: str,
        query: str,
        kind: Optional[str] = None,
        limit: Optional[int] = None,
        budget: Optional[QueryBudget] = None,
    ) -> List[Dict[str, Any]]:
        """在指定 workspace 中搜索符号。

        Args:
            workspace_instance_id: workspace 实例 ID
            query: 搜索关键词
            kind: 符号类型过滤（可选）
            limit: 最大返回数（若为 None，使用 budget.max_results 或默认 50）
            budget: 查询预算
        """
        store = self._get_rust_graph_store(workspace_instance_id)
        if store is None:
            return []
        b = budget or default_budget()
        if limit is None:
            limit = b.max_results
        return list(store.search_symbols(query, kind, limit))

    def query_symbol(
        self,
        workspace_instance_id: str,
        qualified_name: str,
    ) -> Optional[Dict[str, Any]]:
        """按 qualified_name 精确查询符号。"""
        store = self._get_rust_graph_store(workspace_instance_id)
        if store is None:
            return None
        return store.get_symbol(qualified_name)

    def query_call_chain_down(
        self,
        workspace_instance_id: str,
        qualified_name: str,
        max_depth: Optional[int] = None,
        budget: Optional[QueryBudget] = None,
    ) -> List[Dict[str, Any]]:
        """查询下游调用链（BFS）。

        Args:
            workspace_instance_id: workspace 实例 ID
            qualified_name: 起始符号的限定名
            max_depth: 最大深度（若为 None，使用 budget.max_depth 或默认 5）
            budget: 查询预算（若为 None，使用默认预算）

        Returns:
            调用链结果列表
        """
        store = self._get_rust_graph_store(workspace_instance_id)
        if store is None:
            return []
        b = budget or default_budget()
        if max_depth is None:
            max_depth = b.max_depth
        b.start()
        result = store.get_call_chain_down(qualified_name, max_depth)
        return b.truncate_results(result)

    def query_topological_order(
        self,
        workspace_instance_id: str,
        budget: Optional[QueryBudget] = None,
    ) -> List[str]:
        """获取 workspace 的拓扑序。

        修复 P4-M2: 补 budget 限制，大仓库拓扑序可能有几万节点。

        Args:
            budget: 查询预算（若为 None，使用默认预算）
        """
        store = self._get_rust_graph_store(workspace_instance_id)
        if store is None:
            return []
        b = budget or default_budget()
        result = store.get_topological_order()
        return b.truncate_results(result)

    def query_detect_cycles(
        self,
        workspace_instance_id: str,
        budget: Optional[QueryBudget] = None,
    ) -> List[List[str]]:
        """检测 workspace 中的循环依赖。

        修复 P4-M2: 补 budget 限制，大仓库可能存在大量循环路径，
        无限制时 DFS 可能跑飞。使用 budget.max_results 截断返回数量，
        使用 budget.start()/visit_node() 做超时+节点数检查。

        Args:
            budget: 查询预算（若为 None，使用默认预算）
        """
        store = self._get_rust_graph_store(workspace_instance_id)
        if store is None:
            return []
        b = budget or default_budget()
        b.start()
        result = store.detect_cycles()
        # 截断结果数量
        return b.truncate_results(result)

    def query_stats(
        self,
        workspace_instance_id: str,
    ) -> Optional[Dict[str, Any]]:
        """获取 workspace 的统计信息。"""
        store = self._get_rust_graph_store(workspace_instance_id)
        if store is None:
            return None
        return store.stats()

    def ensure_workspace(self, workspace_instance_id: str) -> bool:
        """检查 workspace 是否已发布 snapshot。"""
        return self._cache is not None and self._cache.get(workspace_instance_id) is not None


# ----------------------------------------------------------------------
# 便捷函数
# ----------------------------------------------------------------------

def get_snapshot_service() -> SnapshotManagerService:
    """获取 SnapshotManagerService 单例。"""
    return SnapshotManagerService.get_instance()


def publish_workspace_snapshot(
    workspace_instance_id: str,
    db_path: str,
    build_context_hash: str = "",
    snapshot_id: Optional[str] = None,
    workspace_id: int = 0,
) -> Optional[Dict[str, Any]]:
    """便捷函数：发布 workspace snapshot。"""
    return get_snapshot_service().publish_snapshot(
        workspace_instance_id, db_path, build_context_hash, snapshot_id, workspace_id
    )


def get_workspace_snapshot_stats(workspace_instance_id: str) -> Optional[Dict[str, Any]]:
    """便捷函数：获取 workspace snapshot 统计。"""
    return get_snapshot_service().get_snapshot_stats(workspace_instance_id)
