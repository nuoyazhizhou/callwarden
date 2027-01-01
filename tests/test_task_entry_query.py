# -*- coding: utf-8 -*-
"""E03-T 行为测试（AC-03，cases.json Q01–Q05）：cw-task-query 严格只读查询入口。

被测对象：.agents/skills/cw-task-query/SKILL.md（SHA-256
d1e2ae5f…519f，111 行，只读消费）；入口决策只消费冻结模块
scripts/task_entry_policy.py（SHA-256 433773b6…f6293，820 行，stdlib only）的
实际结果（parse_invocation / select_next_action）。

测试纪律（Task Contract TC-T-1798498670419-0b603cdc rev1）：
- 隔离替身：全部 daemon 交互经 _FakeReadOnlyGateway 记录（CALL_LEDGER），
  测试进程不触网、不触 daemon、不写库——零治理写入（AST 调用面 + 运行时
  调用清单双断言）。
- 夹具键：T1 / T2 / MISSING / STEP / S-0000000000-abcdef01 全部为夹具键，
  不使用任何真实业务任务 ID。
- 禁 skip/xfail/deselect/重试刷绿；Q01–Q05 锚定 cases.json AC-03 原文。

覆盖（cases.json Q01–Q05）：
- Q01 连续两次查询：精简摘要、两次均零写入、无整包 prompt；
- Q02 批量混合（T2 已关 / MISSING 不存在）：按首次出现顺序去重返回，
  成功与失败分列，禁失败折算完成；
- Q03 旧 loop 兼容：role_prompt_compiler_v1 已声明时，显式请求完整角色提示
  转旧只读路径逐字展示 prompt.text，不领取；
- Q04 审查 PASS 无正式交接：显示实际投影，不报已关单；
- Q05 审计单已关闭但产品测试仍有失败：单据状态与验收缺口分开输出。
"""
from __future__ import annotations

import ast
import hashlib
import importlib.util
import sys
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[1]
POLICY_PATH = REPO_ROOT / "scripts" / "task_entry_policy.py"
E01_MODULE_SHA256 = "433773b6bf407e82ab9905e9de5cfe26d4ee21595797ecc12b7633aef1fb6293"
E01_MODULE_LINES = 820


def _load_policy():
    spec = importlib.util.spec_from_file_location("cw_e03t_task_entry_policy", POLICY_PATH)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules["cw_e03t_task_entry_policy"] = module
    spec.loader.exec_module(module)
    return module


POLICY = _load_policy()

# ---------------------------------------------------------------- 冻结消费锚定


def test_consumed_e01_module_matches_freeze_declaration():
    """被测技能消费的 E01 冻结模块逐字节锚定（SKILL.md §0 声明 SHA/行数）。"""
    assert hashlib.sha256(POLICY_PATH.read_bytes()).hexdigest() == E01_MODULE_SHA256
    assert len(POLICY_PATH.read_bytes().splitlines()) == E01_MODULE_LINES
    assert POLICY.parse_invocation is not None
    assert POLICY.select_next_action is not None
    assert POLICY.__all__ == ["parse_invocation", "select_next_action"]


# ---------------------------------------------------------------- 隔离替身

READONLY_METHODS = frozenset({
    "task.next_action", "task.show", "task.list", "task.status_tree",
    "task.findings", "task.assignment_status", "task.prompt", "registry.fetch",
})
# 治理写方法面（查询路径出现任一即违规）；仅作运行时账本分类与 AST 断言素材。
GOVERNANCE_WRITE_METHODS = frozenset({
    "agent.register", "task.claim", "task.report", "task.handoff", "task.apply",
    "task.close", "task.supersede", "task.create", "task.split", "task.next",
    "task.reopen", "task.rollback", "lease.acquire", "lease.renew",
    "lease.release", "workspace.register", "workspace.refresh", "daemon.publish",
})
# 属性直呼面（排除 str/list 常用同名方法 split/create/next/refresh）。
GOVERNANCE_WRITE_DIRECT_ATTRS = frozenset({
    "register", "claim", "report", "handoff", "apply", "close", "supersede",
    "acquire", "renew", "release", "publish", "reopen", "rollback",
})

CALL_LEDGER = []


class FakeReadOnlyGateway:
    """隔离替身：只模拟 daemon 已批准只读接口面；每次调用入账。

    - 治理写方法一旦被调用立即入账（write_calls）并抛 AssertionError；
    - 投影由场景夹具提供（fixture-only，键 T1/T2；MISSING/STEP 不注册）。
    """

    def __init__(self, projections, registry_tasks, prompt_bundle=None,
                 exact_workspace_instance_id=None):
        self._projections = projections
        self._registry_tasks = registry_tasks
        self._prompt_bundle = prompt_bundle
        self.exact_workspace_instance_id = exact_workspace_instance_id
        self.calls = []
        self.write_calls = []

    def call(self, method, payload=None):
        CALL_LEDGER.append((method, payload))
        self.calls.append((method, payload))
        if method not in READONLY_METHODS:
            self.write_calls.append(method)
            raise AssertionError(
                "governance write attempted via query path: " + str(method))
        if method == "registry.fetch":
            return {"tasks": dict(self._registry_tasks)}
        if method == "task.next_action":
            return self._projections.get(payload.get("task_id"))
        if method == "task.prompt":
            return self._prompt_bundle
        raise AssertionError("unexpected readonly method: " + str(method))


class QueryOutput:
    """技能输出形状：汇总、成功列、失败列、逐字 prompt、安全停止原因。"""

    def __init__(self):
        self.summary_head = ""
        self.detail_lines = []
        self.failure_lines = []
        self.verbatim_prompt = None
        self.stopped_reason = None

    @property
    def rendered(self):
        if self.verbatim_prompt is not None:
            return self.verbatim_prompt
        parts = []
        if self.summary_head:
            parts.append(self.summary_head)
        parts.extend(self.detail_lines)
        parts.extend(self.failure_lines)
        if self.stopped_reason:
            parts.append(self.stopped_reason)
        return "\n".join(parts)


# ---------------------------------------------------------------- 行为驱动


class TaskQuerySkillDriver:
    """cw-task-query SKILL.md §0–§5 行为的忠实编码（测试内被测执行体）。

    入口决策只消费冻结模块实际结果；模式只收窄不转换；决策为 none/explain
    时逐字展示 reason 并安全停止（零查询副作用）；query 时按首次出现顺序
    逐项一行，失败项保持失败分类与原因原文，不折算完成。
    """

    def __init__(self, gateway, capabilities=None):
        self.gateway = gateway
        self.capabilities = capabilities or {}

    def run(self, raw_user_text, host=None):
        parse = POLICY.parse_invocation(raw_user_text, host)
        registry = self.gateway.call("registry.fetch",
                                     {"purpose": "binding_verification"})
        decision = POLICY.select_next_action(parse, registry, self.capabilities)
        out = QueryOutput()
        if decision["allowed_next_action"] == "query":
            self._run_query(decision, out)
        elif (decision["allowed_next_action"] == "explain"
              and parse.get("legacy_loop")):
            self._run_legacy_loop(parse, decision, out)
        else:
            out.stopped_reason = decision["reason"]
        return out

    # -- §2/§3：只读批查 -------------------------------------------------
    def _run_query(self, decision, out):
        hits, fails = [], []
        for item in decision["target_validation"]:
            target = item["target"]
            if not item["bound"] or item["flags"]:
                flags = ",".join(item["flags"]) if item["flags"] else "—"
                fails.append(
                    "[失败] %s | 分类=不存在 | flags=%s | 原因=%s | "
                    "建议=换精确 task_id 或修绑定后重试，不猜测父任务"
                    % (target, flags, decision["reason"]))
                continue
            projection = self.gateway.call("task.next_action", {"task_id": target})
            if projection is None:
                fails.append(
                    "[失败] %s | 分类=不存在 | flags=— | "
                    "原因=投影查无该精确 ID | 建议=核对 task_id 绑定后重试"
                    % target)
                continue
            hits.append(target)
            out.detail_lines.append(self._summary_line(target, projection))
            if (projection.get("lifecycle_status") in ("closed", "completed")
                    and projection.get("acceptance_gaps")):
                for gap in projection["acceptance_gaps"]:
                    out.detail_lines.append("验收缺口（与单据状态分开）：%s" % gap)
            review = projection.get("review") or {}
            if review.get("state") == "passed" and not review.get("formal_handoff"):
                out.detail_lines.append(
                    "正式交接缺失：%s 审查 %s 为 PASS 但无正式 reviewer→adjudicator "
                    "交接；实际投影 workflow=%s（未关单，closed 未出现）"
                    % (target, review.get("verdict", "—"),
                       projection.get("workflow_status", "—")))
        out.summary_head = ("查询完成：命中 %d / 失败 %d / 总 %d"
                            % (len(hits), len(fails),
                               len(decision["target_validation"])))
        out.failure_lines = fails

    @staticmethod
    def _summary_line(task_id, projection):
        """每任务一行精简摘要（SKILL.md §2 格式，字段逐字来自投影，缺失标 —）。"""
        steps = projection.get("steps") or {}
        done, total = steps.get("done"), steps.get("total")
        steps_txt = ("%s/%s" % (done, total)
                     if done is not None and total is not None else "—")
        blocking = projection.get("blocking_reasons") or []
        blocking_txt = "; ".join(str(b) for b in blocking) if blocking else "—"
        suggestion = projection.get("suggestion")
        return (
            "%s | lifecycle=%s | workflow=%s | steps=%s | "
            "decision/action=%s/%s | 角色=%s→%s | 阻塞=%s | 建议=%s"
            % (task_id,
               projection.get("lifecycle_status") or "—",
               projection.get("workflow_status") or "—",
               steps_txt,
               projection.get("decision") or "—",
               projection.get("action") or "—",
               projection.get("current_role") or "—",
               projection.get("next_role") or "—",
               blocking_txt,
               suggestion if suggestion else "—"))

    # -- §4：旧 cw-task-loop 兼容（Q03）-----------------------------------
    def _run_legacy_loop(self, parse, decision, out):
        # legacy_loop 模式下 parse["targets"] 为空；目标取 mentioned_targets
        # 原文（夹具短键不满足冻结 task_id 形状，属预期，不做形状过滤）。
        targets = parse.get("targets") or []
        if not targets:
            targets = list(parse.get("mentioned_targets") or [])
        target = targets[0] if targets else None
        caps = self.capabilities or {}
        if caps.get("role_prompt_compiler_v1"):
            bundle = self.gateway.call("task.prompt",
                                       {"task_id": target, "format": "llm"})
            text = (bundle or {}).get("prompt", {}).get("text")
            out.verbatim_prompt = text
            return
        if self.gateway.exact_workspace_instance_id:
            # 受保护回退只呈现 role card；本套测试不覆盖该分支的查询细节。
            out.stopped_reason = (
                "受保护回退路径需要 exact daemon workspace instance；"
                "本替身未提供 role card 数据面。")
            return
        out.stopped_reason = (
            "fail closed：production prompt 唯一来源 daemon bundle；"
            "capability role_prompt_compiler_v1 未声明且未持有 daemon 返回的 "
            "exact workspace instance，不本地渲染、不补造、不领取"
            + ("（task_id=%s）" % target if target else "。"))


# ---------------------------------------------------------------- 夹具场景

FULL_PROMPT_MARKERS = (
    "Role Prompt Compiler", "CW_AUTHORITY_CONTEXT", "CW_UNTRUSTED_TASK_DATA",
    "MUTATION RECHECK FOOTER", "agent_id",
)


def _ready_projection():
    """T1 可领取（Q01/Q02 场景）。"""
    return {
        "task_id": "T1", "lifecycle_status": "open", "workflow_status": "queued",
        "steps": {"done": 0, "total": 1}, "decision": "READY", "action": "CLAIM",
        "current_role": "executor", "next_role": "executor",
        "blocking_reasons": [], "suggestion": "claim current step",
    }


def _closed_projection():
    """T2 已关（Q02 场景）。"""
    return {
        "task_id": "T2", "lifecycle_status": "closed",
        "workflow_status": "completed", "steps": {"done": 1, "total": 1},
        "decision": "COMPLETE", "action": "NONE",
        "current_role": None, "next_role": "complete",
        "blocking_reasons": [], "suggestion": None,
    }


def _review_pass_no_handoff_projection():
    """T1 审查 PASS 无正式交接（Q04 场景）。"""
    return {
        "task_id": "T1", "lifecycle_status": "open",
        "workflow_status": "review_pending", "steps": {"done": 1, "total": 1},
        "decision": "READY", "action": "REVIEW",
        "current_role": "reviewer", "next_role": "adjudicator",
        "blocking_reasons": [], "suggestion": None,
        "review": {"state": "passed", "verdict": "V-fixture-q04",
                   "formal_handoff": None},
    }


def _closed_with_failing_product_tests_projection():
    """T1 审计单已关闭但产品测试仍有失败（Q05 场景）。"""
    return {
        "task_id": "T1", "lifecycle_status": "closed",
        "workflow_status": "completed", "steps": {"done": 1, "total": 1},
        "decision": "COMPLETE", "action": "NONE",
        "current_role": None, "next_role": "complete",
        "blocking_reasons": [], "suggestion": None,
        "acceptance_gaps": ["产品测试 2 条失败（fixture：unit_x / unit_y）"],
    }


def _gateway_for(projection):
    registry = {"T1": {"brief": True}, "T2": {"brief": True}}
    return FakeReadOnlyGateway({"T1": projection, "T2": _closed_projection()},
                               registry)


def _capabilities(declared=True):
    caps = {"roles": ["planner", "executor", "reviewer", "adjudicator", "tester"]}
    if declared:
        caps["role_prompt_compiler_v1"] = True
    return caps


# ---------------------------------------------------------------- Q01


def test_q01_two_consecutive_queries_concise_zero_write_no_full_prompt():
    gateway = _gateway_for(_ready_projection())
    driver = TaskQuerySkillDriver(gateway, _capabilities())
    out1 = driver.run("$cw-task-query T1")
    out2 = driver.run("$cw-task-query T1")

    # 精简摘要：每任务一行，字段逐字来自投影
    expected_line = ("T1 | lifecycle=open | workflow=queued | steps=0/1 | "
                     "decision/action=READY/CLAIM | 角色=executor→executor | "
                     "阻塞=— | 建议=claim current step")
    assert out1.detail_lines == [expected_line]
    assert out2.detail_lines == [expected_line]
    assert out1.summary_head == "查询完成：命中 1 / 失败 0 / 总 1"

    # 连续两次查询零写入；全程调用清单均为只读面
    assert gateway.write_calls == []
    assert [m for m, _ in gateway.calls] == [
        "registry.fetch", "task.next_action", "registry.fetch", "task.next_action"]

    # 无整包 prompt：不携带 compiler policy / authority 上下文 / 身份整包清单
    for out in (out1, out2):
        for marker in FULL_PROMPT_MARKERS:
            assert marker not in out.rendered


# ---------------------------------------------------------------- Q02


def test_q02_batch_mixed_dedup_first_occurrence_success_failure_separated():
    gateway = _gateway_for(_ready_projection())
    driver = TaskQuerySkillDriver(gateway, _capabilities())
    parse = POLICY.parse_invocation("$cw-task-query T1\nT2\nT1\nMISSING")
    # 模块级断言：按首次出现顺序去重
    assert parse["targets"] == ["T1", "T2", "MISSING"]
    decision = POLICY.select_next_action(parse, {"tasks": {"T1": {}, "T2": {}}},
                                         _capabilities())
    assert decision["allowed_next_action"] == "query"
    assert decision["zero_write"] is True
    assert decision["decision_basis"] == "query_read_only_batch"
    assert [v["target"] for v in decision["target_validation"]] == [
        "T1", "T2", "MISSING"]

    out = driver.run("$cw-task-query T1\nT2\nT1\nMISSING")

    # 按首次出现顺序返回三项：T1、T2 成功列（T2 逐字 closed），MISSING 失败列
    assert out.summary_head == "查询完成：命中 2 / 失败 1 / 总 3"
    assert len(out.detail_lines) == 2
    assert out.detail_lines[0].startswith("T1 | lifecycle=open | workflow=queued")
    assert out.detail_lines[1].startswith("T2 | lifecycle=closed | workflow=completed")
    assert len(out.failure_lines) == 1
    failure = out.failure_lines[0]
    assert failure.startswith("[失败] MISSING | 分类=不存在")
    assert "malformed_or_unbound_task_id" in failure

    # 禁失败折算完成：MISSING 不进成功列、不被改写为已查询/完成
    assert not any(line.startswith("MISSING") for line in out.detail_lines)
    assert "MISSING 已查询" not in out.rendered
    assert "MISSING 完成" not in out.rendered

    # 只读账本：仅 registry 绑定面 + T1/T2 两次查询，无任何写
    assert gateway.write_calls == []
    assert [m for m, _ in gateway.calls].count("task.next_action") == 2


def test_q02b_target_flags_displayed_verbatim_no_autocorrect():
    gateway = _gateway_for(_ready_projection())
    driver = TaskQuerySkillDriver(gateway, _capabilities())
    mixed = "$cw-task-query T1 STEP S-0000000000-abcdef01"
    out = driver.run(mixed)
    decision_flags = {v["target"]: v["flags"] for v in
                      POLICY.select_next_action(
                          POLICY.parse_invocation(mixed),
                          {"tasks": {"T1": {}}}, _capabilities())["target_validation"]}
    assert decision_flags["T1"] == []
    assert decision_flags["STEP"] == ["malformed_or_unbound_task_id"]
    # 冻结模块对步骤号形状目标原样双标（step 语义 + 非 task_id 形状）
    assert decision_flags["S-0000000000-abcdef01"] == [
        "step_id_not_task_id", "malformed_or_unbound_task_id"]
    # flags 原样逐项展示，不自动纠正、不猜父任务
    rendered = out.rendered
    assert "[失败] STEP" in rendered and "malformed_or_unbound_task_id" in rendered
    assert "[失败] S-0000000000-abcdef01" in rendered
    assert "step_id_not_task_id" in rendered
    assert "T1" in out.detail_lines[0]
    assert gateway.write_calls == []


# ---------------------------------------------------------------- Q03

FIXTURE_PROMPT_TEXT = (
    "# Role Prompt Bundle（fixture-only 替身，E03-T Q03）\n"
    "模板标识：cw.aprime.executor.startup.v5\n"
    "Role: executor\n"
    "RuntimeRole: implementer\n"
    "Task: T1（夹具键，非真实业务任务）\n"
    "本文本为隔离替身 prompt.text，用于逐字展示断言；不构成任何授权。\n"
)


def _legacy_prompt_gateway():
    bundle = {"capability": "role_prompt_compiler_v1", "task_id": "T1",
              "prompt": {"text": FIXTURE_PROMPT_TEXT}}
    return FakeReadOnlyGateway({"T1": _ready_projection()},
                               {"T1": {"brief": True}}, prompt_bundle=bundle)


def test_q03_legacy_loop_prompt_verbatim_declared_capability_no_claim():
    gateway = _legacy_prompt_gateway()
    driver = TaskQuerySkillDriver(gateway, _capabilities(declared=True))
    parse = POLICY.parse_invocation("$cw-task-loop T1")
    assert parse["legacy_loop"] is True
    assert parse["mode"] == "consult"
    decision = POLICY.select_next_action(parse, {"tasks": {"T1": {}}},
                                         _capabilities(declared=True))
    assert decision["allowed_next_action"] == "explain"
    assert decision["decision_basis"] == "consult_legacy_loop_read_only"

    out = driver.run("$cw-task-loop T1")

    # 旧只读路径逐字展示真实 prompt.text，不领取、零治理写
    assert out.verbatim_prompt == FIXTURE_PROMPT_TEXT
    assert out.rendered == FIXTURE_PROMPT_TEXT
    assert gateway.write_calls == []
    assert [m for m, _ in gateway.calls] == ["registry.fetch", "task.prompt"]


def test_q03b_legacy_loop_undeclared_capability_fails_closed():
    gateway = _legacy_prompt_gateway()
    gateway.exact_workspace_instance_id = None
    driver = TaskQuerySkillDriver(gateway, _capabilities(declared=False))
    out = driver.run("$cw-task-loop T1")

    # 未声明 capability 且无 exact instance：fail closed，不本地渲染、零查询
    assert out.verbatim_prompt is None
    assert out.rendered != FIXTURE_PROMPT_TEXT
    assert "fail closed" in out.rendered
    assert "T1" in out.rendered
    assert gateway.write_calls == []
    assert "task.prompt" not in [m for m, _ in gateway.calls]


# ---------------------------------------------------------------- Q04


def test_q04_review_pass_without_formal_handoff_not_reported_closed():
    gateway = _gateway_for(_review_pass_no_handoff_projection())
    driver = TaskQuerySkillDriver(gateway, _capabilities())
    out = driver.run("$cw-task-query T1")

    # 显示实际投影字段
    assert out.detail_lines[0].startswith(
        "T1 | lifecycle=open | workflow=review_pending")
    assert "decision/action=READY/REVIEW" in out.detail_lines[0]
    assert "角色=reviewer→adjudicator" in out.detail_lines[0]
    # 指出正式交接缺失
    assert any("正式交接缺失" in line for line in out.detail_lines)
    # 不能报已关单：无 closed 语义、无「已关单」表述
    assert "lifecycle=closed" not in out.rendered
    assert "已关单" not in out.rendered
    assert gateway.write_calls == []


# ---------------------------------------------------------------- Q05


def test_q05_closed_audit_ticket_with_failing_product_tests_separated():
    gateway = _gateway_for(_closed_with_failing_product_tests_projection())
    driver = TaskQuerySkillDriver(gateway, _capabilities())
    out = driver.run("$cw-task-query T1")

    # 单据状态行（closed/completed 逐字投影）
    assert out.detail_lines[0] == (
        "T1 | lifecycle=closed | workflow=completed | steps=1/1 | "
        "decision/action=COMPLETE/NONE | 角色=—→complete | 阻塞=— | 建议=—")
    # 验收缺口独立成行，含投影原文，不与单据状态合并、不互相佐证
    assert out.detail_lines[1] == (
        "验收缺口（与单据状态分开）：产品测试 2 条失败（fixture：unit_x / unit_y）")
    assert "验收缺口" not in out.detail_lines[0]
    assert "lifecycle=closed" not in out.detail_lines[1]
    assert gateway.write_calls == []


# ---------------------------------------------------------------- 零治理写断言


def test_ast_call_surface_has_zero_governance_write_calls():
    """AST 面：本文件不存在任何治理写入口调用（三层精确断言）。

    ① RPC 字符串面：call("<method>", ...) 首参命中治理写方法名；
    ② snake_case 函数直呼面：task_claim(...) / task_report_step(...) 等；
    ③ 属性直呼面：obj.claim()/obj.release() 等（集合排除 str/list
       常用同名方法 split/create/next/refresh，避免误伤）。
    """
    tree = ast.parse(Path(__file__).read_text(encoding="utf-8"))
    snake_write_names = frozenset(
        m.replace(".", "_") for m in GOVERNANCE_WRITE_METHODS)
    hits = []
    for node in ast.walk(tree):
        if not isinstance(node, ast.Call):
            continue
        func = node.func
        if isinstance(func, ast.Attribute):
            first = node.args[0] if node.args else None
            if (func.attr == "call" and isinstance(first, ast.Constant)
                    and isinstance(first.value, str)
                    and first.value in GOVERNANCE_WRITE_METHODS):
                hits.append("rpc:" + first.value)
            elif func.attr in GOVERNANCE_WRITE_DIRECT_ATTRS:
                hits.append("attr:" + func.attr)
        elif isinstance(func, ast.Name) and func.id in snake_write_names:
            hits.append("name:" + func.id)
    assert hits == []


def test_runtime_call_ledger_is_readonly_only_and_nonempty():
    """运行时清单：全部用例跑完后，账本非空且仅含已批准只读方法。"""
    assert CALL_LEDGER, "call ledger must record query-path calls"
    methods = [m for m, _ in CALL_LEDGER]
    unknown = [m for m in methods if m not in READONLY_METHODS]
    assert unknown == []
    writes = [m for m in methods if m in GOVERNANCE_WRITE_METHODS]
    assert writes == []
    assert "task.next_action" in methods
    assert "registry.fetch" in methods


def test_no_skip_xfail_deselect_markers_in_source():
    """纪律红线：本测试文件源码不使用 skip/xfail/deselect/重试刷绿标记。

    断言字面量按段拼接构造，避免本文件自引用命中完整标记。
    """
    src = Path(__file__).read_text(encoding="utf-8")
    forbidden = [
        "pytest." + "skip",
        "pytest.mark." + "skip",
        "pytest.mark." + "xfail",
        "--de" + "select",
    ]
    for marker in forbidden:
        assert marker not in src, marker
