#!/usr/bin/env python3
"""gen_route_matrix.py —— 从工具路由矩阵生成派生物（T01 脚手架）。

设计契约：`deliverables/software-company/tool_migration_matrix.json` 是 MCP 工具的
**单一真相源**；本脚本只做读取与派生，不修改矩阵内容。

输出（写入仓库对应位置）：
- `--emit-json`           刷新/校验矩阵 JSON（工具名集合来自本文件 TOOL_MODULES 提取，
                          路由元数据来自 ROUTE_OVERRIDES；二者合并后写回 JSON）。
- `--emit-rust`           把 TOOL_ROUTES 条目段写回 route_matrix.rs 生成区间
                          （BEGIN/END GENERATED ROUTE ENTRIES marker 之间）。
- `--check`               只读自检：内存生成结果 vs 磁盘矩阵 JSON + Rust mirror
                          条目段 byte-drift 比较，不写任何文件；退出码 0/1。
- `--emit-dispatch`       打印 dispatch.rs 分支声明清单（人工核对/生成代码片段）。
- `--emit-registry`       打印 capability registry 行清单。
- `--emit-whitelist`      打印 COMPAT_ROUTE_WHITELIST 条目清单。
- `--emit-shell`          打印 Python 薄壳工具函数骨架（name → rpc_method 映射）。
- `--report`              打印迁移核对报告（backend/op_class/batch 分布）。

用法：
    python scripts/gen_route_matrix.py --emit-json
    python scripts/gen_route_matrix.py --report
"""
from __future__ import annotations

import json
import os
import re
import sys
from typing import Any, Dict, List, Optional, Set, Tuple

_REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
_MATRIX_PATH = os.path.join(
    _REPO_ROOT, "deliverables", "software-company", "tool_migration_matrix.json"
)

# ---------------------------------------------------------------------------
# 1. 工具模块清单（与 server/tools/__init__.py 的 _MODULES 一致）
# ---------------------------------------------------------------------------
TOOL_MODULES: List[str] = [
    "tools_query",
    "tools_workspace",
    "tools_semantic",
    "tools_task",
    "tools_summary",
    "tools_security",
    "tools_rules",
    "tools_collab",
    "tools_dependency_graph",
    "tools_identity",
    "tools_lease",
    "tools_task_prompt",
    "tools_graph_model",
]


def extract_tool_names(module_name: str) -> List[str]:
    """从 server/tools/<module>.py 提取 @mcp.tool() 装饰的 MCP 工具函数名。

    兼容 `@mcp.tool()` 与 `@mcp.tool(name=...)` 两种装饰器写法；
    找不到文件时回退到内置清单（保证脚手架在薄壳化前后均可用）。
    """
    path = os.path.join(_REPO_ROOT, "server", "tools", f"{module_name}.py")
    try:
        with open(path, "r", encoding="utf-8") as fh:
            src = fh.read()
    except OSError:
        return _FALLBACK_NAMES.get(module_name, [])
    names = re.findall(r"@mcp\.tool\([^)]*\)\s*\n\s*def (\w+)\(", src)
    names += re.findall(r"@mcp\.tool\(\)\s*\n\s*def (\w+)\(", src)
    return sorted(set(names))


# 内置回退清单（与 `python - <<` 提取结果一致；薄壳化后可删）
_FALLBACK_NAMES: Dict[str, List[str]] = {
    "tools_query": [
        "detect_call_cycles", "export_module_graph", "find_issues", "get_call_chain_down",
        "get_call_heatmap", "get_callees", "get_callers", "get_comment_coverage",
        "get_comment_from_version", "get_deepest_functions", "get_file_history",
        "get_file_symbols", "get_impact", "get_issue_summary", "get_module_call_stats",
        "get_orphan_symbols", "get_recent_changes", "get_semgrep_findings",
        "get_semgrep_stats", "get_stats", "get_symbol", "get_symbol_history",
        "get_symbol_location", "get_test_coverage", "get_top_callers",
        "get_topological_order", "get_uncommented_symbols", "restore_all_comments",
        "restore_comment", "run_semgrep_scan", "scan_semgrep_incremental",
        "search_symbols",
    ],
    "tools_workspace": [
        "build_directory", "build_graph", "check_file_health", "delete_workspace",
        "file_grep", "file_list", "file_read", "file_symbol_content",
        "get_active_workspace", "get_code_health_check", "get_code_metrics_summary",
        "get_commit_changes", "get_complexity_hotspots", "get_coupling_analysis",
        "get_function_metrics", "get_git_commits", "get_git_stats",
        "get_largest_functions", "get_most_coupled_functions", "get_status",
        "get_symbol_content_by_hash", "import_git_history", "list_workspaces",
        "refresh_file", "register_workspace", "remove_file", "set_active_workspace",
    ],
    "tools_semantic": [
        "embed_single_symbol", "embed_symbols", "find_similar_functions",
        "gc_archive_import", "gc_archive_inspect", "gc_archive_list", "gc_audit_get",
        "gc_audit_list", "gc_policy_get", "gc_policy_set", "gc_retention",
        "get_project_dependencies", "get_symbol_commit_history", "import_codeowners",
        "import_git_blame", "import_project_dependencies", "parse_codeowners",
        "prune_external_symbols", "semantic_search",
    ],
    "tools_task": [
        "audit_verify_chain", "bootstrap_status", "cancel_job",
        "cleanup_agent_rule_sync_log", "clear_clones", "detect_clones",
        "detect_clones_async", "embed_symbols_async", "get_clone_group_detail",
        "get_clone_group_stats", "get_clone_stats", "get_commit_tasks",
        "get_defect_correlation", "get_job_stats", "get_job_status",
        "get_symbol_change_tasks", "get_symbol_issues", "get_task_commits",
        "get_task_symbol_changes", "get_test_cases", "get_test_coverage_summary",
        "get_test_stability", "get_tested_functions", "link_edit_audit_symbols",
        "list_audit_signing_keys", "list_clone_groups", "list_clones", "list_jobs",
        "query_write_audit_events", "record_task_symbol_change", "rotate_audit_signing_key", "rule_seed_bootstrap",
        "semgrep_scan_async", "task_apply", "task_capture_diff", "task_close",
        "task_completion_review", "task_create", "task_create_from_plan",
        "task_create_subtask", "task_gate_approve", "task_gate_reject",
        "task_handoff", "task_list", "task_next_step", "task_plan_template",
        "task_quality_findings", "task_report_step", "task_resolve_block",
        "task_resolve_quality_finding", "task_rollback", "task_retry_from",
        "task_split", "task_status",
        "task_status_tree", "wait_for_job", "work_next_job",
    ],
    "tools_summary": [
        "ask_codebase", "blast_radius", "churn_analysis", "cross_layer_impact",
        "defect_correlation", "defect_learn", "defect_search", "defect_stats",
        "defect_suggest_fix", "diff_to_symbol", "evolution_frequency",
        "find_uncovered_functions", "generate_summary", "get_clone_aware_impact",
        "get_coverage_for_symbol", "get_ownership_map", "get_summary",
        "get_token_savings_report", "get_vulnerability_blast_radius",
        "guardrail_add_rule", "guardrail_check_edit", "guardrail_list_rules",
        "guardrail_scan", "hotspot_evolution", "import_coverage", "project_brief",
        "record_token_savings", "repo_map", "review_readiness",
        "test_impact_selection", "who_to_ask",
    ],
    "tools_security": [
        "compare_snapshots", "cross_repo_impact", "cross_repo_summary",
        "detect_cross_repo_deps", "diff_branches", "diff_callees", "diff_callers",
        "extract_rule_candidates_from_quality_findings", "find_shared_symbols",
        "get_applicable_rules", "get_edit_history", "get_edit_stats",
        "list_branches", "lsp_check_available", "lsp_completion", "lsp_definition",
        "lsp_diagnostics", "lsp_hover", "lsp_references", "merge_preview",
        "propose_edit", "propose_range_patch", "propose_symbol_id_patch",
        "propose_symbol_patch", "register_branch", "resolve_gate_findings",
        "revert_edit", "rule_candidate_accept", "rule_candidate_create",
        "rule_candidate_list", "rule_candidate_reject", "rule_insert_agents_md_block",
        "rule_list", "rule_sync_agents_md", "run_check_gate", "switch_branch",
    ],
    "tools_rules": [
        "count_resolved_edges", "get_active_build_context", "get_build_context",
        "get_metrics", "get_resolved_edges", "get_toolchain",
        "get_workspace_toolchains", "list_build_contexts", "list_toolchains",
    ],
    "tools_collab": [
        "append_evidence", "find_evidence", "get_freshness_status",
        "get_gate_decision", "get_role_view", "submit_verdict",
        "task_remediation_create", "task_step_resolve",
    ],
    "tools_dependency_graph": [
        "build_hard_dependency_edges", "detect_dependency_cycle", "get_artifact_freshness",
        "get_dependency_edges", "get_interface_providers",
        "import_envelope_dependencies", "publish_interface",
        "record_artifact_identity", "select_interface_provider",
        "validate_revision_dependencies",
    ],
    "tools_identity": [
        "check_action_identity", "check_session_separation", "get_action_identity",
        "get_attestation_validity", "list_attestation_revocations",
        "record_action_identity", "register_attestation_revocation",
    ],
    "tools_lease": [
        "assignment_create", "assignment_revoke", "assignment_show",
        "lease_acquire", "lease_list_events", "lease_release", "lease_renew",
        "lease_status",
    ],
}

# ---------------------------------------------------------------------------
# 2. 路由元数据（rpc_method / target_backend / op_class / batch / status）
# ---------------------------------------------------------------------------
# 约定：
#   backend ∈ {rust_native, task_rpc, python_compat, declared_unavailable}
#   op_class ∈ {READ_ONLY, PROTECTED_MUTATION, GOVERNANCE_WRITE}
#   batch    ∈ {T02-fs, T02-metrics, T02-admin, T02-edit, T02-job,
#               P0-compat, existing-native, existing-task}
#   status   ∈ {migrated, transition, stable}
# 未列出的工具：target_backend=python_compat（P0 过渡，白名单只减不加），
# rpc_method=工具名（compat 路由按工具名直达 worker）。
ROUTE_OVERRIDES: Dict[str, Dict[str, str]] = {
    # ============ tools_graph_model（9，ADR-S3 17.3：daemon graph_model.* 原生路由） ============
    "graph_model_repo_identify": {"rpc_method": "graph_model.repo.identify", "backend": "rust_native", "op": "READ_ONLY", "batch": "ADR-S3", "status": "stable"},
    "graph_model_repo_list": {"rpc_method": "graph_model.repo.list", "backend": "rust_native", "op": "READ_ONLY", "batch": "ADR-S3", "status": "stable"},
    "graph_model_workspace_register": {"rpc_method": "graph_model.workspace.register", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "ADR-S3", "status": "stable"},
    "graph_model_workspace_resolve": {"rpc_method": "graph_model.workspace.resolve", "backend": "rust_native", "op": "READ_ONLY", "batch": "ADR-S3", "status": "stable"},
    "graph_model_workspace_list": {"rpc_method": "graph_model.workspace.list", "backend": "rust_native", "op": "READ_ONLY", "batch": "ADR-S3", "status": "stable"},
    "graph_model_project_create": {"rpc_method": "graph_model.project.create", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "ADR-S3", "status": "stable"},
    "graph_model_project_list": {"rpc_method": "graph_model.project.list", "backend": "rust_native", "op": "READ_ONLY", "batch": "ADR-S3", "status": "stable"},
    "graph_model_snapshot_build": {"rpc_method": "graph_model.snapshot.build", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "ADR-S3", "status": "stable"},
    "graph_model_snapshot_refresh_overlay": {"rpc_method": "graph_model.snapshot.refresh_overlay", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "ADR-S3", "status": "stable"},
    # ============ tools_query（32） ============
    "detect_call_cycles": {"rpc_method": "query.detect_cycles", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "export_module_graph": {"rpc_method": "export_module_graph", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "find_issues": {"rpc_method": "find_issues", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_call_chain_down": {"rpc_method": "query.call_chain_down", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_call_heatmap": {"rpc_method": "get_call_heatmap", "backend": "rust_native", "op": "READ_ONLY", "batch": "S2", "status": "migrated"},
    "get_callees": {"rpc_method": "query.callees", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_callers": {"rpc_method": "query.callers", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_comment_coverage": {"rpc_method": "get_comment_coverage", "backend": "rust_native", "op": "READ_ONLY", "batch": "S2", "status": "migrated"},
    "get_comment_from_version": {"rpc_method": "get_comment_from_version", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_deepest_functions": {"rpc_method": "get_deepest_functions", "backend": "rust_native", "op": "READ_ONLY", "batch": "S2", "status": "migrated"},
    "get_file_history": {"rpc_method": "query.file_history", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_file_symbols": {"rpc_method": "query.file", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_impact": {"rpc_method": "get_impact", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_issue_summary": {"rpc_method": "get_issue_summary", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_module_call_stats": {"rpc_method": "query.module_call_stats", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_orphan_symbols": {"rpc_method": "get_orphan_symbols", "backend": "rust_native", "op": "READ_ONLY", "batch": "S2", "status": "migrated"},
    "get_recent_changes": {"rpc_method": "get_recent_changes", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_semgrep_findings": {"rpc_method": "query.semgrep_findings", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_semgrep_stats": {"rpc_method": "query.semgrep_stats", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_stats": {"rpc_method": "query.stats", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_symbol": {"rpc_method": "query.symbol", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_symbol_history": {"rpc_method": "get_symbol_history", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_symbol_location": {"rpc_method": "query.symbol_location", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_test_coverage": {"rpc_method": "get_test_coverage", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_top_callers": {"rpc_method": "get_top_callers", "backend": "rust_native", "op": "READ_ONLY", "batch": "S2", "status": "migrated"},
    "get_topological_order": {"rpc_method": "query.topological_order", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_uncommented_symbols": {"rpc_method": "query.uncommented_symbols", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "restore_all_comments": {"rpc_method": "edit.restore_all_comments", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "restore_comment": {"rpc_method": "edit.restore_comment", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "run_semgrep_scan": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "semgrep_scan"},
    "scan_semgrep_incremental": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "semgrep_incremental"},
    "search_symbols": {"rpc_method": "query.search", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},

    # ============ tools_workspace（27） ============
    "build_directory": {"rpc_method": "workspace.build_directory", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-fs", "status": "migrated"},
    "build_graph": {"rpc_method": "workspace.build_graph", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-fs", "status": "migrated"},
    # S3（ADR-002 §8.2）：write_file 编排 write.grant → 本机原子写 → write.commit；
    # 矩阵以权威提交面 write.commit 登记，客户端编排语义见 daemon_client.governed_write_file。
    "file_write": {"rpc_method": "write.commit", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "S3", "status": "migrated"},
    "check_file_health": {"rpc_method": "workspace.file.health", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-fs", "status": "migrated"},
    "delete_workspace": {"rpc_method": "workspace.remove", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "existing-native", "status": "stable"},
    "file_grep": {"rpc_method": "workspace.file.grep", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-fs", "status": "migrated"},
    "file_list": {"rpc_method": "workspace.file.list", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-fs", "status": "migrated"},
    "file_read": {"rpc_method": "workspace.file.read", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-fs", "status": "migrated"},
    "file_symbol_content": {"rpc_method": "workspace.file.symbol_content", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-fs", "status": "migrated"},
    "get_active_workspace": {"rpc_method": "workspace.status", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_code_health_check": {"rpc_method": "query.code_health", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-metrics", "status": "migrated"},
    "get_code_metrics_summary": {"rpc_method": "query.metrics_summary", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-metrics", "status": "migrated"},
    "get_commit_changes": {"rpc_method": "query.git_commit_changes", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_complexity_hotspots": {"rpc_method": "query.complexity_hotspots", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-metrics", "status": "migrated"},
    "get_coupling_analysis": {"rpc_method": "query.coupling_analysis", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-metrics", "status": "migrated"},
    "get_function_metrics": {"rpc_method": "query.function_metrics", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-metrics", "status": "migrated"},
    "get_git_commits": {"rpc_method": "query.git_commits", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_git_stats": {"rpc_method": "query.git_stats", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_largest_functions": {"rpc_method": "query.largest_functions", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-metrics", "status": "migrated"},
    "get_most_coupled_functions": {"rpc_method": "query.most_coupled_functions", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-metrics", "status": "migrated"},
    "get_status": {"rpc_method": "query.status", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-metrics", "status": "migrated"},
    "get_symbol_content_by_hash": {"rpc_method": "query.symbol_content_by_hash", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-metrics", "status": "migrated"},
    "import_git_history": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "git_history"},
    "list_workspaces": {"rpc_method": "workspace.list", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "refresh_file": {"rpc_method": "workspace.file.refresh", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-fs", "status": "migrated"},
    "register_workspace": {"rpc_method": "workspace.register", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "existing-native", "status": "stable"},
    "remove_file": {"rpc_method": "workspace.file.remove", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-fs", "status": "migrated"},
    "set_active_workspace": {"rpc_method": "workspace.activate", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "existing-native", "status": "stable"},

    # ============ tools_semantic（19） ============
    "embed_single_symbol": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "embed_single"},
    "embed_symbols": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "embed"},
    "find_similar_functions": {"rpc_method": "find_similar_functions", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "gc_archive_import": {"rpc_method": "admin.gc_archive_import", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-admin", "status": "migrated"},
    "gc_archive_inspect": {"rpc_method": "admin.gc_archive_inspect", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-admin", "status": "migrated"},
    "gc_archive_list": {"rpc_method": "admin.gc_archive_list", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-admin", "status": "migrated"},
    "gc_audit_get": {"rpc_method": "admin.gc_audit_get", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-admin", "status": "migrated"},
    "gc_audit_list": {"rpc_method": "admin.gc_audit_list", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-admin", "status": "migrated"},
    "gc_policy_get": {"rpc_method": "admin.gc_policy_get", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-admin", "status": "migrated"},
    "gc_policy_set": {"rpc_method": "admin.gc_policy_set", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-admin", "status": "migrated"},
    "gc_retention": {"rpc_method": "admin.gc_retention", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-admin", "status": "migrated"},
    "get_project_dependencies": {"rpc_method": "get_project_dependencies", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_symbol_commit_history": {"rpc_method": "get_symbol_commit_history", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "import_codeowners": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "codeowners"},
    "import_git_blame": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "git_blame"},
    "import_project_dependencies": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "project_deps"},
    "parse_codeowners": {"rpc_method": "parse_codeowners", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "prune_external_symbols": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "prune_external"},
    "semantic_search": {"rpc_method": "semantic_search", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},

    # ============ tools_task（52） ============
    "audit_verify_chain": {"rpc_method": "audit_verify_chain", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    # query_write_audit_events（T-1795584884815-7777ebbc MCP 读面；batch/status
    # 与 rust_ext/src/daemon/route_matrix.rs mirror 条目逐字段一致——
    # verify_route_matrix 门禁 2 要求 mirror == M 语义相等）
    "query_write_audit_events": {"rpc_method": "query_write_audit_events", "backend": "rust_native", "op": "READ_ONLY", "batch": "T-1795584884815-7777ebbc", "status": "migrated"},
    "bootstrap_status": {"rpc_method": "bootstrap_status", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "cancel_job": {"rpc_method": "task.job_cancel", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated"},
    "cleanup_agent_rule_sync_log": {"rpc_method": "admin.cleanup_rule_sync_log", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-admin", "status": "migrated"},
    "clear_clones": {"rpc_method": "admin.clear_clones", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-admin", "status": "migrated"},
    "detect_clones": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "clone_detect"},
    "detect_clones_async": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "clone_detect"},
    "embed_symbols_async": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "embed"},
    "get_clone_group_detail": {"rpc_method": "get_clone_group_detail", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_clone_group_stats": {"rpc_method": "task.clone_group_stats", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_clone_stats": {"rpc_method": "task.clone_stats", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_commit_tasks": {"rpc_method": "query.commit_tasks", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_defect_correlation": {"rpc_method": "query.get_defect_correlation", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_job_stats": {"rpc_method": "task.job_stats", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_job_status": {"rpc_method": "task.job_status", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_symbol_change_tasks": {"rpc_method": "get_symbol_change_tasks", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_symbol_issues": {"rpc_method": "query.issues", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_task_commits": {"rpc_method": "task.get_commits", "backend": "task_rpc", "op": "READ_ONLY", "batch": "existing-task", "status": "stable"},
    "get_task_symbol_changes": {"rpc_method": "task.get_symbol_changes", "backend": "task_rpc", "op": "READ_ONLY", "batch": "existing-task", "status": "stable"},
    "get_test_cases": {"rpc_method": "query.tests", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_test_coverage_summary": {"rpc_method": "query.tests", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_test_stability": {"rpc_method": "query.tests", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_tested_functions": {"rpc_method": "query.tests", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "link_edit_audit_symbols": {"rpc_method": "task.link_edit_audit_symbols", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "list_audit_signing_keys": {"rpc_method": "list_audit_signing_keys", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "list_clone_groups": {"rpc_method": "list_clone_groups", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "list_clones": {"rpc_method": "list_clones", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "list_jobs": {"rpc_method": "task.list_jobs", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "record_task_symbol_change": {"rpc_method": "task.record_symbol_change", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "rotate_audit_signing_key": {"rpc_method": "admin.audit_rotate_key", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-admin", "status": "migrated"},
    "rule_seed_bootstrap": {"rpc_method": "rule.seed_bootstrap", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "semgrep_scan_async": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "semgrep_scan"},
    "task_apply": {"rpc_method": "task.apply", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "task_capture_diff": {"rpc_method": "task.capture_diff", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "task_close": {"rpc_method": "task.close", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "task_completion_review": {"rpc_method": "task.completion_review", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "task_create": {"rpc_method": "task.create", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "task_create_from_plan": {"rpc_method": "task.create_from_plan", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "task_create_subtask": {"rpc_method": "task.create_subtask", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "task_handoff": {"rpc_method": "task.handoff", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "task_list": {"rpc_method": "task.list", "backend": "task_rpc", "op": "READ_ONLY", "batch": "existing-task", "status": "stable"},
    "task_next_step": {"rpc_method": "task.claim", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "task_plan_template": {"rpc_method": "task_plan_template", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "task_quality_findings": {"rpc_method": "task.quality_findings", "backend": "task_rpc", "op": "READ_ONLY", "batch": "existing-task", "status": "stable"},
    "task_report_step": {"rpc_method": "task.report", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "task_resolve_block": {"rpc_method": "task.reopen", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "task_resolve_quality_finding": {"rpc_method": "task.resolve_quality_finding", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "task_rollback": {"rpc_method": "task.rollback", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "task_split": {"rpc_method": "task.split", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "task_assignment_status": {"rpc_method": "task.assignment.status", "backend": "task_rpc", "op": "READ_ONLY", "batch": "existing-task", "status": "stable"},
    "task_get_role_prompt": {"rpc_method": "task.prompt.compile", "backend": "rust_native", "op": "READ_ONLY", "batch": "RP-08", "status": "migrated"},
    "task_assignment_heartbeat": {"rpc_method": "task.assignment.heartbeat", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},
    "task_governance_projection": {"rpc_method": "task.governance_projection.get", "backend": "task_rpc", "op": "READ_ONLY", "batch": "existing-task", "status": "stable"},
    "task_status": {"rpc_method": "task.status", "backend": "task_rpc", "op": "READ_ONLY", "batch": "existing-task", "status": "stable"},
    "task_status_tree": {"rpc_method": "task.status_tree", "backend": "task_rpc", "op": "READ_ONLY", "batch": "existing-task", "status": "stable"},
    "wait_for_job": {"rpc_method": "task.wait_for_job", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "work_next_job": {"rpc_method": "task.work_next", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "existing-task", "status": "stable"},

    # ============ tools_summary（31） ============
    "ask_codebase": {"rpc_method": "ask_codebase", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "blast_radius": {"rpc_method": "blast_radius", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "churn_analysis": {"rpc_method": "query.churn_analysis", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "cross_layer_impact": {"rpc_method": "cross_layer_impact", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "defect_correlation": {"rpc_method": "query.defect_correlation", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "defect_learn": {"rpc_method": "defect_learn", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "defect_search": {"rpc_method": "query.defect_search", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "defect_stats": {"rpc_method": "defect.stats", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "defect_suggest_fix": {"rpc_method": "query.defect_suggest_fix", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "diff_to_symbol": {"rpc_method": "query.diff_to_symbol", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "evolution_frequency": {"rpc_method": "evolution_frequency", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "find_uncovered_functions": {"rpc_method": "find_uncovered_functions", "backend": "rust_native", "op": "READ_ONLY", "batch": "S2", "status": "migrated"},
    "generate_summary": {"rpc_method": "summary.generate", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "get_clone_aware_impact": {"rpc_method": "get_clone_aware_impact", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_coverage_for_symbol": {"rpc_method": "query.coverage_for_symbol", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_ownership_map": {"rpc_method": "get_ownership_map", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_summary": {"rpc_method": "get_summary", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_token_savings_report": {"rpc_method": "get_token_savings_report", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_vulnerability_blast_radius": {"rpc_method": "get_vulnerability_blast_radius", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "guardrail_add_rule": {"rpc_method": "guardrail.add_rule", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "guardrail_check_edit": {"rpc_method": "guardrail_check_edit", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "guardrail_list_rules": {"rpc_method": "guardrail_list_rules", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "guardrail_scan": {"rpc_method": "guardrail_scan", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "hotspot_evolution": {"rpc_method": "hotspot_evolution", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "import_coverage": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "coverage"},
    "project_brief": {"rpc_method": "project_brief", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "record_token_savings": {"rpc_method": "edit.record_token_savings", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "repo_map": {"rpc_method": "repo_map", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "review_readiness": {"rpc_method": "review_readiness", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "test_impact_selection": {"rpc_method": "test_impact_selection", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "who_to_ask": {"rpc_method": "who_to_ask", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},

    # ============ tools_security（36） ============
    "compare_snapshots": {"rpc_method": "admin.snapshot_compare", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-admin", "status": "migrated"},
    "cross_repo_impact": {"rpc_method": "cross_repo_impact", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "cross_repo_summary": {"rpc_method": "cross_repo_summary", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "detect_cross_repo_deps": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "cross_repo_deps"},
    "diff_branches": {"rpc_method": "query.diff_branches", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "diff_callees": {"rpc_method": "query.diff_callees", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-edit", "status": "migrated"},
    "diff_callers": {"rpc_method": "query.diff_callers", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-edit", "status": "migrated"},
    "extract_rule_candidates_from_quality_findings": {"rpc_method": "rule.extract_candidates", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "find_shared_symbols": {"rpc_method": "find_shared_symbols", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_applicable_rules": {"rpc_method": "get_applicable_rules", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_edit_history": {"rpc_method": "get_edit_history", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "get_edit_stats": {"rpc_method": "edit.stats", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "list_branches": {"rpc_method": "list_branches", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "lsp_check_available": {"rpc_method": "lsp_check_available", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "lsp_completion": {"rpc_method": "lsp_completion", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "lsp_definition": {"rpc_method": "lsp_definition", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "lsp_diagnostics": {"rpc_method": "lsp_diagnostics", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "lsp_hover": {"rpc_method": "lsp_hover", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "lsp_references": {"rpc_method": "lsp_references", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "merge_preview": {"rpc_method": "merge_preview", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "propose_edit": {"rpc_method": "edit.propose", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "propose_range_patch": {"rpc_method": "edit.propose_range_patch", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "propose_symbol_id_patch": {"rpc_method": "edit.propose_symbol_id_patch", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "propose_symbol_patch": {"rpc_method": "edit.propose_symbol_patch", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "register_branch": {"rpc_method": "admin.branch_register", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-admin", "status": "migrated"},
    "resolve_gate_findings": {"rpc_method": "gate.resolve_findings", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "revert_edit": {"rpc_method": "edit.revert", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "rule_candidate_accept": {"rpc_method": "rule.candidate_accept", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "rule_candidate_create": {"rpc_method": "rule.candidate_create", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "rule_candidate_list": {"rpc_method": "rule_candidate_list", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "rule_candidate_reject": {"rpc_method": "rule.candidate_reject", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "rule_insert_agents_md_block": {"rpc_method": "rule.insert_agents_md_block", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "rule_list": {"rpc_method": "rule_list", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "rule_sync_agents_md": {"rpc_method": "rule.sync_agents_md", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "run_check_gate": {"rpc_method": "gate.run_check", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-edit", "status": "migrated"},
    "switch_branch": {"rpc_method": "admin.branch_switch", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-admin", "status": "migrated"},

    # ============ tools_rules（9） ============
    "count_resolved_edges": {"rpc_method": "build_context.count_resolved_edges", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_active_build_context": {"rpc_method": "build_context.active", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_build_context": {"rpc_method": "build_context.get", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_metrics": {"rpc_method": "admin.metrics_get", "backend": "rust_native", "op": "READ_ONLY", "batch": "T02-admin", "status": "migrated"},
    "get_resolved_edges": {"rpc_method": "build_context.resolved_edges", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "get_toolchain": {"rpc_method": "get_toolchain", "backend": "rust_native", "op": "READ_ONLY", "batch": "S2", "status": "migrated"},
    "get_workspace_toolchains": {"rpc_method": "get_workspace_toolchains", "backend": "rust_native", "op": "READ_ONLY", "batch": "S2", "status": "migrated"},
    "list_build_contexts": {"rpc_method": "build_context.list", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "list_toolchains": {"rpc_method": "list_toolchains", "backend": "rust_native", "op": "READ_ONLY", "batch": "S2", "status": "migrated"},

    # ============ tools_collab（8） ============
    "append_evidence": {"rpc_method": "evidence.append", "backend": "rust_native", "op": "GOVERNANCE_WRITE", "batch": "existing-native", "status": "stable"},
    "find_evidence": {"rpc_method": "find_evidence", "backend": "rust_native", "op": "READ_ONLY", "batch": "MCP-002", "status": "migrated"},
    "get_freshness_status": {"rpc_method": "get_freshness_status", "backend": "rust_native", "op": "READ_ONLY", "batch": "MCP-003", "status": "migrated"},
    "get_gate_decision": {"rpc_method": "get_gate_decision", "backend": "rust_native", "op": "READ_ONLY", "batch": "MCP-004", "status": "migrated"},
    "get_role_view": {"rpc_method": "role_view.get", "backend": "rust_native", "op": "READ_ONLY", "batch": "MCP-001", "status": "migrated"},
    "submit_verdict": {"rpc_method": "verdict.submit", "backend": "rust_native", "op": "GOVERNANCE_WRITE", "batch": "existing-native", "status": "stable"},
    "task_remediation_create": {"rpc_method": "task.remediation.create", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "existing-native", "status": "stable"},
    "task_step_resolve": {"rpc_method": "task.step.resolve", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "existing-native", "status": "stable"},
    # v62（设计 §4.2）：SOP 节点模型——人工关口裁决与从任意节点重跑
    "task_gate_approve": {"rpc_method": "task.gate_approve", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "existing-native", "status": "stable"},
    "task_gate_reject": {"rpc_method": "task.gate_reject", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "existing-native", "status": "stable"},
    "task_retry_from": {"rpc_method": "task.retry_from", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "existing-native", "status": "stable"},

    # ============ tools_dependency_graph（10） ============
    "build_hard_dependency_edges": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "hard_dep_edges"},
    "detect_dependency_cycle": {"rpc_method": "detect_cycle", "backend": "rust_native", "op": "READ_ONLY", "batch": "MCP-007", "status": "migrated"},
    "get_artifact_freshness": {"rpc_method": "get_artifact_freshness", "backend": "rust_native", "op": "READ_ONLY", "batch": "MCP-005", "status": "migrated"},
    "get_dependency_edges": {"rpc_method": "get_dependency_edges", "backend": "rust_native", "op": "READ_ONLY", "batch": "MCP-009", "status": "migrated"},
    "get_interface_providers": {"rpc_method": "get_interface_providers", "backend": "rust_native", "op": "READ_ONLY", "batch": "MCP-006", "status": "migrated"},
    "import_envelope_dependencies": {"rpc_method": "task.job_submit", "backend": "task_rpc", "op": "PROTECTED_MUTATION", "batch": "T02-job", "status": "migrated", "job_type": "envelope_deps"},
    "publish_interface": {"rpc_method": "admin.publish_interface", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-admin", "status": "migrated"},
    "record_artifact_identity": {"rpc_method": "admin.record_artifact_identity", "backend": "rust_native", "op": "GOVERNANCE_WRITE", "batch": "T02-admin", "status": "migrated"},
    "select_interface_provider": {"rpc_method": "admin.select_interface_provider", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-admin", "status": "migrated"},
    "validate_revision_dependencies": {"rpc_method": "validate_revision_dependencies", "backend": "rust_native", "op": "READ_ONLY", "batch": "MCP-008", "status": "migrated"},

    # ============ tools_identity（7） ============
    "check_action_identity": {"rpc_method": "check_action_identity", "backend": "rust_native", "op": "READ_ONLY", "batch": "MCP-011", "status": "migrated"},
    "check_session_separation": {"rpc_method": "check_session_separation", "backend": "rust_native", "op": "READ_ONLY", "batch": "MCP-012", "status": "migrated"},
    "get_action_identity": {"rpc_method": "get_action_identity", "backend": "rust_native", "op": "READ_ONLY", "batch": "MCP-010", "status": "migrated"},
    "get_attestation_validity": {"rpc_method": "get_attestation_validity", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "list_attestation_revocations": {"rpc_method": "list_attestation_revocations", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "record_action_identity": {"rpc_method": "admin.record_action_identity", "backend": "rust_native", "op": "GOVERNANCE_WRITE", "batch": "T02-admin", "status": "migrated"},
    "register_attestation_revocation": {"rpc_method": "admin.register_attestation_revocation", "backend": "rust_native", "op": "GOVERNANCE_WRITE", "batch": "T02-admin", "status": "migrated"},

    # ============ tools_lease（8） ============
    "assignment_create": {"rpc_method": "admin.assignment_create", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-admin", "status": "migrated"},
    "assignment_revoke": {"rpc_method": "admin.assignment_revoke", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "T02-admin", "status": "migrated"},
    "assignment_show": {"rpc_method": "assignment_show", "backend": "rust_native", "op": "READ_ONLY", "batch": "P0-COMPAT-v3", "status": "migrated"},
    "lease_acquire": {"rpc_method": "lease.acquire", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "existing-native", "status": "stable"},
    "lease_list_events": {"rpc_method": "lease.list_events", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
    "lease_release": {"rpc_method": "lease.release", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "existing-native", "status": "stable"},
    "lease_renew": {"rpc_method": "lease.renew", "backend": "rust_native", "op": "PROTECTED_MUTATION", "batch": "existing-native", "status": "stable"},
    "lease_status": {"rpc_method": "lease.status", "backend": "rust_native", "op": "READ_ONLY", "batch": "existing-native", "status": "stable"},
}

# ---------------------------------------------------------------------------
# 3. 矩阵构建
# ---------------------------------------------------------------------------
BACKENDS = ("rust_native", "task_rpc", "python_compat", "declared_unavailable")
OP_CLASSES = ("READ_ONLY", "PROTECTED_MUTATION", "GOVERNANCE_WRITE")

# ---------------------------------------------------------------------------
# 3b. 实际接线证据提取（current_backend 派生用；与 verify_route_matrix 同源）
# ---------------------------------------------------------------------------
# current_backend 语义（P1 回填，2026-09-22）：
#   与 target_backend（声明目标）不同，current_backend 从**实际接线证据**派生，
#   回答「该工具当前能否被证明已接到声明后端」：
#     - rust_native/task_rpc：rpc_method 出现在 dispatch.rs（match 分支或
#       CONVERGENCE_RPC_METHODS 清单）→ current = target；否则 unknown（断线）。
#     - python_compat：rpc_method 同时在 compat_registry.py RUST_COMPAT_ROUTE
#       与 http_server.rs COMPAT_ROUTE_WHITELIST 中 → python_compat；
#       任一缺失 → unknown（zombie：worker 路由或白名单缺）。
#     - declared_unavailable：原样。
#   unknown = 无法证明已接线，verify_route_matrix 门禁必须失败（防止
#   「声明已迁移但实际没接线」的假绿）。证据源与 verifier 完全一致（本节是
#   唯一实现，verifier 直接 import 本节函数，避免双份拷贝漂移）。
_DISPATCH_PATH = os.path.join(_REPO_ROOT, "rust_ext", "src", "daemon", "dispatch.rs")
_HTTP_SERVER_PATH = os.path.join(_REPO_ROOT, "rust_ext", "src", "daemon", "http_server.rs")
_COMPAT_REGISTRY_PATH = os.path.join(_REPO_ROOT, "server", "compat_registry.py")


def extract_dispatch_methods() -> Set[str]:
    """提取 dispatch.rs match 分支 method 字面量 + CONVERGENCE_RPC_METHODS 清单。"""
    if not os.path.exists(_DISPATCH_PATH):
        return set()
    with open(_DISPATCH_PATH, "r", encoding="utf-8") as fh:
        src = fh.read()
    methods: Set[str] = set()
    for line in src.splitlines():
        m = re.search(r'"([a-zA-Z0-9_.]+)"\s*=>', line)
        if m:
            methods.add(m.group(1))
    m2 = re.search(r"CONVERGENCE_RPC_METHODS: &\[&str\] = &\[(.*?)\];", src, re.S)
    if m2:
        methods.update(re.findall(r'"([a-zA-Z0-9_.]+)"', m2.group(1)))
    return methods


def extract_compat_whitelist() -> Set[str]:
    """提取 http_server.rs COMPAT_ROUTE_WHITELIST 条目（method 名）。"""
    if not os.path.exists(_HTTP_SERVER_PATH):
        return set()
    with open(_HTTP_SERVER_PATH, "r", encoding="utf-8") as fh:
        src = fh.read()
    m = re.search(r"COMPAT_ROUTE_WHITELIST: &\[\(&str, &str\)\] = &\[(.*?)\];", src, re.S)
    if not m:
        return set()
    return set(re.findall(r'\("([a-zA-Z0-9_]+)",\s*"[a-z_]+"\)', m.group(1)))


def extract_python_compat_routes() -> Set[str]:
    """提取 compat_registry.py RUST_COMPAT_ROUTE 键。"""
    if not os.path.exists(_COMPAT_REGISTRY_PATH):
        return set()
    with open(_COMPAT_REGISTRY_PATH, "r", encoding="utf-8") as fh:
        src = fh.read()
    m = re.search(r"RUST_COMPAT_ROUTE: Dict\[str, str\] = \{(.*?)\}", src, re.S)
    if not m:
        return set()
    return set(re.findall(r'"([a-zA-Z0-9_]+)"\s*:', m.group(1)))


def derive_current_backend(
    target_backend: str,
    rpc_method: str,
    dispatch_methods: Optional[Set[str]] = None,
    compat_whitelist: Optional[Set[str]] = None,
    python_compat_routes: Optional[Set[str]] = None,
) -> str:
    """从实际接线证据派生 current_backend（语义见上文 3b 节）。

    传入证据集合时直接使用（避免重复 IO）；缺省时现场提取。
    """
    if target_backend in ("rust_native", "task_rpc"):
        dispatch = dispatch_methods if dispatch_methods is not None else extract_dispatch_methods()
        return target_backend if rpc_method in dispatch else "unknown"
    if target_backend == "python_compat":
        wl = compat_whitelist if compat_whitelist is not None else extract_compat_whitelist()
        py = python_compat_routes if python_compat_routes is not None else extract_python_compat_routes()
        if rpc_method in py and rpc_method in wl:
            return "python_compat"
        return "unknown"
    if target_backend == "declared_unavailable":
        return "declared_unavailable"
    return "unknown"


def build_matrix() -> Dict[str, Any]:
    """构建工具矩阵（工具名集合以实际提取为准，路由元数据以 ROUTE_OVERRIDES 为准，
    current_backend 从实际接线证据派生）。"""
    # 接线证据一次性提取，供 current_backend 派生复用（避免每工具一次 IO）
    dispatch_methods = extract_dispatch_methods()
    compat_whitelist = extract_compat_whitelist()
    python_compat_routes = extract_python_compat_routes()

    tools: List[Dict[str, Any]] = []
    seen: Dict[str, str] = {}
    for module in TOOL_MODULES:
        for name in extract_tool_names(module):
            if name in seen:
                raise SystemExit(f"工具重复注册: {name}（{seen[name]} 与 {module}）")
            seen[name] = module
            override = ROUTE_OVERRIDES.get(name, {})
            rpc_method = override.get("rpc_method", name)
            backend = override.get("backend", "python_compat")
            op_class = override.get("op", "READ_ONLY")
            batch = override.get("batch", "P0-compat")
            status = override.get("status", "transition")
            if backend not in BACKENDS:
                raise SystemExit(f"{name}: 非法 backend {backend!r}")
            if op_class not in OP_CLASSES:
                raise SystemExit(f"{name}: 非法 op_class {op_class!r}")
            current_backend = derive_current_backend(
                backend,
                rpc_method,
                dispatch_methods,
                compat_whitelist,
                python_compat_routes,
            )
            entry: Dict[str, Any] = {
                "name": name,
                "module": module,
                "current_backend": current_backend,
                "target_backend": backend,
                "rpc_method": rpc_method,
                "op_class": op_class,
                "batch": batch,
                "status": status,
            }
            if "job_type" in override:
                entry["job_type"] = override["job_type"]
            tools.append(entry)
    tools.sort(key=lambda t: (t["module"], t["name"]))
    return {
        "schema_version": "1.0",
        "generated_at": __import__("datetime").datetime.now().isoformat(timespec="seconds"),
        "total_tools": len(tools),
        "backends": list(BACKENDS),
        "op_classes": list(OP_CLASSES),
        "tools": tools,
    }


def load_matrix() -> Dict[str, Any]:
    """读取磁盘上的矩阵 JSON（单一真相源）。"""
    with open(_MATRIX_PATH, "r", encoding="utf-8") as fh:
        return json.load(fh)


def save_matrix(matrix: Dict[str, Any]) -> None:
    """写回矩阵 JSON（保持字段顺序与缩进稳定）。"""
    os.makedirs(os.path.dirname(_MATRIX_PATH), exist_ok=True)
    with open(_MATRIX_PATH, "w", encoding="utf-8") as fh:
        json.dump(matrix, fh, ensure_ascii=False, indent=2, sort_keys=False)
        fh.write("\n")


# ---------------------------------------------------------------------------
# 4. 派生输出
# ---------------------------------------------------------------------------

def emit_dispatch_manifest(matrix: Dict[str, Any]) -> str:
    """输出 dispatch.rs match 分支声明清单（method → handler 归属模块）。"""
    lines: List[str] = []
    for t in matrix["tools"]:
        backend = t["target_backend"]
        if backend in ("rust_native", "task_rpc"):
            lines.append(f'{t["rpc_method"]:48s} # {t["module"]}.{t["name"]} [{backend}]')
    return "\n".join(lines)


def emit_registry_rows(matrix: Dict[str, Any]) -> str:
    """输出 capability registry add() 行清单。"""
    lines: List[str] = []
    for t in matrix["tools"]:
        backend = t["target_backend"]
        if backend == "declared_unavailable":
            continue
        scope = "workspace" if t["op_class"] != "READ_ONLY" else "snapshot"
        op = t["op_class"].lower()
        lines.append(
            f'add("{t["rpc_method"]}", "{t["name"]}", "{t["name"]}", '
            f'"{backend}", "available", "{op}", "{scope}", false, "/v1/rpc", '
            f'"fixture-{t["name"]}-ok", "fixture-{t["name"]}-err", "{t["batch"]}", "")'
        )
    return "\n".join(lines)


def emit_compat_whitelist(matrix: Dict[str, Any]) -> str:
    """输出 COMPAT_ROUTE_WHITELIST 条目清单（只含 target_backend=python_compat）。"""
    lines: List[str] = []
    for t in matrix["tools"]:
        if t["target_backend"] == "python_compat":
            lines.append(f'("{t["name"]}", "read_only"),')
    return "\n".join(lines)


def emit_shell_skeleton(matrix: Dict[str, Any]) -> str:
    """输出 Python 薄壳工具函数骨架（name → rpc_method）。"""
    lines: List[str] = []
    for t in matrix["tools"]:
        lines.append(f'# {t["module"]}.{t["name"]} -> {t["rpc_method"]} [{t["target_backend"]}]')
    return "\n".join(lines)


# ---------------------------------------------------------------------------
# 4b. Rust mirror 生成（RP-07 SSOT：route_matrix.rs 条目段由本脚本独占生成）
# ---------------------------------------------------------------------------
_RUST_PATH = os.path.join(_REPO_ROOT, "rust_ext", "src", "daemon", "route_matrix.rs")
_RUST_BEGIN = "// BEGIN GENERATED ROUTE ENTRIES (gen_route_matrix.py --emit-rust; DO NOT EDIT)"
_RUST_END = "// END GENERATED ROUTE ENTRIES"

_BACKEND_RUST = {
    "rust_native": "RustNative",
    "task_rpc": "TaskRpc",
    "python_compat": "PythonCompat",
    "declared_unavailable": "DeclaredUnavailable",
}
_OP_RUST = {
    "READ_ONLY": "ReadOnly",
    "PROTECTED_MUTATION": "ProtectedMutation",
    "GOVERNANCE_WRITE": "GovernanceWrite",
}


def emit_rust_entries(matrix: Dict[str, Any]) -> str:
    """生成 route_matrix.rs 的 TOOL_ROUTES 条目段（不含 marker 行）。

    排序与矩阵 JSON 一致（module, name）；条目格式与 ToolRoute struct 字段
    一致。python_compat 条目的 rpc_method = 工具名（compat 直达路由）。
    """
    lines: List[str] = []
    for t in matrix["tools"]:
        backend = _BACKEND_RUST[t["target_backend"]]
        op = _OP_RUST[t["op_class"]]
        lines.append(
            f'    ToolRoute {{ name: "{t["name"]}", module: "{t["module"]}", '
            f'target_backend: Backend::{backend}, rpc_method: "{t["rpc_method"]}", '
            f'op_class: OpClass::{op}, batch: "{t["batch"]}", status: "{t["status"]}" }},'
        )
    return "\n".join(lines)


def _read_rust_sections() -> Tuple[str, str, str]:
    """读 route_matrix.rs，返回 (header, generated 段, footer)。

    header = 文件头到 BEGIN marker（含）；generated 段 = marker 之间；
    footer = END marker 之后（含）。marker 缺失时报错退出。
    """
    with open(_RUST_PATH, "r", encoding="utf-8") as fh:
        src = fh.read()
    b = src.find(_RUST_BEGIN)
    e = src.find(_RUST_END)
    if b < 0 or e < 0 or e < b:
        raise SystemExit(
            f"{_RUST_PATH} 缺少生成区间 marker（{_RUST_BEGIN} / {_RUST_END}）；"
            f"请先在 TOOL_ROUTES 条目两侧手工插入 marker 后重试"
        )
    header = src[: b + len(_RUST_BEGIN)]
    generated = src[b + len(_RUST_BEGIN) : e]
    footer = src[e:]
    return header, generated, footer


def emit_rust(matrix: Dict[str, Any]) -> str:
    """把生成的条目段写入 route_matrix.rs marker 区间（header/footer 不动）。"""
    header, _, footer = _read_rust_sections()
    body = emit_rust_entries(matrix)
    with open(_RUST_PATH, "w", encoding="utf-8", newline="") as fh:
        fh.write(header + "\n" + body + "\n" + footer)
    return f"已写回 Rust mirror 条目段: {_RUST_PATH}（{matrix['total_tools']} 条目）"


def check_outputs(matrix: Dict[str, Any]) -> int:
    """--check：比较内存生成结果与磁盘产物，不写任何文件。退出码 0/1。"""
    errors: List[str] = []

    disk = load_matrix()
    a = {k: v for k, v in matrix.items() if k != "generated_at"}
    b = {k: v for k, v in disk.items() if k != "generated_at"}
    if a != b:
        # 给出首条差异定位，便于人工排查。
        names_mem = {t["name"] for t in matrix["tools"]}
        names_disk = {t["name"] for t in disk["tools"]}
        if names_mem != names_disk:
            errors.append(
                f"工具名集合漂移: 仅内存={sorted(names_mem - names_disk)} "
                f"仅磁盘={sorted(names_disk - names_mem)}"
            )
        else:
            for tm, td in zip(matrix["tools"], disk["tools"]):
                if tm != td:
                    errors.append(f"条目漂移: {tm.get('name')}: {tm} != {td}")
                    break
            else:
                errors.append("矩阵 JSON 与内存生成不一致（字段级）")

    _, generated, _ = _read_rust_sections()
    expected_rust = "\n" + emit_rust_entries(matrix) + "\n"
    if generated.strip("\n") != expected_rust.strip("\n"):
        mem_names = {t["name"] for t in matrix["tools"]}
        rs_names = set(re.findall(r'ToolRoute \{ name: "(\w+)"', generated))
        if mem_names != rs_names:
            errors.append(
                f"Rust mirror 工具名漂移: 仅内存={sorted(mem_names - rs_names)} "
                f"仅 mirror={sorted(rs_names - mem_names)}"
            )
        else:
            errors.append("Rust mirror 条目段与内存生成不一致（字节级）")

    if errors:
        print("CHECK FAILED:")
        for e in errors:
            print(f"  - {e}")
        return 1
    print(f"CHECK OK: 矩阵 JSON（{matrix['total_tools']} 工具）与 Rust mirror 条目段均与内存生成一致")
    return 0


def emit_report(matrix: Dict[str, Any]) -> str:
    """输出迁移核对报告。"""
    by_backend: Dict[str, int] = {}
    by_current: Dict[str, int] = {}
    by_batch: Dict[str, int] = {}
    by_op: Dict[str, int] = {}
    for t in matrix["tools"]:
        by_backend[t["target_backend"]] = by_backend.get(t["target_backend"], 0) + 1
        cur = t.get("current_backend", "unknown")
        by_current[cur] = by_current.get(cur, 0) + 1
        by_batch[t["batch"]] = by_batch.get(t["batch"], 0) + 1
        by_op[t["op_class"]] = by_op.get(t["op_class"], 0) + 1
    lines = [
        f"工具总数: {matrix['total_tools']}",
        "按 target_backend:",
    ]
    for backend in BACKENDS:
        lines.append(f"  {backend}: {by_backend.get(backend, 0)}")
    lines.append("按 current_backend（实际接线证据派生）:")
    for backend in BACKENDS + ("unknown",):
        if by_current.get(backend, 0):
            lines.append(f"  {backend}: {by_current[backend]}")
    if by_current.get("unknown", 0):
        lines.append("  ⚠️ unknown = 无法证明已接线，verify 门禁会失败")
    lines.append("按 op_class:")
    for op in OP_CLASSES:
        lines.append(f"  {op}: {by_op.get(op, 0)}")
    lines.append("按 batch:")
    for batch, count in sorted(by_batch.items()):
        lines.append(f"  {batch}: {count}")
    return "\n".join(lines)


def main() -> int:
    args = sys.argv[1:]
    if "--emit-json" in args:
        matrix = build_matrix()
        save_matrix(matrix)
        print(f"已写回矩阵: {_MATRIX_PATH}（{matrix['total_tools']} 工具）")
        return 0
    if "--emit-rust" in args:
        matrix = build_matrix()
        print(emit_rust(matrix))
        return 0
    if "--check" in args:
        return check_outputs(build_matrix())
    matrix = load_matrix()
    if "--emit-dispatch" in args:
        print(emit_dispatch_manifest(matrix))
        return 0
    if "--emit-registry" in args:
        print(emit_registry_rows(matrix))
        return 0
    if "--emit-whitelist" in args:
        print(emit_compat_whitelist(matrix))
        return 0
    if "--emit-shell" in args:
        print(emit_shell_skeleton(matrix))
        return 0
    if "--report" in args:
        print(emit_report(matrix))
        return 0
    print(__doc__)
    return 0


if __name__ == "__main__":
    sys.exit(main())
