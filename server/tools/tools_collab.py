"""多 LLM 契约协同（P1，原 [L13]）+ _collab_* 辅助

拆分自 server/mcp_server.py（4859-5137 行区间），由 register(mcp) 注册。

H4B-E（T-1786590214634-9e740cdc-h4b-unsupported-error）：governance/unsupported/error cutover
- dispatch.rs 无 collab RPC 分支（handle_collab_rpc 兜底一律 method_not_found），
  HttpDaemonRpcClient 也无 call_with_autostart。本模块 4 个只读工具
  （get_role_view/find_evidence/get_freshness_status/get_gate_decision）曾因
  HTTP 模式 AttributeError 掉入 `_collab_direct_read(get_db())` 本地直查
  SQLite（违反 fail-closed 契约）；该直查路径与 legacy 模式已随本地模式
  退役（20.6-C2）整体删除，现 4 只读工具统一经 `_route` 走 daemon，
  daemon 不可用即结构化报错，不构造 CodeGraphDB、无 SQLite fallback。

任务 4（MCP/CLI 路由转发与旧路径拒绝）：submit_verdict/append_evidence 写路径
薄壳化——Python 端只做 cw 客户端薄壳，把 legacy MCP 参数适配为 daemon native v1
wire 后经 `verdict.submit` / `evidence.append` RPC 透传（_collab_write_rpc）：
- 所有业务校验/落库全在 Rust daemon（handle_verdict_submit/handle_evidence_append，
  dispatch.handle_collab_rpc 路由），不再 get_db() 本地写；
- legacy→v1 冻结枚举迁移（PRE_VERDICT→blind_first_pass 等），非 v1 值 fail-closed；
- daemon 不可达/降级返回 E_*_DAEMON_UNAVAILABLE，不回退本地 SQLite（
  degraded_mode.GOVERNANCE_WRITE_OPS 语义）。
"""

# [L13] 多 LLM 契约协同——只读 MCP 查询工具面（Req 14.17, D0 任务 3.15）

import json
from typing import Dict

from .._mcp_common import _get_daemon_client, get_db  # noqa: F401 —— re-export facade：测试与 legacy HTTP 路径经本模块访问（lint 第三批曾误删）

from mcp.server.fastmcp import FastMCP

from ...i18n import t

from ..daemon_client import route_rpc as _route
from ..daemon_protocol import DaemonRemoteError


# ---------------------------------------------------------------------------
# Governance 写路径：daemon 权威转发薄壳（任务 4：旧路径拒绝）
# ---------------------------------------------------------------------------
# Python 端只做 cw 客户端薄壳：把 legacy MCP 参数适配为 daemon native v1 wire
# 后逐字段透传，所有业务校验/落库全在 Rust daemon，绝不 get_db() 本地写
# （degraded_mode.GOVERNANCE_WRITE_OPS = fail-closed）。
#
# legacy → v1 冻结枚举迁移（对非 v1 值 fail-closed 拒绝）。
# 权威基准 = daemon 冻结 rule row verdict-normalization/v1
# （rust_ext/src/sqlite_query.rs:368 RULES_PAYLOAD，schema v57 播种）：
#   phase_map   {PRE_VERDICT→blind_first_pass, POST_VERDICT→post_reveal_amendment}
#   overall_map {approved→pass, rejected/needs_changes/request_changes→block,
#                abstain/unclear→UNVERIFIED（gate 投影态，非写枚举）}
# 写枚举（task_collab_verdict.rs:56-65）：phase ∈ {blind_first_pass,
# post_reveal_amendment}、overall ∈ {pass, block}。
_VERDICT_PHASE_V1 = {
    "PRE_VERDICT": "blind_first_pass",
    "POST_VERDICT": "post_reveal_amendment",
}
_VERDICT_OVERALL_V1 = {
    "approved": "pass",
    "rejected": "block",
    "needs_changes": "block",
    "request_changes": "block",
}
# abstain/unclear 按冻结规则归一为 UNVERIFIED——gate 投影态，不是可提交的
# verdict 结论（写枚举只有 pass/block）。工具侧裁定（T-1795922837228-250a8a00
# 决策点）：**本地结构化拒绝**而非映射 block——把「未定」静默伪造成「否决」
# 会篡改评审语义；reviewer 必须显式裁定 pass 或 block 后再提交。
_VERDICT_OVERALL_UNVERIFIABLE = ("abstain", "unclear")


def _normalize_verdict_enum(value: str, mapping: Dict[str, str], field: str) -> str:
    """legacy→v1 冻结枚举归一（fail-closed，T-1795922837228-250a8a00）。

    - 空值原样返回：缺参由 daemon ``required()`` 结构化拒绝，保持既有契约；
    - legacy 拼写（trim 后精确匹配）→ v1（verdict-normalization/v1 冻结映射）；
    - 已是 v1 冻结枚举 → 原样通过；
    - abstain/unclear（归一为 UNVERIFIED）与其余未知值 → 本地抛
      ``DaemonRemoteError``（错误码与 daemon 写路径校验一致），不触达 daemon。
    """
    v = (value or "").strip()
    if not v:
        return value
    if v in mapping:
        return mapping[v]
    if v in mapping.values():
        return v
    if field == "overall" and v in _VERDICT_OVERALL_UNVERIFIABLE:
        raise DaemonRemoteError(
            "E_VERDICT_OVERALL_INVALID",
            t("mcp.messages.collab_verdict_overall_unverifiable", value=repr(v)),
        )
    allowed = sorted(set(mapping) | set(mapping.values()))
    raise DaemonRemoteError(
        f"E_VERDICT_{field.upper()}_INVALID",
        t("mcp.messages.collab_verdict_enum_invalid",
          field=field, value=repr(v), allowed=allowed),
    )
# daemon 不可达时的稳定错误码（per method）。
_WRITE_DAEMON_UNAVAILABLE_CODE = {
    "verdict.submit": "E_VERDICT_DAEMON_UNAVAILABLE",
    "evidence.append": "E_EVIDENCE_DAEMON_UNAVAILABLE",
    "task.remediation.create": "E_REMEDIATION_DAEMON_UNAVAILABLE",
    "task.step.resolve": "E_RESOLUTION_DAEMON_UNAVAILABLE",
}


def register(mcp: FastMCP) -> None:
    @mcp.tool()
    def get_role_view(task_id: str, role: str = "") -> dict:
        """获取指定任务和角色的 Role_View 投影（只读，Req 14.17）

        Role_View 是从 Envelope 生成的角色最小投影，包含角色履责所需字段。
        P1 阶段产品化后通过 daemon 的 role_view.get RPC 方法获取。

        Args:
            task_id: 任务 ID
            role: 角色名称（planner/implementer/reviewer/verifier）；
                  为空时返回调用方默认角色投影

        Returns:
            P1 启用后：Role_View dict（含 view_type/view_version/Contract_Hash 等）
            P1 未启用时：{"status": "planned", "stage": "P1", ...}
        """
        return _route('get_role_view', {"task_id": task_id, "role": role}, 'READ_ONLY')

    @mcp.tool()
    def find_evidence(task_id: str = "", contract_id: str = "",
                      verifier: str = "", limit: int = 50) -> dict:
        """查询 Evidence 记录（只读，Req 14.17）

        Evidence 是 verifier 针对指定契约和代码快照产生的不可变事实记录。
        P1 阶段产品化后通过 daemon 的 evidence.query RPC 方法查询。

        Args:
            task_id: 按任务 ID 过滤（可选）
            contract_id: 按契约 ID 过滤（可选）
            verifier: 按 verifier 名称过滤（可选）
            limit: 返回数量限制（默认 50）

        Returns:
            P1 启用后：{"items": [...], "count": N}
            P1 未启用时：{"status": "planned", "stage": "P1", ...}
        """
        return _route('find_evidence', {"task_id": task_id, "contract_id": contract_id, "verifier": verifier, "limit": limit}, 'READ_ONLY')

    @mcp.tool()
    def get_freshness_status(evidence_id: str = "",
                             task_id: str = "") -> dict:
        """查询 Evidence 的 Freshness_Status（只读，Req 14.17）

        Freshness_Status 是查询时刻派生值（fresh/stale/invalid/superseded/
        historical_unbound），**不构成 gate 结论**——gate 结论只由 CLI 写路径
        在串行化点产生并记录（设计 §13.5 约束）。

        P1 阶段产品化后通过 daemon 的 freshness.status RPC 方法查询。

        Args:
            evidence_id: 指定 Evidence ID 查询其新鲜度（可选）
            task_id: 指定任务 ID 查询关联 Evidence 的新鲜度（可选）

        Returns:
            P1 启用后：{"items": [{"evidence_id": ..., "status": ...}]}
            P1 未启用时：{"status": "planned", "stage": "P1", ...}
        """
        return _route('get_freshness_status', {"evidence_id": evidence_id, "task_id": task_id}, 'READ_ONLY')

    @mcp.tool()
    def get_gate_decision(task_id: str = "", gate_id: str = "",
                          limit: int = 20) -> dict:
        """查询 gate decision 历史记录（只读，Req 14.17）

        gate decision 是 Evidence_Gate 依据 Current_Envelope、Gate_Snapshot、
        Evidence 和 verdict 做出的状态转换判定。本工具只读取历史判定，
        不触发新的 gate 评估。

        P1 阶段产品化后通过 daemon 的 gate.decision.query RPC 方法查询。

        Args:
            task_id: 按任务 ID 过滤（可选）
            gate_id: 按 gate 会话 ID 过滤（可选）
            limit: 返回数量限制（默认 20）

        Returns:
            P1 启用后：{"items": [...], "count": N}
            P1 未启用时：{"status": "planned", "stage": "P1", ...}
        """
        return _route('get_gate_decision', {"task_id": task_id, "gate_id": gate_id, "limit": limit}, 'READ_ONLY')

    @mcp.tool()
    def submit_verdict(task_id: str, step_id: str,
                       contract_id: str, contract_revision: int,
                       contract_hash: str,
                       role_contract_id: str, role_contract_revision: int,
                       role_contract_hash: str,
                       phase: str = "PRE_VERDICT", overall: str = "",
                       clause_results: str = "", findings: str = "",
                       reviewer_identity: str = "",
                       view_manifest_hash: str = "",
                       snapshot_id: str = "", attestation: str = "",
                       amendment_ref: str = "", verdict_id: str = "",
                       lease_token: str = "",
                       fencing_counter: int = 0,
                       identity_role: str = "reviewer",
                       identity_agent_id: str = "",
                       identity_agent_instance_id: str = "",
                       identity_session_id: str = "",
                       identity_model_id: str = "",
                       request_id: str = "") -> dict:
        """提交 Reviewer Verdict（写路径，P1，daemon 权威）

        薄壳转发：把 legacy MCP 枚举适配为 daemon native v1 wire 后经
        ``verdict.submit`` RPC 透传（业务校验/落库全在 Rust daemon，不回退
        本地 SQLite）。不可以执行时 fail-closed 返回结构化错误。

        Args:
            task_id: 关联任务 ID
            step_id: 被审步骤 ID（daemon 校验 step current binding）
            contract_id: Task Contract ID
            contract_revision: Task Contract revision（正整数）
            contract_hash: Task Contract hash
            role_contract_id: Role Contract revision id（role_contract_revision_id）
            role_contract_revision: Role Contract revision（正整数）
            role_contract_hash: Role Contract hash
            phase: Verdict 阶段。legacy PRE_VERDICT/POST_VERDICT 自动映射为 v1
                   blind_first_pass/post_reveal_amendment（verdict-normalization/v1
                   冻结基准，模块头 ``_VERDICT_PHASE_V1``）；已是 v1 值原样通过；
                   未知值 fail-closed（E_VERDICT_PHASE_INVALID，不触达 daemon）
            overall: 总体结论。legacy approved→pass、rejected/needs_changes/
                     request_changes→block 自动映射；已是 v1 pass/block 原样通过；
                     abstain/unclear 按冻结规则归一为 UNVERIFIED（gate 投影态、
                     非写枚举），工具侧拒绝（E_VERDICT_OVERALL_INVALID）并要求
                     reviewer 显式裁定，不代为映射 block；未知值 fail-closed
            clause_results: 条款级评审结果 JSON 字符串（可选）
            findings: 发现列表 JSON 字符串（可选）
            reviewer_identity: 评审者身份说明（legacy 兼容，透传仅供参考）
            view_manifest_hash: 盲视 manifest hash（可选）
            snapshot_id: 绑定的 workspace snapshot id（可选）
            attestation: 评审者声明
            amendment_ref: post_reveal_amendment 时引用的 sealed verdict_id
            verdict_id: 兼容保留字段（native 由 daemon 确定性生成）
            lease_token: daemon reviewer lease raw token（受保护写必填，P4）
            fencing_counter: 当前 fencing counter（受保护写必填）
            identity_role: 授权身份 role（reviewer/independent_reviewer）
            identity_agent_id: 授权身份 agent_id（必填）
            identity_agent_instance_id: 授权身份 agent_instance_id（独立 Reviewer 必填）
            identity_session_id: 授权身份 session_id（必填）
            identity_model_id: 授权身份 model_id（必填）
            request_id: 幂等 request_id（可选，缺省 daemon client 生成 uuid）

        Returns:
            {"success": True, "verdict_id": ..., "event_id": ...}
            或 {"success": False, "error": {code, message}}
        """
        def _json_array(value: str, field: str) -> list:
            if value is None or value == "":
                return []
            if isinstance(value, list):
                return value
            try:
                parsed = json.loads(value)
            except (TypeError, json.JSONDecodeError) as exc:
                raise ValueError(
                    t("mcp.messages.collab_json_array_required", field=field)
                ) from exc
            if not isinstance(parsed, list):
                raise ValueError(
                    t("mcp.messages.collab_json_array_required", field=field))
            return parsed

        # daemon parse_action_identity 只接受结构化 identity；保留 MCP 的
        # 扁平参数作为兼容输入，但在 wire 上统一组装完整 provenance。
        identity = {
            "agent_id": identity_agent_id,
            "agent_instance_id": identity_agent_instance_id,
            "session_id": identity_session_id,
            "model_id": identity_model_id,
            "role": identity_role,
        }
        # legacy→v1 冻结枚举归一（docstring 承诺的实现；权威基准
        # verdict-normalization/v1，见模块头 _VERDICT_*_V1 注释）。
        # 空值原样透传（缺参由 daemon required() 结构化拒绝）。
        phase_v1 = _normalize_verdict_enum(phase, _VERDICT_PHASE_V1, "phase")
        overall_v1 = _normalize_verdict_enum(overall, _VERDICT_OVERALL_V1, "overall")
        return _route('verdict.submit', {"task_id": task_id, "step_id": step_id, "contract_id": contract_id, "contract_revision": contract_revision, "contract_hash": contract_hash, "role_contract_id": role_contract_id, "role_contract_revision": role_contract_revision, "role_contract_hash": role_contract_hash, "phase": phase_v1, "overall": overall_v1, "clause_results": _json_array(clause_results, "clause_results"), "findings": _json_array(findings, "findings"), "reviewer_identity": reviewer_identity, "view_manifest_hash": view_manifest_hash, "snapshot_id": snapshot_id, "attestation": attestation, "amendment_ref": amendment_ref, "verdict_id": verdict_id, "lease_token": lease_token, "fencing_counter": fencing_counter, "identity": identity, "request_id": request_id}, 'GOVERNANCE_WRITE')

    @mcp.tool()
    def append_evidence(task_id: str, step_id: str,
                        evidence_id: str, evidence_type: str,
                        manifest_path: str,
                        contract_id: str = "", contract_revision: int = 0,
                        contract_hash: str = "",
                        snapshot_id: str = "",
                        verifier_name: str = "", verifier_version: str = "",
                        verifier_config_hash: str = "",
                        producer_identity: str = "",
                        payload: str = "", payload_hash: str = "",
                        test_run_id: str = "",
                        lease_token: str = "",
                        fencing_counter: int = 0,
                        identity_role: str = "implementer",
                        identity_agent_id: str = "",
                        identity_agent_instance_id: str = "",
                        identity_session_id: str = "",
                        identity_model_id: str = "",
                        request_id: str = "") -> dict:
        """追加一条不可变 Evidence 记录（写路径，P1，daemon 权威）

        薄壳转发：把 MCP 参数适配为 daemon native v1 wire 后经
        ``evidence.append`` RPC 透传（业务校验/落库全在 Rust daemon，不回退
        本地 SQLite）。不可以执行时 fail-closed 返回结构化错误。

        Args:
            task_id: 关联任务 ID
            step_id: 关联 step ID（daemon 校验属于 task）
            evidence_id: Evidence ID（必填，唯一约束由 daemon 强制）
            evidence_type: Evidence 类型（test_run/static_check/diff_manifest/
                           symbol_change/reviewer_verdict）
            manifest_path: 证据 manifest 相对路径，必须以 docs/evidence/ 开头
                           （daemon 校验 E_EVIDENCE_MANIFEST_PATH_INVALID）
            contract_id: Task Contract ID（legacy 兼容，透传）
            contract_revision: Task Contract revision（legacy 兼容，透传）
            contract_hash: Task Contract hash（legacy 兼容，透传）
            snapshot_id: 绑定的 workspace snapshot id（→ daemon workspace_snapshot_id）
            verifier_name: Verifier 名称
            verifier_version: Verifier 版本
            verifier_config_hash: Verifier 配置摘要
            producer_identity: 生产者身份说明（legacy 兼容，仅供参考）
            payload: Evidence payload JSON 字符串（→ daemon evidence_json）
            payload_hash: payload 摘要（可选，为空时按 payload 文本派生 sha256）
            test_run_id: 关联测试运行 ID（legacy 兼容，仅供参考）
            lease_token: daemon lease raw token（受保护写必填，P4）
            fencing_counter: 当前 fencing counter（受保护写必填）
            identity_role: 授权身份 role（默认 implementer）
            identity_agent_id: 授权身份 agent_id（必填）
            identity_agent_instance_id: 授权身份 agent_instance_id（可选）
            identity_session_id: 授权身份 session_id（必填）
            identity_model_id: 授权身份 model_id（必填）
            request_id: 幂等 request_id（可选，缺省 daemon client 生成 uuid）

        Returns:
            {"success": True, "evidence_id": ..., "event_id": ...}
            或 {"success": False, "error": {code, message}}
        """
        # daemon parse_action_identity 只接受结构化 identity；保留 MCP 的
        # 扁平参数作为兼容输入，但在 wire 上统一组装完整 provenance。
        identity = {
            "agent_id": identity_agent_id,
            "agent_instance_id": identity_agent_instance_id,
            "session_id": identity_session_id,
            "model_id": identity_model_id,
            "role": identity_role,
        }
        return _route('evidence.append', {"task_id": task_id, "step_id": step_id, "evidence_id": evidence_id, "evidence_type": evidence_type, "manifest_path": manifest_path, "contract_id": contract_id, "contract_revision": contract_revision, "contract_hash": contract_hash, "snapshot_id": snapshot_id, "verifier_name": verifier_name, "verifier_version": verifier_version, "verifier_config_hash": verifier_config_hash, "producer_identity": producer_identity, "payload": payload, "payload_hash": payload_hash, "test_run_id": test_run_id, "lease_token": lease_token, "fencing_counter": fencing_counter, "identity": identity, "request_id": request_id}, 'GOVERNANCE_WRITE')

    @mcp.tool()
    def task_remediation_create(
        task_id: str,
        source_step_id: str,
        request_id: str,
        lease_token: str,
        fencing_counter: int,
        source_outcome: str = "failed_step",
        source_verdict_id: str = "",
        source_findings: str = "",
        identity_role: str = "implementer",
        identity_agent_id: str = "",
        identity_agent_instance_id: str = "",
        identity_session_id: str = "",
        identity_model_id: str = "",
    ) -> dict:
        """为历史 failed/reviewer_blocked 步骤创建带 provenance 的 fix_defect 步骤（写路径，daemon 权威）

        薄壳转发：把 MCP 参数适配为 daemon native v1 wire 后经
        ``task.remediation.create`` RPC 透传（业务校验/落库全在 Rust daemon，
        不回退本地 SQLite）。不可以执行时 fail-closed 返回结构化错误。

        Args:
            task_id: 目标任务 ID（source_step_id 必须属于该任务）
            source_step_id: 被 remediation 的源步骤 ID（failed_step 场景即
                            failed 步骤；别名 failed_step_id 亦可，daemon 兼容）
            source_outcome: 源结局枚举：failed_step（默认）| reviewer_blocked |
                            adjudicator_returned
            source_verdict_id: reviewer_blocked/adjudicator_returned 时必填的
                               source verdict id（failed_step 场景必须留空）
            source_findings: reviewer_blocked/adjudicator_returned 时必填的
                             source findings JSON 字符串（failed_step 场景留空）
            request_id: 幂等 request_id（daemon 端去重/重放，必填）
            lease_token: daemon implementer lease raw token（受保护写必填）
            fencing_counter: 当前 fencing counter（受保护写必填）
            identity_role: 授权身份 role（默认 implementer）
            identity_agent_id: 授权身份 agent_id（必填）
            identity_agent_instance_id: 授权身份 agent_instance_id（可选）
            identity_session_id: 授权身份 session_id（必填）
            identity_model_id: 授权身份 model_id（必填）

        Returns:
            {"success": True, "remediation_step_id": ..., "source_step_id": ...,
             "request_id": ..., "replayed": ...}
            或 {"success": False, "error": {code, message}}
        """
        # daemon parse_action_identity 只接受结构化 identity；保留 MCP 的
        # 扁平参数作为兼容输入，但在 wire 上统一组装完整 provenance。
        identity = {
            "agent_id": identity_agent_id,
            "agent_instance_id": identity_agent_instance_id,
            "session_id": identity_session_id,
            "model_id": identity_model_id,
            "role": identity_role,
        }
        return _route('task.remediation.create', {"task_id": task_id, "source_step_id": source_step_id, "request_id": request_id, "lease_token": lease_token, "fencing_counter": fencing_counter, "source_outcome": source_outcome, "source_verdict_id": source_verdict_id, "source_findings": source_findings, "identity": identity}, 'PROTECTED_MUTATION')

    @mcp.tool()
    def task_step_resolve(
        task_id: str,
        failed_step_id: str,
        remediation_step_id: str,
        request_id: str,
        evidence_path: str,
        evidence_hash: str,
        lease_token: str,
        fencing_counter: int,
        identity_role: str = "implementer",
        identity_agent_id: str = "",
        identity_agent_instance_id: str = "",
        identity_session_id: str = "",
        identity_model_id: str = "",
    ) -> dict:
        """将已 done 的 fix_defect 绑定到不可变 failed 步骤的 resolution event（写路径，daemon 权威）

        薄壳转发：把 MCP 参数适配为 daemon native v1 wire 后经
        ``task.step.resolve`` RPC 透传（业务校验/落库全在 Rust daemon，
        不回退本地 SQLite）。不修改 failed 步骤本身，只追加
        ``step_resolved`` 事件并推进任务状态。

        Args:
            task_id: 目标任务 ID（failed_step_id 与 remediation_step_id 必须属于该任务）
            failed_step_id: 被解析的 failed 步骤 ID（daemon 校验仍为 failed）
            remediation_step_id: 已 done 且 provenance 指向 failed_step_id 的
                                 fix_defect 步骤 ID
            request_id: 幂等 request_id（daemon 端去重/重放，必填）
            evidence_path: 证据 manifest 相对路径（必填，非空）
            evidence_hash: 证据 sha256 摘要（必填，非空）
            lease_token: daemon implementer lease raw token（受保护写必填）
            fencing_counter: 当前 fencing counter（受保护写必填）
            identity_role: 授权身份 role（默认 implementer）
            identity_agent_id: 授权身份 agent_id（必填）
            identity_agent_instance_id: 授权身份 agent_instance_id（可选）
            identity_session_id: 授权身份 session_id（必填）
            identity_model_id: 授权身份 model_id（必填）

        Returns:
            {"success": True, "resolution_event_id": ..., "status": ...,
             "request_id": ..., "replayed": ...}
            或 {"success": False, "error": {code, message}}
        """
        # daemon parse_action_identity 只接受结构化 identity；保留 MCP 的
        # 扁平参数作为兼容输入，但在 wire 上统一组装完整 provenance。
        identity = {
            "agent_id": identity_agent_id,
            "agent_instance_id": identity_agent_instance_id,
            "session_id": identity_session_id,
            "model_id": identity_model_id,
            "role": identity_role,
        }
        return _route('task.step.resolve', {"task_id": task_id, "failed_step_id": failed_step_id, "remediation_step_id": remediation_step_id, "request_id": request_id, "evidence_path": evidence_path, "evidence_hash": evidence_hash, "lease_token": lease_token, "fencing_counter": fencing_counter, "identity": identity}, 'PROTECTED_MUTATION')



