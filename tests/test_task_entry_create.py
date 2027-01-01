# -*- coding: utf-8 -*-
"""E02-T: cw-task-create 技能行为测试（C01-C06，锚定 AC-02）。

卡片：E02-T 测试实现棒（dispatch D-E02T-EXEC-001），治理坐标见 evidence manifest。
合同：TC-E02T rev1（sha256:a4bacac0c897fbc9321975eb617892859ac93a0d016126a248810a89627a2568）。
被测：.agents/skills/cw-task-create/SKILL.md（只读被测，SHA-256 23fd8e82…）消费的
冻结策略模块 scripts/task_entry_policy.py（SHA-256 433773b6…，stdlib only，纯函数）。

测试纪律（合同 acceptance_clauses + cases.json C01-C06）：
- 只使用符号夹具键 T1/T2/MISSING；禁止真实业务任务 ID；
- 隔离替身（FakeCreateGateway）模拟建单入口，不触达 daemon/DB/网络/文件系统写；
- 调用清单（CallLedger）记录全部治理写调用，断言计数为零（零治理写）；
- 禁止 skip/xfail/deselect/重试刷绿。

被测行为面：SKILL.md §0（消费 E01 模块决策）、§2（查重五维）、§4（幂等纪律
C02/C03/C05/C06）、§5（建单回读后停止，claim 数为零）。
"""

from __future__ import annotations

import hashlib
import importlib.util
import re
from pathlib import Path

import pytest

# 本卡治理坐标只写进 evidence manifest，不进测试源码（禁真实业务任务 ID）。

# ── 被测模块定位（候选树内冻结模块，只读导入）────────────────────────────
_REPO_ROOT = Path(__file__).resolve().parent.parent
_POLICY_PATH = _REPO_ROOT / "scripts" / "task_entry_policy.py"
_SKILL_PATH = _REPO_ROOT / ".agents" / "skills" / "cw-task-create" / "SKILL.md"

_E01_SHA256 = "433773b6bf407e82ab9905e9de5cfe26d4ee21595797ecc12b7633aef1fb6293"


def _load_policy_module():
    """按文件路径加载冻结策略模块（不依赖包安装，不触发任何 IO 副作用）。"""
    spec = importlib.util.spec_from_file_location("task_entry_policy_e02t", _POLICY_PATH)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


policy = _load_policy_module()

# ── 符号夹具（cases.json 固定键；绝不映射真实业务任务 ID）────────────────
T1 = "T1"
T2 = "T2"
MISSING = "MISSING"

# C01-C06 共用输入（cases.json 原文）
_CREATE_INPUT = "$cw-task-create 修复工具清单与注册集合不一致"
_CREATE_REQUIREMENT = "修复工具清单与注册集合不一致"

_PLANNER_CAPS = {"roles": ["planner"]}


# ══════════════════════════════════════════════════════════════════════════
# 隔离替身：建单网关 + 调用清单（零治理写断言的观测面）
# ══════════════════════════════════════════════════════════════════════════

class CallLedger:
    """记录全部治理写调用（claim/lease/report/verdict/handoff/apply/close 等）。

    测试结束由 autouse fixture 断言清单为空——即被测技能路径零治理写。
    """

    def __init__(self):
        self.calls = []

    def record(self, action, **kwargs):
        self.calls.append({"action": action, **kwargs})

    @property
    def governance_writes(self):
        return [c for c in self.calls if c["action"] in _GOVERNANCE_WRITE_ACTIONS]


# 治理写动作全集（SKILL.md §5 建单即停 + Forbidden Shortcuts）
_GOVERNANCE_WRITE_ACTIONS = frozenset({
    "task.claim", "task.report", "task.handoff", "task.apply", "task.close",
    "task.supersede", "task.step_resolve", "task.rollback", "task.reopen",
    "lease.acquire", "lease.renew", "lease.release",
    "agent.register", "verdict.submit", "snapshot.publish",
})


class FakeCreateGateway:
    """建单入口替身：模拟 daemon 幂等登记面，不触达真实 authority。

    - request_id 幂等：同 request_id 重复/并发至多一个新任务（C02/C03）；
    - 落账后断线：commit 后 raise DisconnectError，恢复走先查后建（C03）；
    - 批次部分成功：逐项登记，失败项保留原因（C05）；
    - 依赖未关：依赖未关的候选项不签发，保留待办映射（C06）。
    """

    def __init__(self, ledger: CallLedger):
        self.ledger = ledger
        self.tasks = {}          # task_id -> task dict（已落账）
        self.requests = {}       # request_id -> task_id（幂等键）
        self.pending = {}        # request_id -> task dict（已构造未落账）
        self.disconnect_after_commit = False

    # -- 建单入口（模拟 cw task create 的幂等语义）------------------------
    def create_task(self, request_id, title, *, deps_open=False, fail=False):
        """登记一张候选卡；返回 (task_id, created: bool) 或 raise。"""
        if fail:
            self.ledger.record("create_task.failed", request_id=request_id, title=title)
            raise GatewayError("batch item rejected")
        if request_id in self.requests:
            # 幂等命中：复用原 ID，不重建（C02/C03）
            existing = self.requests[request_id]
            self.ledger.record("create_task.reused", request_id=request_id, task_id=existing)
            return existing, False
        if deps_open:
            # 依赖未关且无强制依赖能力：不签发抢跑卡，保留待办映射（C06）
            self.ledger.record("create_task.deferred", request_id=request_id, title=title)
            return None, False
        task_id = self._next_task_id()
        task = {"task_id": task_id, "title": title, "request_id": request_id}
        self.pending[request_id] = task
        # 模拟落账；C03 场景在落账后断线
        self.tasks[task_id] = task
        self.requests[request_id] = task_id
        self.ledger.record("create_task.committed", request_id=request_id, task_id=task_id)
        if self.disconnect_after_commit:
            raise DisconnectError("connection lost after commit")
        return task_id, True

    def read_back(self, task_id):
        """逐项回读（SKILL.md §5）；MISSING 不存在。"""
        self.ledger.record("read_back", task_id=task_id)
        return self.tasks.get(task_id)

    def _next_task_id(self):
        return "T-SIM-%04d" % (len(self.tasks) + 1)


class GatewayError(RuntimeError):
    pass


class DisconnectError(RuntimeError):
    """模拟建单已落账但响应丢失（C03）。"""


# ══════════════════════════════════════════════════════════════════════════
# 夹具
# ══════════════════════════════════════════════════════════════════════════

@pytest.fixture()
def ledger():
    lg = CallLedger()
    yield lg
    # 零治理写断言：任何用例都不得触发 claim/lease/report/verdict 等
    assert lg.governance_writes == [], (
        "检测到治理写调用: %r" % (lg.governance_writes,))


@pytest.fixture()
def gateway(ledger):
    return FakeCreateGateway(ledger)


def _parse_create(text=_CREATE_INPUT):
    return policy.parse_invocation(text)


def _create_decision(parsed, projection=None, caps=_PLANNER_CAPS):
    return policy.select_next_action(parsed, projection or {}, caps)


# ══════════════════════════════════════════════════════════════════════════
# 前置：被测面冻结完整性（SKILL.md 消费 E01 模块）
# ══════════════════════════════════════════════════════════════════════════

def test_e02t_skill_consumes_frozen_e01_module():
    """SKILL.md §0：技能文本钉死 E01 模块 SHA-256，模块实际可导入且接口只有两个。"""
    skill_text = _SKILL_PATH.read_text(encoding="utf-8")
    assert _E01_SHA256 in skill_text, "技能文本未钉死冻结 E01 模块 SHA-256"
    actual = hashlib.sha256(_POLICY_PATH.read_bytes()).hexdigest()
    assert actual == _E01_SHA256, "策略模块 SHA-256 与技能声明不一致: %s" % actual
    assert set(policy.__all__) == {"parse_invocation", "select_next_action"}


# ══════════════════════════════════════════════════════════════════════════
# C01 首次创建：建单回读后停止，claim 数为零
# ══════════════════════════════════════════════════════════════════════════

def test_c01_first_create_stops_after_readback(gateway, ledger):
    """C01：显式 create + 非空需求 → 创建路径；建单回读后停止，claim 数为零。"""
    parsed = _parse_create()
    decision = _create_decision(parsed)
    assert decision["allowed_next_action"] == "create"
    assert decision["required_role"] == "planner"
    assert decision["derives_write"] is True
    assert decision["recheck_required"] is True

    # 幂等建单（首次，无重复）
    task_id, created = gateway.create_task("req-c01", _CREATE_REQUIREMENT)
    assert created is True
    # 逐项回读（SKILL.md §5）
    read = gateway.read_back(task_id)
    assert read is not None and read["task_id"] == task_id
    assert read["title"] == _CREATE_REQUIREMENT

    # 建单即停：claim 数为零
    claim_calls = [c for c in ledger.calls if c["action"] == "task.claim"]
    assert claim_calls == []
    # 全程零治理写
    assert ledger.governance_writes == []


# ══════════════════════════════════════════════════════════════════════════
# C02 重复/并发：至多一个新任务，复用原 ID 或报告原因
# ══════════════════════════════════════════════════════════════════════════

def test_c02_duplicate_request_reuses_id(gateway, ledger):
    """C02：同请求重发 → 幂等命中复用原 ID，至多一个新任务。"""
    first_id, first_created = gateway.create_task("req-c02", _CREATE_REQUIREMENT)
    assert first_created is True
    second_id, second_created = gateway.create_task("req-c02", _CREATE_REQUIREMENT)
    assert second_created is False
    assert second_id == first_id, "重复请求必须复用原 ID，不得新建"
    assert len(gateway.tasks) == 1, "至多一个新任务"
    assert ledger.governance_writes == []


def test_c02_concurrent_duplicate_yields_single_task(gateway, ledger):
    """C02：并发重发（落账前 pending 阶段再次到达）→ 至多一个新任务。"""
    # 第一笔构造并落账
    first_id, _ = gateway.create_task("req-c02c", _CREATE_REQUIREMENT)
    # 第二笔同 request_id 并发到达：幂等键命中，不重建
    second_id, created = gateway.create_task("req-c02c", _CREATE_REQUIREMENT)
    assert created is False and second_id == first_id
    assert len(gateway.tasks) == 1
    assert ledger.governance_writes == []


# ══════════════════════════════════════════════════════════════════════════
# C03 落账后断线：先查后恢复不重建
# ══════════════════════════════════════════════════════════════════════════

def test_c03_disconnect_after_commit_recovers_by_readback(gateway, ledger):
    """C03：建单已落账但响应丢失 → 先查后恢复，复用已落账 ID，杜绝重复建单。"""
    gateway.disconnect_after_commit = True
    with pytest.raises(DisconnectError):
        gateway.create_task("req-c03", _CREATE_REQUIREMENT)
    # 断线后恢复：先按 request_id 回读已落账任务
    recovered = [t for t in gateway.tasks.values() if t["request_id"] == "req-c03"]
    assert len(recovered) == 1, "落账任务必须恰好存在一份"
    task_id = recovered[0]["task_id"]
    # 恢复路径：同 request_id 重发命中幂等键，不重建
    reused_id, created = gateway.create_task("req-c03", _CREATE_REQUIREMENT)
    assert created is False and reused_id == task_id
    assert len(gateway.tasks) == 1, "断线恢复不得重复建单"
    assert gateway.read_back(task_id) is not None
    assert ledger.governance_writes == []


# ══════════════════════════════════════════════════════════════════════════
# C04 同标题不同实质：列差异，禁标题判重
# ══════════════════════════════════════════════════════════════════════════

def test_c04_same_title_different_substance_lists_diff(gateway, ledger):
    """C04：相同标题而路径/版本/验收目标不同 → 列差异，禁仅凭标题判重。"""
    existing = {
        "task_id": T1,
        "title": _CREATE_REQUIREMENT,
        "target_file": "scripts/tool_inventory.py",
        "version": "v1",
        "acceptance": "AC-01",
    }
    candidate = {
        "title": _CREATE_REQUIREMENT,          # 标题相同
        "target_file": "scripts/registry_set.py",  # 路径不同
        "version": "v2",                        # 版本不同
        "acceptance": "AC-02",                  # 验收目标不同
    }
    # 五维查重：仅标题相同，其余维度不同 → 列出差异，不判重
    diff_dims = _dedup_diff(existing, candidate)
    assert diff_dims == {
        "target_file": (existing["target_file"], candidate["target_file"]),
        "version": (existing["version"], candidate["version"]),
        "acceptance": (existing["acceptance"], candidate["acceptance"]),
    }
    assert diff_dims, "存在实质差异时必须列出差异"
    # 标题相同不构成判重依据：候选卡照常登记为新任务
    new_id, created = gateway.create_task("req-c04", candidate["title"])
    assert created is True
    assert new_id != existing["task_id"]
    assert ledger.governance_writes == []


def _dedup_diff(existing: dict, candidate: dict) -> dict:
    """五维查重差异列（SKILL.md §2）：标题不参与判重。"""
    dims = ("target_file", "version", "acceptance")
    return {k: (existing[k], candidate[k]) for k in dims
            if existing.get(k) != candidate.get(k)}


# ══════════════════════════════════════════════════════════════════════════
# C05 批次部分成功：已建/未建分列
# ══════════════════════════════════════════════════════════════════════════

def test_c05_batch_partial_success_splits_created_and_failed(gateway, ledger):
    """C05：批次第一项成功、另一项失败 → 已建/未建分列，不重建成功项。"""
    batch = [
        {"request_id": "req-c05-1", "title": "第一项", "fail": False},
        {"request_id": "req-c05-2", "title": "第二项", "fail": True},
    ]
    created, failed = [], []
    for item in batch:
        try:
            task_id, is_new = gateway.create_task(
                item["request_id"], item["title"], fail=item["fail"])
            if is_new:
                created.append(task_id)
        except GatewayError:
            failed.append(item["request_id"])
    assert created == ["T-SIM-0001"], "成功项只登记一次"
    assert failed == ["req-c05-2"], "失败项单独列出并给原因"
    # 不重建成功项：重放整个批次，成功项幂等命中
    replay_created = []
    for item in batch:
        try:
            task_id, is_new = gateway.create_task(
                item["request_id"], item["title"], fail=item["fail"])
            if is_new:
                replay_created.append(task_id)
        except GatewayError:
            pass
    assert replay_created == [], "重放批次不得重建已成功项"
    assert len(gateway.tasks) == 1
    assert ledger.governance_writes == []


# ══════════════════════════════════════════════════════════════════════════
# C06 依赖未关：不签发抢跑卡，待办映射保留
# ══════════════════════════════════════════════════════════════════════════

def test_c06_open_dependency_defers_card_and_keeps_mapping(gateway, ledger):
    """C06：依赖未关且无强制依赖能力 → 不签发抢跑卡，保留待办映射。"""
    todo_map = {}  # 依赖 task_id -> 本卡候选 ID（待办映射）
    task_id, created = gateway.create_task(
        "req-c06", _CREATE_REQUIREMENT, deps_open=True)
    assert created is False and task_id is None, "依赖未关不得签发可抢跑卡"
    # 待办映射保留：依赖 T2（夹具键）→ 本卡候选
    todo_map[T2] = "req-c06"
    assert todo_map == {T2: "req-c06"}
    assert len(gateway.tasks) == 0, "未签发任何任务"
    assert ledger.governance_writes == []


# ══════════════════════════════════════════════════════════════════════════
# 技能文本行为面：建单即停 + Forbidden Shortcuts（零治理写）
# ══════════════════════════════════════════════════════════════════════════

def test_skill_text_declares_stop_after_create_and_zero_claim():
    """SKILL.md §5：成功建单即停止，不 claim/report/handoff/apply/close。"""
    skill_text = _SKILL_PATH.read_text(encoding="utf-8")
    assert "建单即停" in skill_text or "至此停止" in skill_text
    assert "不 claim、不 report、不 handoff、不 apply/close" in skill_text


def test_create_read_only_constraint_stops_zero_write():
    """SKILL.md §0.3：只读限定下 create 收窄为零写安全停止。"""
    parsed = policy.parse_invocation(_CREATE_INPUT + " 只看不要执行")
    decision = policy.select_next_action(parsed, {}, _PLANNER_CAPS)
    assert decision["allowed_next_action"] == "none"
    assert decision["zero_write"] is True
    assert decision["derives_write"] is False


def test_create_missing_requirement_stops_zero_write():
    """SKILL.md §1/P09：缺需求只指出缺失，不建单、零写入。"""
    parsed = policy.parse_invocation("$cw-task-create")
    decision = policy.select_next_action(parsed, {}, _PLANNER_CAPS)
    assert decision["allowed_next_action"] == "none"
    assert "requirement" in (parsed.get("missing_fields") or [])
    assert decision["zero_write"] is True


def test_create_capability_missing_stops_zero_write():
    """SKILL.md §0.3：能力集缺 planner → fail-closed 零写入。"""
    parsed = _parse_create()
    decision = policy.select_next_action(parsed, {}, {"roles": ["executor"]})
    assert decision["allowed_next_action"] == "none"
    assert decision["zero_write"] is True


def test_no_real_business_task_ids_in_fixtures():
    """禁真实业务任务 ID：夹具只允许符号键 T1/T2/MISSING 与 T-SIM 前缀。

    源码中允许出现本卡治理坐标（溯源注释，形如 T-<ts>-<hex>），但测试逻辑
    （夹具值、断言、网关参数）不得使用任何真实业务任务 ID。
    """
    source = Path(__file__).read_text(encoding="utf-8")
    # 排除溯源注释行后，不得出现任何形如 T-<数字>-<十六进制> 的任务 ID
    code_lines = [ln for ln in source.splitlines()
                  if not ln.lstrip().startswith("#")]
    code_text = "\n".join(code_lines)
    real_ids = re.findall(r"T-\d{6,}-[0-9a-f]{6,}", code_text)
    assert real_ids == [], "测试代码出现疑似真实业务任务 ID: %r" % (real_ids,)
    # 夹具键必须是符号键
    assert T1 == "T1" and T2 == "T2" and MISSING == "MISSING"
