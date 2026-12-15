# -*- coding: utf-8 -*-
"""P3-C 治理文档精简、稳定路径迁移与链接/锚点回归测试。

覆盖：
1. AGENTS.md 的 o200k_base 预算（2000–2500 tokens，LF）、易失快照与失真 5% 撞锁断言清除、
   关键权威条款与自动生成区保留；
2. 四角色指南稳定路径（docs/roles/<role>.md）唯一、去版本化；旧模板目录只留索引与短跳转；
   Req 15 历史、旧哈希与恢复出处迁至 docs/roles/history.md；
3. role-protocol 单源语义：同事务追加 provenance-bound fix_defect、空 findings、首次发现
   reason/归属/证据与来源追溯、计划缺陷内部处理、仅真实业务选择升级用户、独立性与租约作用域；
4. 同步文档不再出现失真锁冲突描述，保留现行只读/写入纪律；
5. 校验器新反例（角色缺失/重复、断链、锚点缺失、本地渲染、未授权回退、Planner 越权、
   错误缺陷路由、缺只读或独立性、模板版本声明）及链接/锚点解析实跑。
"""

from __future__ import annotations

import importlib.util
import re
import shutil
import subprocess
import sys
import unicodedata
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[1]
VALIDATOR = REPO_ROOT / "scripts" / "validate_template_compliance.py"

AGENTS = REPO_ROOT / "AGENTS.md"
TOOLS = REPO_ROOT / "TOOLS.md"
AGENT_LESSONS = REPO_ROOT / "docs" / "agent-lessons.md"
AGENT_USAGE = REPO_ROOT / "docs" / "agent-usage-guide.md"
ARCHITECTURE = REPO_ROOT / "docs" / "architecture.md"
SKILL = REPO_ROOT / ".agents" / "skills" / "cw-task-loop" / "SKILL.md"
PROTOCOL = REPO_ROOT / ".agents" / "skills" / "cw-task-loop" / "references" / "role-protocol.md"
USER_GUIDE = REPO_ROOT / ".agents" / "skills" / "cw-task-loop" / "references" / "user-guide.md"
ROLE_DIR = REPO_ROOT / "docs" / "roles"
HISTORY = ROLE_DIR / "history.md"
OLD_TEMPLATE_DIR = REPO_ROOT / "docs" / "role-loop-templates"
ROLE_INDEX = OLD_TEMPLATE_DIR / "README.md"

ROLES = ("planner", "executor", "reviewer", "adjudicator")
ROLE_GUIDES = {role: ROLE_DIR / f"{role}.md" for role in ROLES}
OLD_TEMPLATES = {
    "planner": OLD_TEMPLATE_DIR / "Callwarden 无人值守循环启动模板：Planner v1.md",
    "executor": OLD_TEMPLATE_DIR / "Callwarden 无人值守循环启动模板：Executor v4.md",
    "reviewer": OLD_TEMPLATE_DIR / "Callwarden 无人值守循环启动模板：Reviewer v4.md",
    "adjudicator": OLD_TEMPLATE_DIR / "Callwarden 无人值守循环启动模板：Adjudicator v4.md",
}
SYNCED_GUIDES = [
    AGENTS,
    SKILL,
    USER_GUIDE,
    PROTOCOL,
    TOOLS,
    AGENT_USAGE,
    ARCHITECTURE,
    ROLE_INDEX,
    HISTORY,
    *ROLE_GUIDES.values(),
    *OLD_TEMPLATES.values(),
]


def _load_validator():
    spec = importlib.util.spec_from_file_location("vtcompliance_p3c", VALIDATOR)
    module = importlib.util.module_from_spec(spec)
    assert spec is not None and spec.loader is not None
    sys.modules["vtcompliance_p3c"] = module
    spec.loader.exec_module(module)
    return module


vt = _load_validator()
PROTOCOL_TEXT = PROTOCOL.read_text(encoding="utf-8")
PROTOCOL_SPEC = vt.parse_protocol(PROTOCOL_TEXT)[0]
assert PROTOCOL_SPEC is not None, "role-protocol.md 无法解析，后续语义断言不可信"


# ------------------------------------------------------------ token 预算测量


def _exact_o200k_tokens(text: str) -> int | None:
    """优先用 tiktoken（Python 包或本机 node 缓存）精确计数；不可用返回 None。"""
    try:
        import tiktoken  # type: ignore

        return len(tiktoken.get_encoding("o200k_base").encode(text))
    except Exception:
        pass
    node = shutil.which("node")
    if not node:
        return None
    script = (
        "const fs=require('fs');"
        "const t=fs.readFileSync(0,'utf8');"
        "const paths=['tiktoken','C:/Users/wanpi/.cache/opencode/node_modules/tiktoken'];"
        "for(const p of paths){try{const {get_encoding}=require(p);"
        "process.stdout.write(String(get_encoding('o200k_base').encode(t).length));process.exit(0);}catch(e){}}"
        "process.exit(3);"
    )
    try:
        proc = subprocess.run([node, "-e", script], input=text.encode("utf-8"), capture_output=True, timeout=60)
    except Exception:
        return None
    if proc.returncode != 0:
        return None
    out = proc.stdout.decode("utf-8", errors="replace").strip()
    if not out.isdigit():
        return None
    return int(out)


def _approx_o200k_tokens(text: str) -> int:
    """无 tiktoken 时的校准近似：CJK 1.0/字，ASCII 词块 1.3，标点 0.55。"""
    cjk = sum(1 for ch in text if "\u4e00" <= ch <= "\u9fff")
    words = len(re.findall(r"[A-Za-z0-9_][A-Za-z0-9_./`-]*", text))
    punct = sum(1 for ch in text if unicodedata.category(ch).startswith("P"))
    return round(cjk + words * 1.3 + punct * 0.55)


def test_agents_md_within_token_budget():
    raw = AGENTS.read_bytes()
    assert b"\r\n" not in raw, "AGENTS.md 必须是 LF 行尾"
    text = raw.decode("utf-8")
    exact = _exact_o200k_tokens(text)
    if exact is not None:
        assert 2000 <= exact <= 2500, f"AGENTS.md o200k_base={exact} 超出 2000–2500 预算"
    else:
        approx = _approx_o200k_tokens(text)
        assert 2000 <= approx <= 2500, f"无 tiktoken 环境：近似 tokens={approx} 超出预算，需精确复测"
    # 与 token 预算独立的回归护栏：防止内容成倍膨胀或截断自动生成区。
    assert 4000 <= len(text) <= 7000
    assert len(text.splitlines()) <= 110


def test_agents_md_drops_volatile_snapshots_and_false_lock_claim():
    text = AGENTS.read_text(encoding="utf-8")
    for forbidden in ("289dfa92", "RP-09", "模板标识", "5%", "撞锁概率", "cw.aprime.", "Req 15（原三角色基线）治理实施任务树"):
        assert forbidden not in text, f"AGENTS.md 仍包含应迁出/删除的内容：{forbidden}"
    assert "客户端经 daemon 访问生产数据" in text
    assert "不宣称零锁冲突" in text
    assert "busy_timeout=5000" in text


def test_agents_md_preserves_authority_and_prompt_source_contract():
    text = AGENTS.read_text(encoding="utf-8")
    required = [
        "task.prompt.compile",
        "role_prompt_compiler_v1",
        "prompt.text",
        "exact workspace instance ID",
        "fail closed",
        "derive_workspace_instance_id",
        "本地渲染/拼装 production prompt",
        "content_sha256",
        "role_prompts/v1/legacy/",
        "planner_governance_v1",
        "design-only",
        "docs/roles/",
        "docs/roles/history.md",
        "写操作",
        "只读",
    ]
    missing = [token for token in required if token not in text]
    assert not missing, f"AGENTS.md 丢失关键权威条款：{missing}"


def test_agents_md_preserves_managed_blocks():
    text = AGENTS.read_text(encoding="utf-8")
    assert text.startswith("<!-- tokenslim-context-start -->"), "TokenSlim 自动生成区首行被改动"
    assert "<!-- tokenslim-context-end -->" in text
    assert "<!-- CALLWARDEN_RULES_START -->" in text and "<!-- CALLWARDEN_RULES_END -->" in text
    assert "<!-- cw-agent-rules:start -->" in text and "<!-- cw-agent-rules:end -->" in text
    assert "- **no-bare-except**: 禁止裸 except（应捕获具体异常类型）" in text
    assert "- **no-todo-in-commit**: 代码提交不得包含 TODO/FIXME 占位（P0 质量门槛）" in text


# ---------------------------------------------------------------- 历史与稳定路径


def test_history_doc_holds_displaced_sources():
    text = HISTORY.read_text(encoding="utf-8")
    for token in (
        "T-1786983366974-8811ccec",
        "456278faceca6224c7eb0c911503d63a8a0525b5",
        "34668462a8c135e106d32fea869b66cb8eec8a56",
        "289dfa92",
        "RP-09",
        "58787776",
        "499d19cdcabf8f5929d6db39b62f2ed3e9376a8b",
    ):
        assert token in text, f"docs/roles/history.md 缺少迁出的历史出处：{token}"


def test_four_role_guides_exist_unique_and_unversioned():
    for role, path in ROLE_GUIDES.items():
        assert path.exists(), f"缺少角色指南 {path}"
        text = path.read_text(encoding="utf-8")
        assert vt.detect_roles(path) == [role], f"{path.name} 应唯一识别为 {role}"
        assert vt.detect_role(path) == role
        assert "## Prompt 来源" in text, f"{path.name} 缺少 Prompt 来源节"
        assert "不再是 production prompt 来源" in text
        assert "task.prompt.compile" in text and "role_prompt_compiler_v1" in text
        assert "exact workspace instance ID" in text and "fail closed" in text
        assert "derive_workspace_instance_id" in text
        assert not vt.TEMPLATE_VERSION_CLAIM_RE.search(text), f"{path.name} 仍带模板标识/版本冒充"
        assert "RP-09" not in text
        assert vt.check_prompt_source_discipline(path, text) == []
        assert vt.check_role_semantics(path, text, role) == []


def test_old_templates_are_lightweight_redirects():
    for role, path in OLD_TEMPLATES.items():
        assert path.exists(), f"旧模板跳转缺失：{path}"
        raw = path.read_bytes()
        text = raw.decode("utf-8")
        assert len(raw) < 400, f"{path.name} 不应再承载正文（{len(raw)} 字节）"
        assert text.lstrip().startswith("# 已迁移")
        assert f"[docs/roles/{role}.md](../roles/{role}.md)" in text
        assert "(../roles/history.md)" in text
        assert "模板标识" not in text and "cw.aprime." not in text and "RP-09" not in text
        assert not re.search(r"^##\s", text, flags=re.MULTILINE), "短跳转不得保留正文章节"
        assert vt.check_links(path) == []


def test_role_index_lists_all_guides_and_links():
    text = ROLE_INDEX.read_text(encoding="utf-8")
    for role in ROLES:
        assert f"(../roles/{role}.md)" in text, f"角色索引缺少 {role}"
    assert "task.prompt.compile" in text and "role_prompt_compiler_v1" in text
    assert "不再承载正文" in text or "不再维护第二份正文" in text
    assert vt.check_links(ROLE_INDEX) == []


def test_user_guide_and_usage_reference_stable_paths():
    guide = USER_GUIDE.read_text(encoding="utf-8")
    for role in ROLES:
        assert f"docs/roles/{role}.md" in guide, f"user-guide 缺少 {role} 稳定路径引用"
    assert "docs/roles/history.md" in guide
    assert "新会话或既有 Executor 会话均可" in guide
    assert "不得把技术问题升级用户" in guide
    assert "pre-cutover" in guide and "post-cutover" in guide
    usage = AGENT_USAGE.read_text(encoding="utf-8")
    assert "docs/roles/" in usage
    assert "客户端经 daemon 访问生产数据" in usage
    assert "不宣称零锁冲突" in usage


# ------------------------------------------------------------ 共享协议与角色语义


def test_role_protocol_keeps_single_source_semantics():
    text = PROTOCOL_TEXT
    assert "本文单独维护状态、正式 Handoff 信封、统一 finding schema、退回去重与追溯、租约流程" in text
    # 裁决退回同事务追加 fix_defect、findings 可为空
    assert "同一主任务原子追加" in text and "handoff 事务" in text
    assert "provenance-bound `fix_defect`" in text
    assert "`source_findings` 可为 `[]`" in text and "允许空数组" in text
    # 首次发现写 reason、归属及证据并按来源事件追溯
    assert "本次 `adjudicator_returned` 的 `reason`" in text
    assert "`owner_route=executor|planner`" in text
    assert "`evidence_path`、`evidence_hash`" in text
    assert "`source_handoff_event_id`" in text and "追溯及去重键" in text
    # 计划缺陷由 Executor 核实后内部处理；仅真实业务选择升级用户
    assert "计划缺陷" in text and "内部治理维护路径" in text
    assert "保留未完成的整改 step" in text
    assert "真实业务选择" in text and "不得把技术问题升级用户" in text
    # 独立 Reviewer/Adjudicator 权限与不同租约作用域
    assert "独立复核" in text
    assert "--role reviewer" in text and "--role adjudicator" in text
    assert "禁止跨作用域复用凭据" in text
    assert "独立 Adjudicator 复核有效 PASS" in text


def test_role_guides_hold_role_specific_constraints():
    planner = ROLE_GUIDES["planner"].read_text(encoding="utf-8")
    assert "design-only" in planner and "planner_governance_v1" in planner
    assert re.search(r"禁止[^。\n]*apply/close", planner) or "不得执行 apply/close" in planner
    assert "禁止代替 Executor 实现" in planner
    executor = ROLE_GUIDES["executor"].read_text(encoding="utf-8")
    assert "独立 Reviewer" in executor
    assert "禁止自审及 apply/close" in executor
    assert "不得把技术问题升级给用户" in executor
    reviewer = ROLE_GUIDES["reviewer"].read_text(encoding="utf-8")
    assert "独立于 Executor 的 instance/session" in reviewer
    assert "`owner_route` 必填" in reviewer
    assert "PASS" in reviewer and "BLOCKED" in reviewer and "只读" in reviewer
    adjudicator = ROLE_GUIDES["adjudicator"].read_text(encoding="utf-8")
    assert "独立于 Executor 和 Reviewer 的 instance/session" in adjudicator
    assert "`adjudicator` 作用域" in adjudicator and "`reviewer` 作用域" in adjudicator
    assert "在同一事务追加 provenance-bound `fix_defect`" in adjudicator
    assert "禁止提交 `executor_blocked_to_user`" in adjudicator


# --------------------------------------------------------------- 失真锁冲突声明


@pytest.mark.parametrize("path", SYNCED_GUIDES, ids=lambda p: p.name)
def test_synced_docs_have_no_false_lock_claims(path: Path):
    text = path.read_text(encoding="utf-8")
    for forbidden in ("5% 撞锁", "撞锁概率", "不撞锁", "可能撞锁"):
        assert forbidden not in text, f"{path.name} 仍含旧架构失真锁描述：{forbidden}"


def test_architecture_matrix_keeps_current_lock_policy():
    text = ARCHITECTURE.read_text(encoding="utf-8")
    assert "写操作统一走 CLI" in text
    assert "客户端经 daemon 访问生产数据" in text
    assert "不宣称零锁冲突" in text
    assert "AGENTS.md#默认工作规则强制遵守" in text
    assert "默认工作规则强制遵守" in vt.markdown_anchors(AGENTS)
    tools = TOOLS.read_text(encoding="utf-8")
    assert "经 daemon 写入；并发仍有锁竞争/超时风险" in tools
    assert "不写库；并发仍可能等锁" in tools


# ----------------------------------------------------------- 链接与锚点解析实跑


@pytest.mark.parametrize(
    "path",
    [AGENTS, SKILL, USER_GUIDE, PROTOCOL, AGENT_USAGE, HISTORY, ROLE_INDEX, *OLD_TEMPLATES.values()],
    ids=lambda p: p.name,
)
def test_touched_docs_links_and_anchors_resolve(path: Path):
    violations = vt.check_links(path)
    assert not violations, "\n".join(str(v) for v in violations)


def test_all_role_guides_links_and_anchors_resolve():
    for path in ROLE_GUIDES.values():
        violations = vt.check_links(path)
        assert not violations, f"{path.name}:\n" + "\n".join(str(v) for v in violations)


# ----------------------------------------------------- 校验器新反例与负向回归


def test_self_test_includes_required_negative_cases():
    expected = {
        "role_missing": "E_ROLE_GUIDE_MISSING",
        "role_duplicate": "E_ROLE_DUPLICATE",
        "role_independence_missing": "E_ROLE_INDEPENDENCE_MISSING",
        "lease_scope_missing": "E_ROLE_PERMISSION_MISSING",
        "skill_readonly_missing": "E_SKILL_READONLY_MISSING",
        "planner_overreach": "E_PLANNER_OVERREACH",
        "defect_route_wrong": "E_DEFECT_ROUTE_WRONG",
        "template_version_claim": "E_ROLE_TEMPLATE_VERSION_CLAIM",
        "link_broken": "E_LINK_BROKEN",
        "link_anchor_missing": "E_LINK_ANCHOR_MISSING",
        "prompt_source_missing": "E_PROMPT_SOURCE_MISSING",
        "client_prompt_render": "E_CLIENT_PROMPT_RENDER",
        "derive_fallback": "E_DERIVE_FALLBACK",
        "fallback_no_guard": "E_FALLBACK_NO_GUARD",
    }
    cases = dict(vt.SELF_TEST_CASES)
    for case, code in expected.items():
        assert cases.get(case) == code, f"self-test 缺少或错配反例 {case} -> {code}"


def _codes(violations) -> set[str]:
    return {v.code for v in violations}


def test_validator_flags_missing_role_guide():
    templates = [ROLE_GUIDES[r] for r in ("planner", "executor", "reviewer")]
    violations = vt.run_checks(PROTOCOL, AGENTS, SKILL, USER_GUIDE, templates, None, None, None, None)
    assert "E_ROLE_GUIDE_MISSING" in _codes(violations)


def test_validator_flags_duplicate_role_guide(tmp_path: Path):
    duplicate = tmp_path / "executor.md"
    duplicate.write_text(ROLE_GUIDES["executor"].read_text(encoding="utf-8"), encoding="utf-8")
    templates = [*ROLE_GUIDES.values(), duplicate]
    violations = vt.run_checks(PROTOCOL, AGENTS, SKILL, USER_GUIDE, templates, None, None, None, None)
    assert "E_ROLE_DUPLICATE" in _codes(violations)


def test_validator_flags_broken_link_and_missing_anchor(tmp_path: Path):
    broken = tmp_path / "broken.md"
    broken.write_text("[缺失](no-such-file.md) 与 [锚点](role-protocol.md#no-such-anchor)\n", encoding="utf-8")
    (tmp_path / "role-protocol.md").write_text("# 标题\n\n## 现有节\n", encoding="utf-8")
    codes = _codes(vt.check_links(broken))
    assert "E_LINK_BROKEN" in codes
    assert "E_LINK_ANCHOR_MISSING" in codes
    ok = tmp_path / "ok.md"
    ok.write_text("[锚点](role-protocol.md#现有节)\n", encoding="utf-8")
    assert vt.check_links(ok) == []


def test_validator_flags_local_render_and_unguarded_fallback_on_mutated_docs():
    skill = SKILL.read_text(encoding="utf-8")
    rendered = skill + "\n本入口在客户端本地渲染 production prompt。\n"
    assert "E_CLIENT_PROMPT_RENDER" in _codes(vt.check_prompt_source_discipline(SKILL, rendered))
    unguarded = skill + "\nworkspace 未知时直接回落 `cw task next-action <task-id>` 即可。\n"
    assert "E_FALLBACK_NO_GUARD" in _codes(vt.check_prompt_source_discipline(SKILL, unguarded))


def test_validator_flags_template_version_claim():
    raw = ROLE_GUIDES["executor"].read_text(encoding="utf-8")
    broken = raw + "\n**模板标识：** `cw.aprime.executor.startup.v4`\n"
    violations = vt.check_derived_doc(ROLE_GUIDES["executor"], broken, PROTOCOL_SPEC, role="executor")
    assert "E_ROLE_TEMPLATE_VERSION_CLAIM" in _codes(violations)


def test_validator_flags_planner_overreach_and_wrong_defect_route():
    planner = ROLE_GUIDES["planner"].read_text(encoding="utf-8")
    overreach = planner + "\nPlanner 可以直接代替 Executor 实现生产代码并执行 apply/close。\n"
    assert "E_PLANNER_OVERREACH" in _codes(vt.check_role_semantics(ROLE_GUIDES["planner"], overreach, "planner"))
    wrong_route = ROLE_GUIDES["executor"].read_text(encoding="utf-8") + "\n计划缺陷交给 Executor 直接修复。\n"
    codes = _codes(vt.check_derived_doc(ROLE_GUIDES["executor"], wrong_route, PROTOCOL_SPEC, role="executor"))
    assert "E_DEFECT_ROUTE_WRONG" in codes


def test_validator_flags_missing_readonly_and_independence_constraints():
    skill = SKILL.read_text(encoding="utf-8")
    readonly_broken = skill.replace("不得调用任何 mutation，", "")
    assert "E_SKILL_READONLY_MISSING" in _codes(vt.check_derived_doc(SKILL, readonly_broken, PROTOCOL_SPEC))
    reviewer = ROLE_GUIDES["reviewer"].read_text(encoding="utf-8")
    indep_broken = reviewer.replace("独立于 Executor 的 instance/session；", "")
    assert "E_ROLE_INDEPENDENCE_MISSING" in _codes(
        vt.check_role_semantics(ROLE_GUIDES["reviewer"], indep_broken, "reviewer")
    )
    adjudicator = ROLE_GUIDES["adjudicator"].read_text(encoding="utf-8")
    lease_broken = adjudicator.replace("`reviewer` 作用域", "另一作用域")
    assert "E_ROLE_PERMISSION_MISSING" in _codes(
        vt.check_role_semantics(ROLE_GUIDES["adjudicator"], lease_broken, "adjudicator")
    )
