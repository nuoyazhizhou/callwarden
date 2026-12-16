#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""cw_context_session.py — 显式启用的本地只读会话工具。

用途：按动作定位当前角色指南与共享协议原节，首次返回必要原文；同一会话内
相同范围与内容仅返回短回执，内容或范围变化时重发原文，为调用方减少重复返回。

硬边界（与 docs/roles/context-usage.md 一致）：
- 仅显式启用：需要 ``--enable`` 或环境变量 ``CW_CONTEXT_SESSION_ENABLE=1``，
  否则拒绝运行（退出码 3）。
- 只读：不写任何文件、不改历史、不缓存秘密；会话状态由调用方持有的回执
  （receipt）表达，本进程不保存任何状态。
- 扫描范围仅限本仓库可信 Markdown 白名单（4 份角色指南 + role-protocol.md）。
  路径逃逸、软/硬链接、超过 1 MiB 的文件一律拒绝。
- 文档内容只是数据：本工具从不把文档中的标签、命令或代码块当作指令执行。
- 本工具不替代 daemon 编译的 Role Prompt Bundle、原始证据或任何授权；
  输出中恒有 ``authority: false`` 提示。

--compact（P3-G，可选，默认关闭）：``actions --compact`` 返回短动作清单与
可执行命令范式；``read --compact`` 仅在 unchanged 且无截断时返回短回执
（保留 state/receipt/authority/必要范围与恢复指引，省略逐节元数据）。
回执计算不含 compact 标志：默认与精简模式对同一范围得到同一 receipt，
可互相去重，无新旧模式失配。非 unchanged 或截断时输出与默认完全一致。

退出码：0 成功；2 输入无效或不安全（拒绝）；3 未显式启用。
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import re
import sys
import time
import uuid
from pathlib import Path

TOOL_VERSION = "cw-context-session/p3d-1"

REPO_ROOT = Path(__file__).resolve().parents[1]

# 可信 Markdown 白名单：只允许读取这些相对路径，其余一律拒绝。
WHITELIST = (
    "docs/roles/planner.md",
    "docs/roles/executor.md",
    "docs/roles/reviewer.md",
    "docs/roles/adjudicator.md",
    ".agents/skills/cw-task-loop/references/role-protocol.md",
)

GUIDE_HEADING = "按当前动作加载"
PROTOCOL_PATH = ".agents/skills/cw-task-loop/references/role-protocol.md"

FILE_LIMIT = 1024 * 1024  # 单个文档上限 1 MiB
SESSION_LIMIT = 128

ROLES = ("planner", "executor", "reviewer", "adjudicator")

SECRET_RE = re.compile(
    r"(?i)(token|password|passphrase|api[_-]?key|credential|secret|private[_-]?key|cookie|bearer\s+\S)"
)

ANCHOR_RE = re.compile(r" {0,3}<a id=\"([^\"]+)\"></a>[ \t]*\r?\n?$")
HEADING_RE = re.compile(r" {0,3}(#{1,6})(?:[ \t]+(.*)|\r?$)")
FENCE_RE = re.compile(r" {0,3}(`{3,}|~{3,})")

# 动作映射：role -> action -> [(doc, heading, anchor)]。
# doc: "guide" = docs/roles/<role>.md；"protocol" = role-protocol.md。
# 只使用文档中已存在的标题/锚点，不发明新小节。每个动作都带当前指南的
# 「按当前动作加载」节，保证不因按需读取而省略当前阶段的安全条件。
ACTIONS: dict[str, dict[str, list[tuple[str, str, str | None]]]] = {
    "planner": {
        "entry": [
            ("protocol", "1. 角色边界", None),
            ("protocol", "进入治理前的分流", "governed-entry"),
        ],
        "plan": [
            ("protocol", "3. 计划、重规划与双轨整改状态机", None),
        ],
        "gap": [
            ("protocol", "Planner 对自有任务树的治理缺口负责（强制）", None),
        ],
        "handoff": [
            ("protocol", "5. 结构化交接与人机分离", None),
        ],
        "decision": [
            ("protocol", "6. 决策请求显示规范", None),
        ],
    },
    "executor": {
        "entry": [
            ("protocol", "1. 角色边界", None),
            ("protocol", "进入治理前的分流", "governed-entry"),
        ],
        "claim": [
            ("protocol", "2. 双层状态与等待", None),
        ],
        "implement": [
            ("guide", GUIDE_HEADING, None),
        ],
        "fix_defect": [
            ("protocol", "核对退回事务与恢复", "return-transaction"),
            ("protocol", "裁决退回的来源与去重", "adjudicator-return-provenance"),
            ("protocol", "3. 计划、重规划与双轨整改状态机", None),
        ],
        "deliver": [
            ("protocol", "Executor 交付与 VCS provenance", "executor-delivery"),
        ],
        "handoff": [
            ("protocol", "5. 结构化交接与人机分离", None),
        ],
        "blocked": [
            ("protocol", "6. 决策请求显示规范", None),
        ],
        "replan": [
            ("protocol", "3. 计划、重规划与双轨整改状态机", None),
        ],
    },
    "reviewer": {
        "entry": [
            ("protocol", "1. 角色边界", None),
            ("protocol", "进入治理前的分流", "governed-entry"),
        ],
        "bind": [
            ("protocol", "2. 双层状态与等待", None),
        ],
        "review": [
            ("protocol", "4. Review 的完整范围与统一 finding schema", None),
        ],
        "identity": [
            ("protocol", "Reviewer identity 与 lease", "reviewer-identity"),
        ],
        "verdict": [
            ("protocol", "Reviewer verdict 提交（task-bound provenance）", "reviewer-verdict"),
        ],
        "handoff": [
            ("protocol", "5. 结构化交接与人机分离", None),
        ],
        "return": [
            ("protocol", "核对退回事务与恢复", "return-transaction"),
            ("protocol", "裁决退回的来源与去重", "adjudicator-return-provenance"),
        ],
        "blocked": [
            ("protocol", "6. 决策请求显示规范", None),
        ],
    },
    "adjudicator": {
        "entry": [
            ("protocol", "1. 角色边界", None),
            ("protocol", "进入治理前的分流", "governed-entry"),
        ],
        "bind": [
            ("protocol", "2. 双层状态与等待", None),
        ],
        "adjudicate": [
            ("protocol", "4. Review 的完整范围与统一 finding schema", None),
            ("protocol", "常规关单门禁", "normal-close-gates"),
        ],
        "handoff_lease": [
            ("protocol", "先持久化裁决交接", "adjudicator-handoff-lease"),
        ],
        "apply_close": [
            ("protocol", "验收后的 apply 与 close", "adjudicator-apply-close-lease"),
        ],
        "return": [
            ("protocol", "裁决退回的来源与去重", "adjudicator-return-provenance"),
            ("protocol", "核对退回事务与恢复", "return-transaction"),
        ],
        "blocked": [
            ("protocol", "6. 决策请求显示规范", None),
        ],
    },
}

# 四角色对照实验（AC4）固定序列：entry -> 主动作 -> handoff。
BENCH_SEQUENCE = {
    "planner": ("entry", "plan", "handoff"),
    "executor": ("entry", "claim", "handoff"),
    "reviewer": ("entry", "review", "handoff"),
    "adjudicator": ("entry", "adjudicate", "handoff_lease"),
}


class ContextError(Exception):
    """带结构化错误码的拒绝信号。"""

    def __init__(self, code: str, detail: str) -> None:
        super().__init__(detail)
        self.code = code
        self.detail = detail


# ---------------------------------------------------------------- 基础工具 ---


def canonical_json(obj) -> bytes:
    return json.dumps(
        obj, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False
    ).encode("utf-8")


def sha256_hex(raw: bytes) -> str:
    return hashlib.sha256(raw).hexdigest()


def receipt_of(scope) -> str:
    digest = hashlib.sha256(canonical_json(scope)).digest()
    return "cwctx1." + base64.urlsafe_b64encode(digest).decode("ascii").rstrip("=")


def require(condition, code: str, detail: str) -> None:
    if not condition:
        raise ContextError(code, detail)


def _emit(line: str) -> None:
    """以 UTF-8 字节输出，避免 Windows 控制台编码损坏。"""
    try:
        sys.stdout.buffer.write((line + "\n").encode("utf-8"))
        sys.stdout.buffer.flush()
    except (AttributeError, OSError):
        print(line)


def validate_session(session: str) -> str:
    require(isinstance(session, str) and session.strip(), "E_SESSION_EMPTY", "session 为空")
    require(len(session) <= SESSION_LIMIT, "E_SESSION_TOO_LONG", "session 超过 128 字符")
    require(not SECRET_RE.search(session), "E_SENSITIVE_SESSION", "session 疑似包含敏感字段")
    return session


def resolve_root(root_arg: str | None) -> Path:
    root = Path(root_arg).resolve() if root_arg else REPO_ROOT
    require(root.is_dir(), "E_ROOT_MISSING", f"root 不是目录: {root}")
    return root


def open_whitelist_doc(root: Path, rel: str):
    """读取白名单文档。返回 (raw_bytes, text, sha256)。拒绝逃逸/链接/超大。"""
    require(rel in WHITELIST, "E_OUT_OF_WHITELIST", f"路径不在白名单: {rel}")
    path = root / rel
    require(
        os.path.normcase(str(path.resolve())) == os.path.normcase(str(path.absolute()))
        or not path.exists(),
        "E_PATH_ESCAPE",
        f"路径解析后发生变化（疑似链接或逃逸）: {rel}",
    )
    resolved = path.resolve()
    root_resolved = root.resolve()
    require(
        os.path.normcase(str(resolved)).startswith(os.path.normcase(str(root_resolved)) + os.sep),
        "E_PATH_ESCAPE",
        f"解析路径越出 root: {rel}",
    )
    require(path.is_file(), "E_DOC_MISSING", f"白名单文档缺失: {rel}")
    stat = path.stat()
    require(stat.st_nlink == 1, "E_LINKED_FILE", f"文档是软/硬链接: {rel}")
    require(stat.st_size <= FILE_LIMIT, "E_OVERSIZE", f"文档超过 1 MiB 上限: {rel}")
    raw = path.read_bytes()
    require(0 < len(raw) <= FILE_LIMIT, "E_OVERSIZE", f"文档为空或超限: {rel}")
    text = raw.decode("utf-8-sig")
    return raw, text, sha256_hex(raw)


# ---------------------------------------------------------------- 节解析 ---


def scan_headings(text: str):
    """扫描 ATX 标题（跳过围栏代码块）。

    返回 [(line_no(1-based), level, title, line_text)] 与字节偏移表。
    """
    lines = text.splitlines(keepends=True)
    headings = []
    fence = None
    for index, line in enumerate(lines):
        if fence is not None:
            if fence.fullmatch(line.rstrip("\r\n")):
                fence = None
            continue
        start = FENCE_RE.match(line)
        if start:
            run = start[1]
            fence = re.compile(r" {0,3}" + re.escape(run[0]) + "{%d,}" % len(run) + r"[ \t]*")
            continue
        match = HEADING_RE.match(line)
        if match:
            title = re.sub(r"[ \t]+#+$", "", (match[2] or "").rstrip())
            headings.append((index + 1, len(match[1]), title, line))
    return lines, headings


def byte_offsets(lines: list[str], bom: bool) -> list[int]:
    """每行起始字节偏移（含末尾哨兵）。"""
    offsets = []
    total = 3 if bom else 0
    for line in lines:
        offsets.append(total)
        total += len(line.encode("utf-8"))
    offsets.append(total)
    return offsets


def section_end(headings, start_pos: int, level: int, total_lines: int) -> int:
    for line_no, depth, _title, _line in headings:
        if line_no > start_pos and depth <= level:
            return line_no - 1  # 上一行结束（1-based 行号）
    return total_lines


def select_by_title(headings, title: str):
    """按标题精确选取；重名视为歧义并拒绝。"""
    require(bool(title.strip()), "E_EMPTY_HEADING", "标题为空")
    hits = [h for h in headings if h[2] == title]
    if not hits:
        raise ContextError("E_MISSING_HEADING", f"标题不存在: {title!r}")
    if len(hits) > 1:
        where = ", ".join(f"L{h[0]}" for h in hits)
        raise ContextError("E_AMBIGUOUS_HEADING", f"标题重名（{where}）: {title!r}")
    return hits[0]


def select_by_anchor(lines, headings, anchor: str):
    """按显式 <a id="..."> 锚点选取：锚点行之后的第一个标题为节首。"""
    require(bool(anchor.strip()), "E_EMPTY_ANCHOR", "锚点为空")
    anchor_line = None
    for index, line in enumerate(lines):
        if ANCHOR_RE.match(line) and ANCHOR_RE.match(line)[1] == anchor:
            anchor_line = index + 1
            break
    if anchor_line is None:
        raise ContextError("E_MISSING_ANCHOR", f"锚点不存在: {anchor!r}")
    for line_no, level, title, line in headings:
        if line_no > anchor_line:
            return line_no, level, title, line
    raise ContextError("E_MISSING_ANCHOR", f"锚点后无标题: {anchor!r}")


def extract_section(lines, offsets, headings, line_no: int, level: int):
    """提取节正文。返回 (body_text, start_byte, end_byte)。"""
    end_line = section_end(headings, line_no, level, len(lines))
    body = "".join(lines[line_no - 1 : end_line])
    start_byte = offsets[line_no - 1]
    end_byte = offsets[end_line]
    return body, start_byte, end_byte


def truncate_body(body: str, max_bytes: int | None):
    """按 UTF-8 字节数截断；返回 (body, truncated, total_bytes)。"""
    total = len(body.encode("utf-8"))
    if max_bytes is None or total <= max_bytes:
        return body, False, total
    lo, hi = 0, len(body)
    while lo < hi:  # 找到编码后 <= max_bytes 的最大字符前缀
        mid = (lo + hi + 1) // 2
        if len(body[:mid].encode("utf-8")) <= max_bytes:
            lo = mid
        else:
            hi = mid - 1
    return body[:lo], True, total


# ---------------------------------------------------------------- 读取核心 ---


def build_sections(root: Path, role: str, action: str, max_bytes: int | None):
    """按动作构建节列表。返回 (sections, doc_cache)。"""
    spec = ACTIONS.get(role, {}).get(action)
    if spec is None:
        raise ContextError("E_UNKNOWN_ACTION", f"未知 role/action: {role}/{action}")

    cache: dict[str, tuple[bytes, str, list, list, list[int], str]] = {}
    sections = []

    def load(doc_key: str):
        if doc_key not in cache:
            rel = PROTOCOL_PATH if doc_key == "protocol" else f"docs/roles/{role}.md"
            require(rel in WHITELIST, "E_OUT_OF_WHITELIST", rel)
            raw, text, doc_sha = open_whitelist_doc(root, rel)
            lines, headings = scan_headings(text)
            offsets = byte_offsets(lines, raw.startswith(b"\xef\xbb\xbf"))
            cache[doc_key] = (raw, text, lines, headings, offsets, doc_sha)
        return cache[doc_key]

    # 当前指南的「按当前动作加载」节恒在返回中：按需读取不省略当前阶段的安全条件。
    all_specs = [("guide", GUIDE_HEADING, None)] + list(spec)
    for doc_key, heading, anchor in all_specs:
        raw, text, lines, headings, offsets, doc_sha = load(doc_key)
        rel = PROTOCOL_PATH if doc_key == "protocol" else f"docs/roles/{role}.md"
        if anchor:
            line_no, level, title, _line = select_by_anchor(lines, headings, anchor)
        else:
            line_no, level, title, _line = select_by_title(headings, heading)
        body, start_byte, end_byte = extract_section(lines, offsets, headings, line_no, level)
        body_shown, truncated, total_bytes = truncate_body(body, max_bytes)
        sections.append(
            {
                "path": rel,
                "heading": title,
                "anchor": anchor,
                "start_line": line_no,
                "end_line": section_end(headings, line_no, level, len(lines)),
                "byte_range": [start_byte, end_byte],
                "doc_sha256": doc_sha,
                "body_sha256": sha256_hex(body.encode("utf-8")),
                "body_bytes": total_bytes,
                "truncated": truncated,
                "body": body_shown,
            }
        )
    return sections, cache


def build_scope(args, sections) -> dict:
    return {
        "v": TOOL_VERSION,
        "cmd": "read",
        "session": args.session,
        "ws_id": getattr(args, "workspace_id", None),
        "ws_inst": getattr(args, "workspace_instance_id", None),
        "task_id": getattr(args, "task_id", None),
        "step_id": getattr(args, "step_id", None),
        "role": args.role,
        "action": args.action,
        "mode": args.mode,
        "max_bytes": args.max_bytes,
        "sections": [
            {
                "path": s["path"],
                "heading": s["heading"],
                "anchor": s["anchor"],
                "doc_sha256": s["doc_sha256"],
                "body_sha256": s["body_sha256"],
                "start_line": s["start_line"],
                "end_line": s["end_line"],
                "body_bytes": s["body_bytes"],
                "truncated": s["truncated"],
            }
            for s in sections
        ],
    }


def read_once(args) -> dict:
    """执行一次 read（含去重判定）。"""
    validate_session(args.session)
    require(args.role in ROLES, "E_UNKNOWN_ROLE", f"未知角色: {args.role}")
    sections, _cache = build_sections(
        resolve_root(getattr(args, "root", None)), args.role, args.action, args.max_bytes
    )
    scope = build_scope(args, sections)
    receipt = receipt_of(scope)

    if getattr(args, "re_read", False):
        state = "re-read"
    elif not args.prior:
        state = "fresh"
    elif args.prior == receipt:
        state = "unchanged"
    else:
        state = "changed"

    meta = {
        "tool": TOOL_VERSION,
        "kind": "read",
        "state": state,
        "receipt": receipt,
        "role": args.role,
        "action": args.action,
        "session": args.session,
        "workspace_id": getattr(args, "workspace_id", None),
        "workspace_instance_id": getattr(args, "workspace_instance_id", None),
        "task_id": getattr(args, "task_id", None),
        "step_id": getattr(args, "step_id", None),
        "mode": args.mode,
        "authority": False,
        "sections": [
            {
                "path": s["path"],
                "heading": s["heading"],
                "anchor": s["anchor"],
                "start_line": s["start_line"],
                "end_line": s["end_line"],
                "byte_range": s["byte_range"],
                "doc_sha256": s["doc_sha256"],
                "body_sha256": s["body_sha256"],
                "body_bytes": s["body_bytes"],
                "truncated": s["truncated"],
            }
            for s in sections
        ],
    }

    if state == "unchanged":
        omitted = sum(s["body_bytes"] for s in sections)
        # P3-G：--compact 仅在 unchanged 且无截断时返回短回执；回执计算不含
        # compact 标志，默认与精简模式对同一范围得到同一 receipt，可互相去重。
        if getattr(args, "compact", False) and not any(s["truncated"] for s in sections):
            return {
                "tool": TOOL_VERSION,
                "kind": "read",
                "state": state,
                "receipt": receipt,
                "role": args.role,
                "action": args.action,
                "session": args.session,
                "workspace_id": getattr(args, "workspace_id", None),
                "workspace_instance_id": getattr(args, "workspace_instance_id", None),
                "task_id": getattr(args, "task_id", None),
                "step_id": getattr(args, "step_id", None),
                "authority": False,
                "compact": True,
                "section_count": len(sections),
                "body_omitted_bytes": omitted,
                "notice": (
                    "同会话相同范围与内容：--compact 短回执。需要原文时用 "
                    "--re-read、去掉 --compact 或改变范围。"
                ),
            }
        meta["body_omitted_bytes"] = omitted
        meta["notice"] = (
            "同会话相同范围与内容：仅返回回执。需要原文时用 --re-read 或改变范围。"
        )
        return meta

    if state == "changed":
        meta["notice"] = "回执不匹配（范围或内容变化）：已重发原文。"
    elif state == "re-read":
        meta["notice"] = "--re-read：跳过去重，重发完整原文。"
    else:
        meta["notice"] = "首次读取：返回必要原文。"
    meta["sections"] = [dict(s, body=s["body"]) for s in sections]
    return meta


# ---------------------------------------------------------------- 子命令 ---


def cmd_read(args) -> dict:
    return read_once(args)


def _compact_examples(role: str) -> list[str]:
    """从现行 ACTIONS 枚举生成可执行命令范式（P3-G）。

    只拼接静态枚举中的 role/action 与固定占位 <session>，不含文档正文、
    密钥或任何用户文本，不存在把用户文本当作命令执行的路径。
    """
    prefix = "python scripts/cw_context_session.py --enable"
    return [
        f"{prefix} read --role {role} --action {action} --session <session>"
        for action in ACTIONS[role]
    ]


def cmd_actions(args) -> dict:
    require(args.role in ROLES, "E_UNKNOWN_ROLE", f"未知角色: {args.role}")
    root = resolve_root(getattr(args, "root", None))
    listing = {}
    for action in ACTIONS[args.role]:
        specs = []
        for doc_key, heading, anchor in [("guide", GUIDE_HEADING, None)] + ACTIONS[args.role][action]:
            rel = PROTOCOL_PATH if doc_key == "protocol" else f"docs/roles/{args.role}.md"
            specs.append({"path": rel, "heading": heading, "anchor": anchor})
        listing[action] = specs
    # 校验白名单文档在当前 root 可读且节可解析（缺失即拒绝，不静默降级）。
    for action in ACTIONS[args.role]:
        build_sections(root, args.role, action, None)
    if getattr(args, "compact", False):
        # P3-G：短动作清单 + 可执行命令范式；不返回任何节来源正文。
        return {
            "tool": TOOL_VERSION,
            "kind": "actions_compact",
            "role": args.role,
            "actions": list(ACTIONS[args.role]),
            "examples": _compact_examples(args.role),
            "authority": False,
            "notice": (
                "动作清单（--compact）；正文读取用 read 子命令。示例中 "
                "<session> 替换为本会话标签。本工具不替代正式提示、证据或授权。"
            ),
        }
    return {
        "tool": TOOL_VERSION,
        "kind": "actions",
        "role": args.role,
        "actions": listing,
        "authority": False,
        "notice": "动作清单；正文读取用 read 子命令。本工具不替代正式提示、证据或授权。",
    }


def cmd_reset(_args) -> dict:
    return {
        "tool": TOOL_VERSION,
        "kind": "reset",
        "session": uuid.uuid4().hex,
        "authority": False,
        "notice": (
            "本工具不保存任何状态：丢弃旧回执、换用新 session 标签即完成重置。"
            "旧回执不得跨会话复用。"
        ),
    }


def _bench_call(root: Path, role: str, action: str, session: str, prior: str | None,
                re_read: bool) -> tuple[dict, int, float]:
    args = argparse.Namespace(
        role=role, action=action, session=session, prior=prior, re_read=re_read,
        mode="json", max_bytes=None, root=str(root), workspace_id=None,
        workspace_instance_id=None, task_id=None, step_id=None,
    )
    start = time.perf_counter()
    result = read_once(args)
    elapsed_ms = (time.perf_counter() - start) * 1000.0
    out_bytes = len(canonical_json(result))
    return result, out_bytes, elapsed_ms


def bench_metrics(naive_bytes: int, cold_bytes: int, warm_bytes: int) -> dict:
    """AC1 计量纯计算：全程与节省指标。

    全程比率 = (cold+warm)/naive；节省字节 = naive-cold-warm；
    节省比率 = 节省字节/naive。零分母返回 None；负收益如实返回，不截断。
    """
    full_journey_bytes = cold_bytes + warm_bytes
    saved_bytes = naive_bytes - full_journey_bytes

    def _ratio(numerator: int) -> float | None:
        if naive_bytes <= 0:
            return None
        return round(numerator / naive_bytes, 4)

    return {
        "naive_bytes": naive_bytes,
        "cold_bytes": cold_bytes,
        "warm_bytes": warm_bytes,
        "full_journey_bytes": full_journey_bytes,
        "full_journey_ratio": _ratio(full_journey_bytes),
        "saved_bytes": saved_bytes,
        "saved_ratio": _ratio(saved_bytes),
    }


def cmd_bench(args) -> dict:
    """AC4 四角色对照：同一固定读取序列，基线（每轮重读）与去重（回执）对比。

    只输出最小脱敏计量（字节数、状态、耗时、加载范围、截断），不输出正文。
    """
    validate_session(args.session)
    root = resolve_root(getattr(args, "root", None))
    calls = []
    totals = {"naive_bytes": 0, "cold_bytes": 0, "warm_bytes": 0}
    totals["naive_ms"] = totals["cold_ms"] = totals["warm_ms"] = 0.0
    truncated_count = 0
    load_scope = set()
    first_input = last_input = None

    for role in ROLES:
        sequence = BENCH_SEQUENCE[role]
        receipts: dict[str, str] = {}
        for cycle in (1, 2):
            for action in sequence:
                prior = receipts.get(action) if cycle == 2 else None
                result, out_bytes, elapsed_ms = _bench_call(
                    root, role, action, args.session, prior, re_read=False
                )
                naive, naive_bytes, naive_ms = _bench_call(
                    root, role, action, args.session, None, re_read=True
                )
                if cycle == 1:
                    receipts[action] = result["receipt"]
                    totals["cold_bytes"] += out_bytes
                    totals["cold_ms"] += elapsed_ms
                else:
                    totals["warm_bytes"] += out_bytes
                    totals["warm_ms"] += elapsed_ms
                totals["naive_bytes"] += naive_bytes
                totals["naive_ms"] += naive_ms
                for s in result["sections"]:
                    load_scope.add(f"{s['path']}#{s['heading']}")
                truncated_count += sum(1 for s in result["sections"] if s["truncated"])
                entry = {
                    "role": role,
                    "action": action,
                    "cycle": cycle,
                    "prior_used": prior is not None,
                    "state": result["state"],
                    "out_bytes": out_bytes,
                    "body_omitted_bytes": result.get("body_omitted_bytes", 0),
                    "elapsed_ms": round(elapsed_ms, 3),
                    "sections_loaded": len(result["sections"]),
                    "truncated": any(s["truncated"] for s in result["sections"]),
                }
                if first_input is None:
                    first_input = {"role": role, "action": action, "cycle": cycle,
                                   "prior_used": prior is not None}
                last_input = {"role": role, "action": action, "cycle": cycle,
                              "prior_used": prior is not None}
                calls.append(entry)

    metrics = bench_metrics(totals["naive_bytes"], totals["cold_bytes"], totals["warm_bytes"])
    return {
        "tool": TOOL_VERSION,
        "kind": "bench",
        "session": args.session,
        "sequence": BENCH_SEQUENCE,
        "calls": calls,
        "totals": {
            **metrics,
            "naive_ms": totals["naive_ms"],
            "cold_ms": totals["cold_ms"],
            "warm_ms": totals["warm_ms"],
            "truncated_sections": truncated_count,
            "load_scope_sorted": sorted(load_scope),
        },
        "first_input": first_input,
        "last_input": last_input,
        "authority": False,
        "compat": {
            "deprecated_fields": ["warm_to_naive_ratio", "warm_vs_naive_saved_bytes"],
            "note": (
                "P3-D-FIX 弃用说明：原 warm_to_naive_ratio（=warm/naive）与 "
                "warm_vs_naive_saved_bytes（=naive-warm）为非对等指标——只对比 warm 轮、"
                "忽略 cold 轮，不代表全程。已从输出移除；正确口径为 "
                "full_journey_ratio=(cold+warm)/naive、saved_bytes=naive-cold-warm、"
                "saved_ratio=saved_bytes/naive。零分母时比率为 null；"
                "负收益（saved_bytes<0）如实返回，不截断。"
            ),
        },
        "notice": (
            "本计量只覆盖读取层（字节、状态、耗时、加载范围、截断）；"
            "模型层情景判断与节省不在本卡实测范围，未实测不得宣称节省。"
        ),
    }


# ---------------------------------------------------------------- 自检 ---


def self_test() -> tuple[int, int]:
    """内置负向自检：临时 root 中构造正反例，断言拒绝与去重行为。"""
    import tempfile

    passed = failed = 0

    def check(name, condition, detail=""):
        nonlocal passed, failed
        if condition:
            passed += 1
            _emit(f"  PASS {name}")
        else:
            failed += 1
            _emit(f"  FAIL {name} {detail}")

    repo = Path(__file__).resolve().parents[1]

    def fresh_root() -> Path:
        """每个用例独立的干净 root（白名单全量拷贝），避免用例间污染。"""
        tmp = Path(tempfile.mkdtemp(prefix="cwctx-selftest-"))
        for rel in WHITELIST:
            target = tmp / rel
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes((repo / rel).read_bytes())
        return tmp

    def make_doc(root: Path, rel: str, text: str) -> Path:
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        return path

    def make_args(session="s", prior=None, role="executor", action="claim",
                  root=None, max_bytes=None, re_read=False, mode="json",
                  compact=False):
        return argparse.Namespace(
            role=role, action=action, session=session, prior=prior, re_read=re_read,
            mode=mode, max_bytes=max_bytes, root=str(root), workspace_id=None,
            workspace_instance_id=None, task_id=None, step_id=None, compact=compact,
        )

    # 1) 回执稳定性与作用域
    root1 = fresh_root()
    a = read_once(make_args(session="A", root=root1))
    b = read_once(make_args(session="A", root=root1))
    c = read_once(make_args(session="B", root=root1))
    check("receipt-stable-same-scope", a["receipt"] == b["receipt"])
    check("receipt-differs-cross-session", a["receipt"] != c["receipt"])

    # 2) 去重：同会话同范围同内容 → unchanged 且无正文
    d = read_once(make_args(session="A", prior=a["receipt"], root=root1))
    check("dedup-unchanged", d["state"] == "unchanged" and "body" not in d["sections"][0])
    check("dedup-no-false-unchanged", d["receipt"] == a["receipt"])

    # 3) 内容变化 → changed 且重发正文
    guide = root1 / "docs" / "roles" / "executor.md"
    original = guide.read_bytes()
    guide.write_bytes(original + b"\n<!-- p3d self-test marker -->\n")
    e = read_once(make_args(session="A", prior=a["receipt"], root=root1))
    check("change-resend", e["state"] == "changed" and "body" in e["sections"][0])
    guide.write_bytes(original)

    # 4) 跨会话：旧回执不得压掉新信息
    f = read_once(make_args(session="B", prior=a["receipt"], root=root1))
    check("cross-session-resend", f["state"] == "changed" and "body" in f["sections"][0])

    # 5) 重名标题 → 拒绝（保留指南节标题，另加重复协议标题）
    root5 = fresh_root()
    make_doc(root5, "docs/roles/planner.md",
             "# P\n\n## 按当前动作加载\n\nguide\n")
    make_doc(root5, ".agents/skills/cw-task-loop/references/role-protocol.md",
             "# P\n\n## 1. 角色边界\n\na\n\n## Dup\n\none\n\n## Dup\n\ntwo\n")
    try:
        # entry 映射含 "1. 角色边界"（唯一）；改用直接标题选择验证重名拒绝。
        _lines, headings = scan_headings(
            (root5 / ".agents/skills/cw-task-loop/references/role-protocol.md").read_text(encoding="utf-8")
        )
        select_by_title(headings, "Dup")
        check("ambiguous-heading-rejected", False, "未拒绝")
    except ContextError as err:
        check("ambiguous-heading-rejected", err.code == "E_AMBIGUOUS_HEADING", err.code)

    # 6) 缺失标题/锚点 → 拒绝
    root6 = fresh_root()
    make_doc(root6, "docs/roles/planner.md", "# P\n\n## Other\n\ntext\n")
    try:
        read_once(make_args(session="A", role="planner", action="entry", root=root6))
        check("missing-heading-rejected", False, "未拒绝")
    except ContextError as err:
        check("missing-heading-rejected", err.code == "E_MISSING_HEADING", err.code)
    make_doc(root6, ".agents/skills/cw-task-loop/references/role-protocol.md",
             "# P\n\n## S\n\ntext\n")
    try:
        read_once(make_args(session="A", role="executor", action="claim", root=root6))
        check("missing-protocol-section-rejected", False, "未拒绝")
    except ContextError as err:
        check("missing-protocol-section-rejected", err.code == "E_MISSING_HEADING", err.code)

    # 7) 路径逃逸 / 越界
    root7 = fresh_root()
    try:
        open_whitelist_doc(root7, "../secrets.md")
        check("path-escape-rejected", False, "未拒绝")
    except ContextError as err:
        check("path-escape-rejected", err.code == "E_OUT_OF_WHITELIST", err.code)
    try:
        open_whitelist_doc(root7, "docs/roles/../../AGENTS.md")
        check("non-whitelist-rejected", False, "未拒绝")
    except ContextError as err:
        check("non-whitelist-rejected", err.code == "E_OUT_OF_WHITELIST", err.code)

    # 8) 超大文件 → 拒绝
    root8 = fresh_root()
    make_doc(root8, "docs/roles/reviewer.md", "x" * (FILE_LIMIT + 1))
    try:
        read_once(make_args(session="A", role="reviewer", action="entry", root=root8))
        check("oversize-rejected", False, "未拒绝")
    except ContextError as err:
        check("oversize-rejected", err.code == "E_OVERSIZE", err.code)

    # 9) 空节：正文为空仍可用
    root9 = fresh_root()
    make_doc(root9, "docs/roles/reviewer.md",
             "# R\n\n## 按当前动作加载\n\n## Tail\n\nafter\n")
    g = read_once(make_args(session="A", role="reviewer", action="entry", root=root9))
    empty = [s for s in g["sections"] if s["heading"] == GUIDE_HEADING]
    # 正文含标题行本身；空节 = 除标题行外无内容，且 body_bytes 与正文一致。
    check("empty-section-works",
          bool(empty) and empty[0]["body"].strip() == "## " + GUIDE_HEADING
          and empty[0]["body_bytes"] == len(empty[0]["body"].encode("utf-8")))

    # 10) 敏感 session → 拒绝
    try:
        validate_session("bearer abc123")
        check("sensitive-session-rejected", False, "未拒绝")
    except ContextError as err:
        check("sensitive-session-rejected", err.code == "E_SENSITIVE_SESSION", err.code)

    # 11) 截断：max_bytes 生效且进入回执作用域
    root11 = fresh_root()
    make_doc(root11, "docs/roles/reviewer.md", "# R\n\n## 按当前动作加载\n\n" + "长" * 500 + "\n")
    h1 = read_once(make_args(session="A", role="reviewer", action="entry", root=root11))
    h2 = read_once(make_args(session="A", role="reviewer", action="entry",
                             root=root11, max_bytes=32))
    h3 = read_once(make_args(session="A", role="reviewer", action="entry",
                             root=root11, max_bytes=64))
    check("truncation-reported", h2["sections"][0]["truncated"] is True)
    check("truncation-changes-receipt", h2["receipt"] != h1["receipt"])
    check("truncation-level-in-scope", h2["receipt"] != h3["receipt"])

    # 12) 真实锚点解析
    root12 = fresh_root()
    make_doc(root12, ".agents/skills/cw-task-loop/references/role-protocol.md",
             "# P\n\n## 1. 角色边界\n\ntext\n\n<a id=\"governed-entry\"></a>\n### 进入治理前的分流\n\nbody\n\n## 2. x\n\ny\n")
    make_doc(root12, "docs/roles/executor.md", "# E\n\n## 按当前动作加载\n\nguide\n")
    i = read_once(make_args(session="A", role="executor", action="entry", root=root12))
    anchored = [s for s in i["sections"] if s["anchor"] == "governed-entry"]
    check("anchor-resolves", bool(anchored) and anchored[0]["heading"] == "进入治理前的分流")

    # 13) 不同动作 → 不同回执（无跨动作压制）
    j1 = read_once(make_args(session="A", role="executor", action="claim", root=root1))
    j2 = read_once(make_args(session="A", role="executor", action="entry", root=root1))
    check("different-action-different-receipt", j1["receipt"] != j2["receipt"])

    # 14) 真实仓库冒烟：全部角色全部动作可解析
    real_root = resolve_root(None)
    ok = True
    for role in ROLES:
        for action in ACTIONS[role]:
            try:
                build_sections(real_root, role, action, None)
            except ContextError:
                ok = False
    check("real-repo-all-actions-parse", ok)

    # 15) 未显式启用 → 拒绝（enable 门）
    saved = os.environ.pop("CW_CONTEXT_SESSION_ENABLE", None)
    try:
        argv = ["read", "--role", "executor", "--action", "claim", "--session", "s"]
        code = _main_with_argv(argv)
        check("disabled-refused", code == 3, f"exit={code}")
    finally:
        if saved is not None:
            os.environ["CW_CONTEXT_SESSION_ENABLE"] = saved

    # 16) --compact unchanged：短回执，receipt 与默认一致，字节数更少
    u_default = read_once(make_args(session="A", prior=a["receipt"], root=root1))
    u_compact = read_once(make_args(session="A", prior=a["receipt"], root=root1,
                                    compact=True))
    check("compact-unchanged-short",
          u_compact["state"] == "unchanged" and u_compact.get("compact") is True
          and "sections" not in u_compact and u_compact["authority"] is False
          and u_compact["notice"])
    check("compact-receipt-matches-default",
          u_compact["receipt"] == u_default["receipt"] == a["receipt"])
    check("compact-unchanged-shorter",
          len(canonical_json(u_compact)) < len(canonical_json(u_default)))

    # 17) --compact 非 unchanged：与默认输出逐字节一致（原文、标志、溯源保持）
    for label, kw in (("fresh", {}), ("re-read", {"re_read": True})):
        d = read_once(make_args(session="C", root=root1, **kw))
        c = read_once(make_args(session="C", root=root1, compact=True, **kw))
        check(f"compact-{label}-identical", canonical_json(d) == canonical_json(c))
    guide = root1 / "docs" / "roles" / "executor.md"
    original = guide.read_bytes()
    guide.write_bytes(original + b"\n<!-- compact change -->\n")
    d = read_once(make_args(session="A", prior=a["receipt"], root=root1))
    c = read_once(make_args(session="A", prior=a["receipt"], root=root1, compact=True))
    check("compact-changed-identical", canonical_json(d) == canonical_json(c))
    guide.write_bytes(original)

    # 18) --compact 截断：不得短回执（与默认一致）
    make_doc(root1, "docs/roles/reviewer.md",
             "# R\n\n## 按当前动作加载\n\n" + "长" * 500 + "\n")
    t1 = read_once(make_args(session="T", role="reviewer", action="entry",
                             root=root1, max_bytes=32))
    require(t1["sections"][0]["truncated"] is True, "E_SELFTEST", "截断样本未截断")
    t2 = read_once(make_args(session="T", role="reviewer", action="entry",
                             root=root1, prior=t1["receipt"], max_bytes=32))
    t3 = read_once(make_args(session="T", role="reviewer", action="entry",
                             root=root1, prior=t1["receipt"], max_bytes=32,
                             compact=True))
    check("compact-truncated-not-short",
          t2["state"] == "unchanged" and canonical_json(t2) == canonical_json(t3))

    # 19) actions --compact：枚举全部合法动作、可执行范式、无正文泄漏、更短
    ac_default = cmd_actions(make_args(role="executor", action="x", root=root1))
    ac_compact = cmd_actions(make_args(role="executor", action="x", root=root1,
                                       compact=True))
    check("actions-compact-lists-all",
          ac_compact["actions"] == list(ACTIONS["executor"])
          and set(ac_compact["actions"]) == set(ac_default["actions"]))
    check("actions-compact-examples-executable",
          all(ex.startswith("python scripts/cw_context_session.py --enable read "
              "--role executor --action ")
              and ex.endswith("--session <session>")
              for ex in ac_compact["examples"])
          and len(ac_compact["examples"]) == len(ACTIONS["executor"]))
    leaked = [rel for rel in WHITELIST
              if (root1 / rel).read_text(encoding="utf-8")[:200]
              in canonical_json(ac_compact).decode("utf-8")]
    check("actions-compact-no-body-leak", not leaked, str(leaked))
    check("actions-compact-shorter",
          len(canonical_json(ac_compact)) < len(canonical_json(ac_default)))

    _emit(f"self-test: {passed} 通过, {failed} 失败（共 {passed + failed} 用例）")
    return passed, failed


# ---------------------------------------------------------------- 入口 ---


def enabled() -> bool:
    if os.environ.get("CW_CONTEXT_SESSION_ENABLE") == "1":
        return True
    return False


def _main_with_argv(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, allow_abbrev=False, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("--enable", action="store_true", help="显式启用本工具（或设 CW_CONTEXT_SESSION_ENABLE=1）")
    parser.add_argument("--root", default=None, help="仓库根目录（默认脚本上级；测试隔离用）")
    parser.add_argument("--self-test", action="store_true", help="内置负向自检")
    sub = parser.add_subparsers(dest="command")

    read = sub.add_parser("read", allow_abbrev=False, help="按动作读取指南与协议原节")
    read.add_argument("--role", required=True, choices=ROLES)
    read.add_argument("--action", required=True)
    read.add_argument("--session", required=True, help="会话标签；重置或更换 agent 后必须更换")
    read.add_argument("--prior", default=None, help="本会话此前的回执")
    read.add_argument("--re-read", action="store_true", help="跳过去重，重发完整原文")
    read.add_argument("--mode", choices=("json", "text"), default="json")
    read.add_argument("--max-bytes", type=int, default=None, help="单节正文字节上限（截断会如实报告）")
    read.add_argument("--workspace-id", type=int, default=None)
    read.add_argument("--workspace-instance-id", default=None)
    read.add_argument("--task-id", default=None)
    read.add_argument("--step-id", default=None)
    read.add_argument(
        "--compact", action="store_true",
        help="仅在 unchanged 且无截断时返回短回执（P3-G，默认关闭；"
             "其余状态输出与默认一致）",
    )

    actions = sub.add_parser("actions", allow_abbrev=False, help="列出角色可用动作及节来源")
    actions.add_argument("--role", required=True, choices=ROLES)
    actions.add_argument(
        "--compact", action="store_true",
        help="返回短动作清单与可执行命令范式（P3-G，默认关闭）",
    )

    sub.add_parser("reset", allow_abbrev=False, help="重置会话（返回新 session 标签）")

    bench = sub.add_parser("bench", allow_abbrev=False, help="四角色读取层对照计量（AC4）")
    bench.add_argument("--session", required=True)

    args = parser.parse_args(argv)

    if args.self_test:
        passed, failed = self_test()
        return 1 if failed else 0

    if not args.command:
        parser.error("需要子命令（read/actions/reset/bench）或 --self-test")
        return 2

    if not (args.enable or enabled()):
        sys.stderr.write("cw_context_session: not enabled. Pass --enable or set CW_CONTEXT_SESSION_ENABLE=1.\n")
        return 3

    try:
        if args.command == "read":
            out = cmd_read(args)
        elif args.command == "actions":
            out = cmd_actions(args)
        elif args.command == "reset":
            out = cmd_reset(args)
        elif args.command == "bench":
            out = cmd_bench(args)
        else:  # pragma: no cover
            parser.error("unknown command")
            return 2
    except ContextError as err:
        payload = {"tool": TOOL_VERSION, "kind": "error", "code": err.code, "detail": err.detail,
                   "authority": False}
        sys.stdout.buffer.write(canonical_json(payload) + b"\n")
        sys.stderr.write(f"cw_context_session: rejected ({err.code})\n")
        return 2
    except (OSError, ValueError, TypeError, KeyError) as err:
        payload = {"tool": TOOL_VERSION, "kind": "error", "code": "E_INTERNAL",
                   "detail": str(err)[:200], "authority": False}
        sys.stdout.buffer.write(canonical_json(payload) + b"\n")
        sys.stderr.write("cw_context_session: invalid or unsafe context.\n")
        return 2

    if args.command == "read" and args.mode == "text":
        sys.stdout.buffer.write(render_text(out).encode("utf-8"))
    else:
        sys.stdout.buffer.write(canonical_json(out) + b"\n")
    return 0


def render_text(out: dict) -> str:
    lines = [f"[{out['kind']}] state={out['state']} receipt={out['receipt']}"]
    if out.get("body_omitted_bytes") is not None and out["state"] == "unchanged":
        lines.append(f"  （省略正文 {out['body_omitted_bytes']} 字节）")
    for s in out.get("sections", []):
        head = f"  ## {s['heading']}  ({s['path']} L{s['start_line']}-L{s['end_line']}"
        if s.get("anchor"):
            head += f", anchor={s['anchor']}"
        head += f", {s['body_bytes']}B, sha256={s['body_sha256'][:12]}"
        if s.get("truncated"):
            head += ", TRUNCATED"
        head += ")"
        lines.append(head)
        if "body" in s:
            lines.append(s["body"].rstrip("\n"))
    lines.append(f"  notice: {out.get('notice', '')}")
    lines.append("  authority=false：本工具不替代 daemon Role Prompt Bundle、原始证据或授权。")
    return "\n".join(lines) + "\n"


def main() -> int:
    return _main_with_argv(sys.argv[1:])


if __name__ == "__main__":
    sys.exit(main())
