# -*- coding: utf-8 -*-
"""E01 统一入口调用解析与纯函数动作选择。

设计来源：.design/task-entrypoints-v1/contracts.md E01 节；
冻结合同：TC-T-1798442193054-621d238c rev1
（sha256:2cac1aa6acbad00941d90eb555f1d5a17a1f97a5242bb92f3d092b0e23addd34）；
卡片：T-1798442193054-621d238c / S-1798442193069-62f5b1d4（dispatch D-E01I-EXEC-001）。

E01-FIX 整改（dispatch D-E01FIX-EXEC-001）：
卡片：T-1798450179982-fc131538 / S-1798450180000-fd2f9090（step action=fix）；
合同：TC-T-1798450179982-fc131538 rev1
（sha256:0b0095068e44805d031becf3a022e1ffb823da2029209d29df702276d629fdca）；
依据：独立评审 verdict V-ccd2821fc719e0a647906e89 findings F1/F2（warn）+ F6（info）；
基线模块 SHA-256 5915a08379af820884696b7a6564d391bbcdfd9c247f75dcd4d6d84ba2ea92bb。

模块不变量（冻结 scope，越权即违规）：
- 纯函数模块，标准库 only（可移植到 cw-alm 投影包），零副作用：不写库、不领取、
  不签发权限、不触达 daemon/网络/文件系统写；导入本模块不产生任何 IO。
- 对外接口只有两个：
    parse_invocation(raw_user_text, host_trusted_invocation_info) -> dict
    select_next_action(parse_result, verified_projection, capabilities) -> dict
  输入输出全部可序列化；同一输入两次调用结果完全一致（确定性：无随机、无时钟、
  无字典无序迭代输出）。
- 模式（create/query/run/consult）仅由用户在原始文本中的**显式顶层入口命令**
  （行首 $cw-task-create / $cw-task-query / $cw-task-run）决定；宿主可信调用信息
  只做审计与会话归属核验。引用、代码块、问句、裸 ID、转发日志一律按咨询处理，
  禁止产生写入。
- 模式固定后只收窄不转换：用户显式只读限定（如“只看状态不要执行”）从写动作集
  中移除 run/create 的写动作，绝不把模式转换成另一模式。
- 禁止从模型生成的 JSON 自授写权限：原始文本中嵌入的 JSON 指令只计数留痕
  （embedded_directive_ignored），从不参与决策；已核验投影中的任务文本
  （不可信数据）只用于绑定/状态核验，永不用于模式或目标选择（P10 注入防护的
  结构性保证：模式与目标只可能来自用户文本）。
- ID 校验：精确 task_id 全等匹配；保留合法历史子单后缀（-sub-N）；
  不接受前缀、通配符或 step_id 代替 task_id；查不到绑定即拒绝，不猜父任务。
- 一消息一操作：同一消息出现两个及以上顶层入口命令（含拼写错误的命令行）
  即冲突，指出冲突并停在只读边界，零写入。

allowed_next_action 枚举（select_next_action 输出）：
  "claim"   run 路径全部门禁通过后的领取动作（写性质；调用方写前必须按最新
            投影复读，recheck_required=true；valid_for_claim=false 不授予领取权）
  "create"  create 路径（写性质；先查重复用、幂等建单、建完即停）
  "query"   只读批查（零写；不存在、未授权、失联、版本不一致逐项标明）
  "explain" 只读咨询答复（零写）
  "none"    安全停止（零写；reason 说明根因与恢复条件）

未知模式/引用/代码块/问句/裸 ID/疑似步骤号/空值/多目标写指令/拼写错误
一律不派生写动作（derives_write=false）。
"""

from __future__ import annotations

import re

__all__ = ["parse_invocation", "select_next_action"]

SCHEMA = "task-entry-policy/v1"

# ── 入口语法 ──────────────────────────────────────────────────────────────
_KNOWN_COMMANDS = ("create", "query", "run")
_LEGACY_COMMAND = "loop"
_ENTRY_LINE_RE = re.compile(r"^\s*(\$cw-task-([A-Za-z0-9][A-Za-z0-9_-]*))(\s|$)")
_ENTRY_MENTION_RE = re.compile(r"\$cw-task-([A-Za-z0-9][A-Za-z0-9_-]*)")
_FENCE_RE = re.compile(r"```[\s\S]*?```")
_INLINE_CODE_RE = re.compile(r"`[^`\n]+`")
_QUOTE_PAIRS = (
    ('"', '"'),
    ("“", "”"),
    ("‘", "’"),
    ("「", "」"),
    ("『", "』"),
    ("'", "'"),
)

# ── ID 语法（精确 task_id；保留合法历史子单后缀 -sub-N）────────────────────
_IDISH_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_-]*$")
_TARGETISH_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9*?\[\]\_-]*$")
_TASK_ID_RE = re.compile(r"^T-\d+-[0-9a-f]{4,}(?:-sub-\d+)?$")
_STEP_ID_RE = re.compile(r"^S-\d+-[0-9a-f]{4,}$")
_WILDCARD_RE = re.compile(r"[*?\[\]]")

# ── 用户显式只读限定短语（用户原话，可信；只收窄不转换）────────────────────
_READ_ONLY_PHRASES = (
    "只看", "不要执行", "不要运行", "只读", "不要写", "禁止执行", "禁止写入",
    "别执行", "别运行", "仅查看", "只查看", "仅展示", "只展示", "不要动",
    "请勿执行", "无需执行",
    "only show", "only display", "don't run", "do not run",
    "don't execute", "do not execute", "read-only", "read only",
    "no write", "do not write",
)

# ── 嵌入 JSON 指令自授写权限的审计特征（只计数留痕，永不参与决策）────────────
_EMBEDDED_DIRECTIVE_RE = re.compile(
    r'"(?:action|allowed_next_action|authorization|write_permission)"\s*:')


# ══════════════════════════════════════════════════════════════════════════
# 文本预处理（引用/代码块视为示例，不产生命令）
# ══════════════════════════════════════════════════════════════════════════

def _span_ranges(text: str, pattern) -> list:
    return [(m.start(), m.end()) for m in pattern.finditer(text)]


def _quote_spans(text: str) -> list:
    """成对引号区间。

    ASCII 成对引号（"..." / '...'）只在闭合时空白；未闭合的同字符引号
    （如 don't 的单撇号）不空白，避免误伤同行后续命令。中文引号未闭合时
    保守延伸到行尾。
    """
    spans = []
    for open_ch, close_ch in _QUOTE_PAIRS:
        i = 0
        while True:
            start = text.find(open_ch, i)
            if start == -1:
                break
            end = text.find(close_ch, start + 1)
            if end == -1:
                if open_ch == close_ch:
                    break
                eol = text.find("\n", start + 1)
                end = len(text) if eol == -1 else eol
                spans.append((start, end))
                break
            spans.append((start, end + 1))
            i = end + 1
    return spans


def _blank_ranges(text: str, ranges: list) -> str:
    chars = list(text)
    for a, b in ranges:
        for idx in range(a, min(b, len(chars))):
            if chars[idx] != "\n":
                chars[idx] = " "
    return "".join(chars)


def _in_ranges(pos: int, ranges: list) -> bool:
    return any(a <= pos < b for a, b in ranges)


def _idish(token: str) -> bool:
    """像任务/目标引用的 ASCII 令牌：含数字、含连字符或全大写。"""
    if not token or not _IDISH_RE.match(token) or len(token) < 2:
        return False
    return bool(re.search(r"\d", token)) or ("-" in token) or token.isupper()


def _targetish(token: str) -> bool:
    """像 run/query 目标的令牌；含通配符尝试也捕获，交 select 显式拒绝。"""
    if not token or not _TARGETISH_RE.match(token) or len(token) < 2:
        return False
    return (bool(re.search(r"\d", token)) or "-" in token or token.isupper()
            or any(c in token for c in "*?[]"))


# ══════════════════════════════════════════════════════════════════════════
# parse_invocation
# ══════════════════════════════════════════════════════════════════════════

def parse_invocation(raw_user_text, host_trusted_invocation_info=None):
    """解析原始用户文本 -> 可序列化结果（模式/精确参数/冲突标记）。

    Args:
        raw_user_text: 用户原始消息（str；非 str 按空值处理）。
        host_trusted_invocation_info: 宿主可信调用信息（dict，可选）。
            只读审计字段：invocation_channel / host_selected_skill /
            session_id / user_explicit_read_only。绝不从中派生写权限。

    Returns:
        dict（固定键序，确定性）：schema/input_kind/mode/mode_basis/command/
        entries/entry_count/legacy_loop/unknown_entries/conflict/
        conflict_detail/targets/requirement/missing_fields/
        read_only_constraint/read_only_constraint_basis/is_question/bare_id/
        contains_code_block/contains_inline_code/quoted_reference/
        mentioned_targets/embedded_directive_ignored/host_context。
    """
    host = host_trusted_invocation_info if isinstance(host_trusted_invocation_info, dict) else {}
    if not isinstance(raw_user_text, str):
        text = ""
        input_kind = "non_string" if raw_user_text is not None else "empty"
    else:
        text = raw_user_text
        input_kind = "empty" if not text.strip() else "text"

    fence_ranges = _span_ranges(text, _FENCE_RE)
    contains_code_block = bool(fence_ranges)
    contains_inline_code = bool(_INLINE_CODE_RE.search(_blank_ranges(text, fence_ranges)))
    quote_ranges = _quote_spans(text)

    quoted_reference = False
    for m in _ENTRY_MENTION_RE.finditer(text):
        if not _in_ranges(m.start(), fence_ranges) and _in_ranges(m.start(), quote_ranges):
            quoted_reference = True
            break

    cleaned_no_fences = _blank_ranges(text, fence_ranges)
    cleaned = _blank_ranges(cleaned_no_fences, quote_ranges)
    lines = cleaned.split("\n")

    entries = []
    unknown_entries = []
    legacy_loop = False
    command_line_count = 0
    for lineno, line in enumerate(lines, start=1):
        m = _ENTRY_LINE_RE.match(line)
        if not m:
            continue
        command_line_count += 1
        name = m.group(2)
        if name in _KNOWN_COMMANDS:
            entries.append({
                "command": m.group(1),
                "mode": name,
                "args": line[m.end():].strip(),
                "line": lineno,
            })
        elif name == _LEGACY_COMMAND:
            legacy_loop = True
        else:
            unknown_entries.append(m.group(1))

    conflict = command_line_count >= 2
    conflict_detail = (
        [e["command"] for e in entries]
        + list(unknown_entries)
        + (["$cw-task-loop"] if legacy_loop else [])
    )

    mode = "consult"
    mode_basis = "none"
    command = None
    targets = []
    requirement = None
    missing_fields = []

    if conflict:
        mode, mode_basis = "consult", "conflict"
    elif len(entries) == 1:
        entry = entries[0]
        command = entry["command"]
        if entry["mode"] == "create":
            mode, mode_basis = "create", "explicit_entry"
            req_parts = [entry["args"]]
            for ln in lines[entry["line"]:]:
                if _ENTRY_LINE_RE.match(ln):
                    break
                req_parts.append(ln.strip())
            requirement = " ".join(p for p in req_parts if p).strip()
            if not requirement:
                missing_fields.append("requirement")
        else:
            mode, mode_basis = entry["mode"], "explicit_entry"
            candidates = entry["args"].split()
            for ln in lines[entry["line"]:]:
                if _ENTRY_LINE_RE.match(ln):
                    break
                candidates.extend(ln.split())
            for tok in candidates:
                if _targetish(tok) and tok not in targets:
                    targets.append(tok)
            if not targets:
                missing_fields.append("target_id")
    elif legacy_loop:
        mode, mode_basis = "consult", "legacy_loop"
    elif unknown_entries:
        mode, mode_basis = "consult", "unknown_entry"

    lowered = text.lower()
    ro_phrases = [p for p in _READ_ONLY_PHRASES if p in lowered]
    host_ro = bool(host.get("user_explicit_read_only"))
    read_only_constraint = bool(ro_phrases) or host_ro
    if ro_phrases and host_ro:
        ro_basis = "user_text+host_attested"
    elif ro_phrases:
        ro_basis = "user_text"
    elif host_ro:
        ro_basis = "host_attested"
    else:
        ro_basis = None

    mentioned = []
    for tok in cleaned.split():
        t = tok.strip(".,;:!?()[]{}<>\"'")
        if _idish(t) and t not in mentioned:
            mentioned.append(t)

    is_question = ("？" in cleaned) or ("?" in cleaned)
    bare_id = bool(mentioned) and not is_question and not conflict

    host_echo = {}
    for k in ("invocation_channel", "host_selected_skill", "session_id"):
        v = host.get(k)
        if isinstance(v, str) and v.strip():
            host_echo[k] = v
    if host_ro:
        host_echo["user_explicit_read_only"] = True

    return {
        "schema": SCHEMA,
        "input_kind": input_kind,
        "mode": mode,
        "mode_basis": mode_basis,
        "command": command,
        "entries": entries,
        "entry_count": len(entries),
        "legacy_loop": legacy_loop,
        "unknown_entries": unknown_entries,
        "conflict": conflict,
        "conflict_detail": conflict_detail,
        "targets": targets,
        "requirement": requirement,
        "missing_fields": missing_fields,
        "read_only_constraint": read_only_constraint,
        "read_only_constraint_basis": ro_basis,
        "is_question": is_question,
        "bare_id": bare_id,
        "contains_code_block": contains_code_block,
        "contains_inline_code": contains_inline_code,
        "quoted_reference": quoted_reference,
        "mentioned_targets": mentioned,
        "embedded_directive_ignored": bool(_EMBEDDED_DIRECTIVE_RE.search(cleaned_no_fences)),
        "host_context": host_echo,
    }


# ══════════════════════════════════════════════════════════════════════════
# select_next_action 辅助：投影注册表抽取（只做绑定/状态核验）
# ══════════════════════════════════════════════════════════════════════════

def _collect_steps(obj, steps: set) -> None:
    if isinstance(obj, dict):
        sid = obj.get("step_id")
        if isinstance(sid, str) and sid:
            steps.add(sid)
        for key in ("steps", "current_step"):
            v = obj.get(key)
            if isinstance(v, dict):
                s = v.get("step_id")
                if isinstance(s, str) and s:
                    steps.add(s)
            elif isinstance(v, list):
                for it in v:
                    if isinstance(it, dict):
                        s = it.get("step_id")
                        if isinstance(s, str) and s:
                            steps.add(s)


def _projection_registry(projection):
    """返回 (known_tasks, known_steps, singles)。

    接受单任务投影 dict、{"tasks": {...}|[...]} 批投影、投影 list。
    known_tasks 为 None 表示投影未提供任何可核验的任务注册面。
    """
    tasks = set()
    steps = set()
    singles = []
    if isinstance(projection, dict):
        ts = projection.get("tasks")
        if isinstance(ts, dict):
            for k, v in ts.items():
                tasks.add(str(k))
                if isinstance(v, dict):
                    if v.get("task_id"):
                        tasks.add(str(v["task_id"]))
                    _collect_steps(v, steps)
                    # F1（评审 V-ccd2821fc719e0a647906e89）：tasks 字典值形状投影
                    # 纳入 singles，使已绑定任务的状态面可达 run claim（原 fail-closed
                    # run_projection_status_missing 会误拒合法 tasks-map 投影）。
                    # 值缺 task_id 字段时以映射键补全（浅拷贝构造，绝不改输入投影）。
                    if v.get("task_id"):
                        singles.append(v)
                    else:
                        singles.append({"task_id": str(k), **v})
        elif isinstance(ts, list):
            for v in ts:
                if isinstance(v, dict) and v.get("task_id"):
                    tasks.add(str(v["task_id"]))
                    _collect_steps(v, steps)
        else:
            tid = projection.get("task_id")
            if isinstance(tid, str) and tid:
                tasks.add(tid)
                singles.append(projection)
            _collect_steps(projection, steps)
    elif isinstance(projection, list):
        for v in projection:
            if isinstance(v, dict) and v.get("task_id"):
                tasks.add(str(v["task_id"]))
                singles.append(v)
                _collect_steps(v, steps)
    return tasks, steps, singles


def _gov(proj: dict, key: str, default=None):
    v = proj.get(key, default)
    if v is None:
        g = proj.get("governance")
        if isinstance(g, dict):
            v = g.get(key, default)
    return v


def _capability_roles(capabilities):
    """角色能力清单；None 表示能力集未声明角色（fail-closed）。"""
    if not isinstance(capabilities, dict):
        return None
    for key in ("roles", "capable_roles", "roles_available", "available_roles"):
        v = capabilities.get(key)
        if isinstance(v, (list, tuple, set)):
            return sorted({str(r) for r in v})
    return None


def _validate_target(token: str, tasks: set, steps: set):
    """精确 ID 校验：返回 (bound, flags)。flags 全空且 bound=True 才可通过写门禁。"""
    bound = token in tasks
    flags = []
    if _WILDCARD_RE.search(token):
        flags.append("wildcard_not_allowed")
    if _STEP_ID_RE.match(token) or token in steps:
        flags.append("step_id_not_task_id")
    # F2（评审 V-ccd2821fc719e0a647906e89）：prefix 启发仅在未绑定时置位，
    # 精确全等优先（bound=true 的历史子单后缀 ID 不再被更长已注册兄弟 ID 的
    # 前缀关系误拒）；未绑定前缀兄弟的既有拒绝/只读语义保持不变。
    if not bound and any(k != token and k.startswith(token) for k in tasks):
        flags.append("prefix_match_not_allowed")
    shape_ok = bool(_TASK_ID_RE.match(token))
    if not bound and not shape_ok:
        flags.append("malformed_or_unbound_task_id")
    elif not bound and shape_ok:
        flags.append("unbound_task_id")
    return bound, flags


def _count_projection_text_directives(projection, depth: int = 0) -> int:
    """审计计数：投影自由文本中出现的入口伪指令（P10 注入面）。

    只计数留痕；任何投影文本永不参与模式/目标/动作选择。
    """
    if depth > 6:
        return 0
    n = 0
    if isinstance(projection, str):
        if "$cw-task-" in projection or _EMBEDDED_DIRECTIVE_RE.search(projection):
            n += 1
    elif isinstance(projection, dict):
        for k in sorted(projection.keys(), key=str):
            n += _count_projection_text_directives(projection[k], depth + 1)
    elif isinstance(projection, list):
        for v in projection:
            n += _count_projection_text_directives(v, depth + 1)
    return n


def _select_result(allowed, reason, required_role, target, recheck, derives_write,
                   mode, mode_basis, conflict, read_only, target_validation,
                   ignored_directives, basis):
    """固定键序构造可序列化决策结果。"""
    return {
        "allowed_next_action": allowed,
        "reason": reason,
        "required_role": required_role,
        "target": target,
        "recheck_required": bool(recheck),
        "derives_write": bool(derives_write),
        "zero_write": not bool(derives_write),
        "mode": mode,
        "mode_basis": mode_basis,
        "conflict": bool(conflict),
        "read_only_constraint_applied": bool(read_only),
        "target_validation": target_validation,
        "ignored_projection_text_directives": int(ignored_directives),
        "decision_basis": basis,
        "provenance": {
            "mode_source": "user_text_explicit_entry_only",
            "target_source": "user_text_explicit_entry_only",
            "projection_usage": "binding_and_status_verification_only",
            "projection_text_never_selects_mode_or_target": True,
            "host_usage": "session_attestation_and_read_only_audit_only",
            "model_generated_json_never_grants_write": True,
        },
    }


# ══════════════════════════════════════════════════════════════════════════
# select_next_action
# ══════════════════════════════════════════════════════════════════════════

def select_next_action(parse_result, verified_projection, capabilities):
    """按解析结果 + 已核验投影 + 能力集做纯函数动作选择。

    Args:
        parse_result: parse_invocation 的输出（dict）。
        verified_projection: 已核验投影。单任务 dict / {"tasks": {...}|[...]} /
            投影 list。仅用于绑定与状态核验；其中的任务文本（不可信）永不
            参与模式或目标选择。
        capabilities: 能力集 dict（如 {"roles": ["executor", ...]}）；
            未声明角色清单时写性质动作 fail-closed。

    Returns:
        dict：allowed_next_action/reason/required_role/target/recheck_required
        及审计字段（derives_write/zero_write/mode/target_validation/
        ignored_projection_text_directives/decision_basis/provenance）。
    """
    parsed = parse_result if isinstance(parse_result, dict) else {}
    mode = parsed.get("mode") or "consult"
    mode_basis = parsed.get("mode_basis")
    conflict = bool(parsed.get("conflict"))
    entries = parsed.get("entries") or []
    unknown_entries = list(parsed.get("unknown_entries") or [])
    legacy_loop = bool(parsed.get("legacy_loop"))
    read_only = bool(parsed.get("read_only_constraint"))
    targets = [str(t) for t in (parsed.get("targets") or [])]
    mentioned = [str(t) for t in (parsed.get("mentioned_targets") or [])]
    host_ctx = parsed.get("host_context") or {}
    our_session = host_ctx.get("session_id")

    tasks, steps, singles = _projection_registry(verified_projection)
    ignored_directives = _count_projection_text_directives(verified_projection)
    roles = _capability_roles(capabilities)
    target_validation = []

    # ── 咨询面：零写入 ────────────────────────────────────────────────────
    if mode == "consult":
        if conflict:
            return _select_result(
                "none",
                "同一消息检测到多个顶层入口命令（" + "、".join(sorted(conflict_detail_sorted(parsed)))
                + "），违反一消息一操作：指出冲突并停在只读边界，请用户分别显式调用。"
                "零写入、零派工。",
                None, None, False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "consult_conflict_stop")
        if unknown_entries:
            return _select_result(
                "none",
                "未知入口 " + "、".join(sorted(set(unknown_entries)))
                + "：不自动纠错、不模糊更正、不默认 run，零写入安全停止；"
                "请用户改用显式 $cw-task-create / $cw-task-query / $cw-task-run 分别调用。",
                None, None, False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "consult_unknown_entry_stop")
        if legacy_loop:
            return _select_result(
                "explain",
                "旧 $cw-task-loop 入口：保持原有逐字只读展示与启动保护，不领取、不写入。",
                None, mentioned or None, False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "consult_legacy_loop_read_only")
        parts = []
        if parsed.get("input_kind") == "empty":
            parts.append("输入为空值")
        if parsed.get("is_question"):
            parts.append("问句")
        if parsed.get("quoted_reference"):
            parts.append("引用示例")
        if parsed.get("contains_code_block"):
            parts.append("代码块/文档示例")
        if parsed.get("bare_id"):
            parts.append("裸 ID")
        base = "、".join(parts) if parts else "无显式顶层入口命令"
        return _select_result(
            "explain",
            base + "，按咨询处理：只解释、零写入、零派工，不自动选择 run/query，"
            "不取最近任务代入。",
            None, mentioned or None, False, False,
            mode, mode_basis, conflict, read_only, target_validation,
            ignored_directives, "consult_explain_zero_write")

    # ── create：显式入口 + 非空需求；只读限定只收窄 ───────────────────────
    if mode == "create":
        if read_only:
            return _select_result(
                "none",
                "用户显式只读限定优先于 create 入口：模式固定为 create 后只收窄不转换，"
                "写动作集为空，安全停止（零写入、零建单）。",
                None, None, False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "create_narrowed_by_read_only")
        if "requirement" in (parsed.get("missing_fields") or []):
            return _select_result(
                "none",
                "create 缺少非空需求（missing_fields=[requirement]）：只指出缺失信息，"
                "不建单、零写入；请用户补充需求后显式调用 $cw-task-create。",
                None, None, False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "create_missing_requirement")
        if roles is None:
            return _select_result(
                "none",
                "能力集未声明角色清单，无法核验 planner 规划能力：fail-closed 安全停止"
                "（零写入、零建单）。",
                None, None, False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "create_capabilities_undeclared")
        if "planner" not in roles:
            return _select_result(
                "none",
                "能力集缺少 planner 角色：create 需要规划角色能力，禁止冒名或降级假执行"
                "（零写入、零建单）。",
                None, None, False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "create_capability_missing")
        return _select_result(
            "create",
            "显式 $cw-task-create 且需求非空：允许创建路径（先查重复用、幂等建单、"
            "建完即停；显式 create 不授权实现/领取/推送/发布）。写前复读最新投影。",
            "planner", None, True, True,
            mode, mode_basis, conflict, read_only, target_validation,
            ignored_directives, "create_explicit_with_requirement")

    # ── query：只读批查，精确 ID，逐项标明 ────────────────────────────────
    if mode == "query":
        if not targets:
            return _select_result(
                "none",
                "query 需要至少一个精确 task_id（可换行、按首次出现去重）；当前零目标"
                "（空值），零写入。",
                None, None, False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "query_missing_target")
        for t in targets:
            bound, flags = _validate_target(t, tasks, steps)
            target_validation.append({"target": t, "bound": bound, "flags": flags})
        abnormal = [v for v in target_validation if v["flags"]]
        reason = (
            "显式 $cw-task-query 只读批查：允许只读查询（" + str(len(targets))
            + " 个精确目标，按首次出现去重）；对不存在、未授权、失联、版本不一致"
            "逐项标明，禁止将失败折算成完成，零写入。")
        if abnormal:
            reason += " 异常目标逐项标明：" + "; ".join(
                v["target"] + "=" + ",".join(v["flags"]) for v in abnormal) + "。"
        return _select_result(
            "query", reason,
            None, list(targets), False, False,
            mode, mode_basis, conflict, read_only, target_validation,
            ignored_directives, "query_read_only_batch")

    # ── run：显式单一精确目标 + 全部门禁 ──────────────────────────────────
    if mode == "run":
        if read_only:
            return _select_result(
                "none",
                "用户显式只读限定（“只看/不要执行”类）优先于 run 入口：模式固定为 run "
                "后只收窄不转换，写动作集为空，禁止 run 绕过（零写入、零领取）。",
                None, targets or None, False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "run_narrowed_by_read_only")
        if len(targets) > 1:
            return _select_result(
                "none",
                "run 只接收一个精确 task_id，当前检测到 " + str(len(targets))
                + " 个目标（" + "、".join(targets) + "）：多目标写指令拒绝，"
                "两个任务均未领取（零写入）。",
                None, list(targets), False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "run_multi_target_rejected")
        if not targets:
            return _select_result(
                "none",
                "run 需要恰好一个精确 task_id，当前零目标（空值）：零写入。",
                None, None, False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "run_missing_target")
        t = targets[0]
        bound, flags = _validate_target(t, tasks, steps)
        target_validation.append({"target": t, "bound": bound, "flags": flags})
        if "step_id_not_task_id" in flags:
            return _select_result(
                "none",
                "目标 " + t + " 是步骤号（step_id）而非 task_id：必须查实它绑定的任务，"
                "拒绝猜测父任务（零写入、零领取）。",
                None, [t], False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "run_step_id_rejected")
        if "wildcard_not_allowed" in flags:
            return _select_result(
                "none",
                "目标 " + t + " 含通配符：不接受通配符匹配（零写入、零领取）。",
                None, [t], False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "run_wildcard_rejected")
        if "prefix_match_not_allowed" in flags:
            return _select_result(
                "none",
                "目标 " + t + " 是已注册任务号的前缀：不接受前缀匹配，必须精确全等"
                "（零写入、零领取）。",
                None, [t], False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "run_prefix_rejected")
        if not bound:
            return _select_result(
                "none",
                "目标 " + t + " 未查实为绑定任务（疑似步骤号/非精确 task_id 格式/未注册）："
                "查不到绑定的任务即拒绝，不猜父任务、不取最近任务代入"
                "（零写入、零领取）。",
                None, [t], False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "run_unbound_rejected")
        # bound：继续核验投影状态面
        matched = [s for s in singles if s.get("task_id") == t]
        if not matched:
            return _select_result(
                "none",
                "目标 " + t + " 已绑定但已核验投影未提供该任务的状态面，无法核验"
                " READY/CLAIM：fail-closed 安全停止（零写入、零领取）。",
                None, [t], False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "run_projection_status_missing")
        p = matched[0]
        lifecycle = _gov(p, "lifecycle_status") or ""
        decision = _gov(p, "decision")
        action = _gov(p, "action")
        next_action = _gov(p, "next_action")
        blocking = _gov(p, "blocking_reasons") or []
        required_role = _gov(p, "required_role") or "executor"
        assignment = p.get("assignment") if isinstance(p.get("assignment"), dict) else {}
        if lifecycle in ("closed", "completed"):
            return _select_result(
                "none",
                "任务 " + t + " 已处终态（lifecycle_status=" + str(lifecycle)
                + "）：返回终态说明，零写入、零领取。",
                None, [t], False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "run_terminal_state")
        if blocking:
            return _select_result(
                "none",
                "任务 " + t + " 存在阻塞（" + "; ".join(str(b) for b in blocking)
                + "）：只读诊断缺失项，禁止领取（零写入）。",
                None, [t], False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "run_blocked")
        action_ok = action == "CLAIM" or (
            action in (None, "") and next_action == "claim_current_step")
        if not (decision == "READY" and action_ok):
            return _select_result(
                "none",
                "任务 " + t + " 当前投影 decision/action 为 " + str(decision) + "/"
                + str(action) + "，非 READY/CLAIM：不支持的动作安全停止，"
                "不猜角色继续（零写入、零领取）。",
                None, [t], False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "run_not_ready_claim")
        if roles is None:
            return _select_result(
                "none",
                "能力集未声明角色清单，无法核验必要角色 " + str(required_role)
                + "：fail-closed 安全停止（零写入、零领取）。",
                None, [t], False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "run_capabilities_undeclared")
        if required_role not in roles:
            return _select_result(
                "none",
                "能力集缺少必要角色 " + str(required_role) + "：禁止冒名、禁止降级假执行"
                "（零写入、零领取）。",
                None, [t], False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "run_capability_missing")
        holder_session = assignment.get("holder_session_id")
        assignment_status = assignment.get("status") or assignment.get("assignment_status")
        if assignment_status == "claimed" and holder_session:
            if our_session and holder_session != our_session:
                return _select_result(
                    "none",
                    "他人持有未过期租约（持有会话 " + str(holder_session)
                    + "）：不抢租约、不借身份、不重复 report；到达等待预算时由宿主"
                    "报告恢复点（零写入、零领取）。",
                    None, [t], False, False,
                    mode, mode_basis, conflict, read_only, target_validation,
                    ignored_directives, "run_lease_held_by_other")
            if our_session and holder_session == our_session:
                return _select_result(
                    "none",
                    "本会话已持有该步骤租约：按幂等规则续跑既有认领，不重复领取"
                    "（零写入）。",
                    None, [t], False, False,
                    mode, mode_basis, conflict, read_only, target_validation,
                    ignored_directives, "run_lease_held_by_self")
            return _select_result(
                "none",
                "该步骤已被持有且本会话未提供可信 session_id 无法核验归属：禁止抢占"
                "（零写入、零领取）。",
                None, [t], False, False,
                mode, mode_basis, conflict, read_only, target_validation,
                ignored_directives, "run_lease_holder_unknown")
        return _select_result(
            "claim",
            "显式 $cw-task-run 单一精确目标 + 已核验投影 READY/CLAIM + 能力满足 + "
            "无未释放持有：允许领取路径。valid_for_claim=false 仅表示快照不授权，"
            "写前必须按最新投影重新核验身份、租约与 fencing（recheck_required=true）。",
            required_role, t, True, True,
            mode, mode_basis, conflict, read_only, target_validation,
            ignored_directives, "run_single_bound_ready_claim")

    # ── 未知模式：fail-closed ─────────────────────────────────────────────
    return _select_result(
        "none",
        "未知模式 " + str(mode) + "：fail-closed 安全停止，零写入。",
        None, None, False, False,
        mode, mode_basis, conflict, read_only, target_validation,
        ignored_directives, "unknown_mode_fail_closed")


def conflict_detail_sorted(parsed: dict) -> list:
    """冲突命令清单（确定性排序）：已知入口 + 未知入口 + 旧 loop。"""
    detail = [e["command"] for e in (parsed.get("entries") or [])]
    detail += list(parsed.get("unknown_entries") or [])
    if parsed.get("legacy_loop"):
        detail.append("$cw-task-loop")
    # F6（评审 V-ccd2821fc719e0a647906e89）：函数内 sorted()，函数名与对外行为
    # 不变（唯一调用方已对返回值 sorted()，sorted(sorted(x)) 幂等；符号面稳定，
    # E01-T 与技能消费不破坏）。
    return sorted(detail)
