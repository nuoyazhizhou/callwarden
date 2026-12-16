# -*- coding: utf-8 -*-
"""P3-D scripts/cw_context_session.py 的正负测试。

覆盖 AC3：重复、变更、空值、同名标题、指纹失效、跨会话、路径逃逸、敏感字段
与回退均有正负测试；零变更不得误报（无漏报、无误报）。

运行（隔离 Python 3.14）：
    py -3.14 -m pytest tests/test_cw_context_session.py --junitxml=<path>
"""

from __future__ import annotations

import importlib.util
import json
import os
import subprocess
import sys
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parents[1]
TOOL = REPO_ROOT / "scripts" / "cw_context_session.py"

SPEC = importlib.util.spec_from_file_location("cw_context_session", TOOL)
assert SPEC is not None and SPEC.loader is not None
cwctx = importlib.util.module_from_spec(SPEC)
sys.modules["cw_context_session"] = cwctx
SPEC.loader.exec_module(cwctx)

ROLES = cwctx.ROLES


def make_args(role="executor", action="claim", session="s", prior=None,
              root=None, max_bytes=None, re_read=False, task_id=None,
              step_id=None, workspace_id=None, workspace_instance_id=None,
              mode="json", compact=False):
    return argparse_namespace(
        role=role, action=action, session=session, prior=prior, re_read=re_read,
        mode=mode, max_bytes=max_bytes, root=str(root), workspace_id=workspace_id,
        workspace_instance_id=workspace_instance_id, task_id=task_id, step_id=step_id,
        compact=compact,
    )


def argparse_namespace(**kw):
    import argparse
    return argparse.Namespace(**kw)


@pytest.fixture()
def iso_root(tmp_path):
    """白名单全量拷贝的隔离 root。"""
    for rel in cwctx.WHITELIST:
        target = tmp_path / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes((REPO_ROOT / rel).read_bytes())
    return tmp_path


def run_cli(*args, enable=True, root=None):
    env = {"SYSTEMROOT": __import__("os").environ.get("SYSTEMROOT", ""),
           "PATH": __import__("os").environ.get("PATH", "")}
    if enable:
        env["CW_CONTEXT_SESSION_ENABLE"] = "1"
    if root is not None:
        env["CW_CONTEXT_ROOT"] = str(root)
    proc = subprocess.run(
        [sys.executable, str(TOOL), *args],
        capture_output=True, env=env, cwd=str(REPO_ROOT),
    )
    return proc


def parse(proc):
    return json.loads(proc.stdout.decode("utf-8"))


# ---------------------------------------------------------------- 启用门 ---


def test_disabled_cli_refuses():
    proc = run_cli("read", "--role", "executor", "--action", "claim",
                   "--session", "s", enable=False)
    assert proc.returncode == 3
    assert b"not enabled" in proc.stderr.lower()


def test_enabled_flag_works():
    proc = run_cli("--enable", "read", "--role", "executor", "--action", "claim",
                   "--session", "s")
    assert proc.returncode == 0
    assert parse(proc)["kind"] == "read"


def test_self_test_cli_passes():
    proc = run_cli("--self-test")
    assert proc.returncode == 0
    assert "0 失败" in proc.stdout.decode("utf-8")


# ---------------------------------------------------------------- AC1 读取 ---


def test_first_read_returns_full_text_with_provenance(iso_root):
    out = cwctx.read_once(make_args(role="executor", action="fix_defect", root=iso_root))
    assert out["state"] == "fresh"
    assert out["authority"] is False
    paths = {s["path"] for s in out["sections"]}
    assert "docs/roles/executor.md" in paths
    assert cwctx.PROTOCOL_PATH in paths
    for s in out["sections"]:
        assert s["body"], "首次读取必须返回原文"
        assert s["doc_sha256"] and s["body_sha256"]
        assert s["start_line"] >= 1 and s["end_line"] >= s["start_line"]
        assert s["byte_range"][1] > s["byte_range"][0]
    headings = {s["heading"] for s in out["sections"]}
    assert {"按当前动作加载", "核对退回事务与恢复", "裁决退回的来源与去重"} <= headings


def test_dedup_same_scope_returns_short_receipt(iso_root):
    first = cwctx.read_once(make_args(session="A", root=iso_root))
    again = cwctx.read_once(make_args(session="A", prior=first["receipt"], root=iso_root))
    assert again["state"] == "unchanged"
    assert again["receipt"] == first["receipt"]
    assert all("body" not in s for s in again["sections"])
    assert again["body_omitted_bytes"] == sum(s["body_bytes"] for s in first["sections"])


def test_zero_change_no_false_alarm(iso_root):
    first = cwctx.read_once(make_args(session="A", root=iso_root))
    # 明确重复三次：零变更必须始终 unchanged，不得误报 changed
    prior = first["receipt"]
    for _ in range(3):
        again = cwctx.read_once(make_args(session="A", prior=prior, root=iso_root))
        assert again["state"] == "unchanged"
        prior = again["receipt"]


def test_content_change_resends(iso_root):
    first = cwctx.read_once(make_args(session="A", root=iso_root))
    guide = iso_root / "docs" / "roles" / "executor.md"
    original = guide.read_bytes()
    guide.write_bytes(original + b"\n<!-- changed -->\n")
    second = cwctx.read_once(make_args(session="A", prior=first["receipt"], root=iso_root))
    assert second["state"] == "changed"
    assert second["receipt"] != first["receipt"]
    assert all("body" in s for s in second["sections"])
    assert second["sections"][0]["doc_sha256"] != first["sections"][0]["doc_sha256"]


def test_cross_session_never_suppresses(iso_root):
    first = cwctx.read_once(make_args(session="A", root=iso_root))
    other = cwctx.read_once(make_args(session="B", prior=first["receipt"], root=iso_root))
    assert other["state"] == "changed"
    assert all("body" in s for s in other["sections"])


def test_fingerprint_invalidation_on_restore(iso_root):
    """内容寻址语义：改回原样后回执与首次一致（零变更不误报）；
    但任何字节差异都必须更换回执并重发（见 test_content_change_resends）。"""
    first = cwctx.read_once(make_args(session="A", root=iso_root))
    guide = iso_root / "docs" / "roles" / "executor.md"
    original = guide.read_bytes()
    guide.write_bytes(original + b"\n<!-- x -->\n")
    changed = cwctx.read_once(make_args(session="A", prior=first["receipt"], root=iso_root))
    assert changed["state"] == "changed"
    assert changed["receipt"] != first["receipt"]
    guide.write_bytes(original)
    restored = cwctx.read_once(make_args(session="A", prior=first["receipt"], root=iso_root))
    assert restored["state"] == "unchanged"
    assert restored["receipt"] == first["receipt"]


def test_scope_keys_change_receipt(iso_root):
    base = cwctx.read_once(make_args(session="A", task_id="T-1", step_id="S-1",
                                     workspace_id=1, workspace_instance_id="4baea3ff12c2ea5c",
                                     root=iso_root))
    variants = [
        dict(session="B"),
        dict(task_id="T-2"),
        dict(step_id="S-2"),
        dict(workspace_id=2),
        dict(workspace_instance_id="ffffffffffffffff"),
        dict(action="entry"),
        dict(role="reviewer", action="review"),
    ]
    for variant in variants:
        kwargs = dict(session="A", task_id="T-1", step_id="S-1",
                      workspace_id=1, workspace_instance_id="4baea3ff12c2ea5c",
                      root=iso_root)
        kwargs.update(variant)
        out = cwctx.read_once(make_args(**kwargs))
        assert out["receipt"] != base["receipt"], f"作用域变化必须更换回执: {variant}"


def test_reread_fallback_returns_full_text(iso_root):
    first = cwctx.read_once(make_args(session="A", root=iso_root))
    again = cwctx.read_once(make_args(session="A", prior=first["receipt"],
                                      re_read=True, root=iso_root))
    assert again["state"] == "re-read"
    assert all("body" in s for s in again["sections"])


# ---------------------------------------------------------------- 拒绝路径 ---


def test_duplicate_heading_rejected(iso_root):
    (iso_root / "docs" / "roles" / "planner.md").write_text(
        "# P\n\n## 按当前动作加载\n\nguide\n", encoding="utf-8")
    (iso_root / cwctx.PROTOCOL_PATH).write_text(
        "# P\n\n## 1. 角色边界\n\na\n\n## Dup\n\none\n\n## Dup\n\ntwo\n",
        encoding="utf-8")
    lines, headings = cwctx.scan_headings(
        (iso_root / cwctx.PROTOCOL_PATH).read_text(encoding="utf-8"))
    with pytest.raises(cwctx.ContextError) as ei:
        cwctx.select_by_title(headings, "Dup")
    assert ei.value.code == "E_AMBIGUOUS_HEADING"


def test_missing_heading_rejected(iso_root):
    (iso_root / "docs" / "roles" / "planner.md").write_text(
        "# P\n\n## Other\n\ntext\n", encoding="utf-8")
    with pytest.raises(cwctx.ContextError) as ei:
        cwctx.read_once(make_args(role="planner", action="entry", root=iso_root))
    assert ei.value.code == "E_MISSING_HEADING"


def test_missing_anchor_rejected(iso_root):
    lines, headings = cwctx.scan_headings("# P\n\n## S\n\ntext\n")
    with pytest.raises(cwctx.ContextError) as ei:
        cwctx.select_by_anchor(lines, headings, "no-such-anchor")
    assert ei.value.code == "E_MISSING_ANCHOR"


def test_unknown_action_and_role_rejected(iso_root):
    with pytest.raises(cwctx.ContextError) as ei:
        cwctx.read_once(make_args(action="nope", root=iso_root))
    assert ei.value.code == "E_UNKNOWN_ACTION"
    with pytest.raises(cwctx.ContextError) as ei:
        cwctx.read_once(make_args(role="nope", root=iso_root))
    assert ei.value.code == "E_UNKNOWN_ROLE"


def test_path_escape_rejected(iso_root):
    for bad in ("../secrets.md", "docs/roles/../../AGENTS.md", "AGENTS.md",
                "docs/roles/history.md", ".agents/skills/cw-task-loop/SKILL.md"):
        with pytest.raises(cwctx.ContextError) as ei:
            cwctx.open_whitelist_doc(iso_root, bad)
        assert ei.value.code == "E_OUT_OF_WHITELIST", bad


def test_hardlink_rejected(iso_root):
    target = iso_root / "docs" / "roles" / "executor.md"
    link = iso_root / "docs" / "roles" / "reviewer.md"
    link.unlink()
    try:
        os.link(target, link)
    except OSError:
        pytest.skip("平台不支持硬链接")
    with pytest.raises(cwctx.ContextError) as ei:
        cwctx.open_whitelist_doc(iso_root, "docs/roles/reviewer.md")
    assert ei.value.code == "E_LINKED_FILE"


def test_oversize_rejected(iso_root):
    (iso_root / "docs" / "roles" / "reviewer.md").write_text(
        "x" * (cwctx.FILE_LIMIT + 1), encoding="utf-8")
    with pytest.raises(cwctx.ContextError) as ei:
        cwctx.read_once(make_args(role="reviewer", action="entry", root=iso_root))
    assert ei.value.code == "E_OVERSIZE"


def test_sensitive_session_rejected():
    for bad in ("bearer abc", "my-token", "private_key=x", "password1"):
        with pytest.raises(cwctx.ContextError) as ei:
            cwctx.validate_session(bad)
        assert ei.value.code == "E_SENSITIVE_SESSION"
    with pytest.raises(cwctx.ContextError):
        cwctx.validate_session("   ")


# ---------------------------------------------------------------- 空值/截断 ---


def test_empty_section_stable_receipt(iso_root):
    (iso_root / "docs" / "roles" / "reviewer.md").write_text(
        "# R\n\n## 按当前动作加载\n\n## Tail\n\nafter\n", encoding="utf-8")
    first = cwctx.read_once(make_args(role="reviewer", action="entry", session="A",
                                      root=iso_root))
    empty = [s for s in first["sections"] if s["heading"] == cwctx.GUIDE_HEADING]
    assert empty and empty[0]["body"].strip() == "## " + cwctx.GUIDE_HEADING
    again = cwctx.read_once(make_args(role="reviewer", action="entry", session="A",
                                      prior=first["receipt"], root=iso_root))
    assert again["state"] == "unchanged"


def test_truncation_reported_and_scoped(iso_root):
    (iso_root / "docs" / "roles" / "reviewer.md").write_text(
        "# R\n\n## 按当前动作加载\n\n" + "长" * 500 + "\n", encoding="utf-8")
    full = cwctx.read_once(make_args(role="reviewer", action="entry", root=iso_root))
    cut32 = cwctx.read_once(make_args(role="reviewer", action="entry",
                                      root=iso_root, max_bytes=32))
    cut64 = cwctx.read_once(make_args(role="reviewer", action="entry",
                                      root=iso_root, max_bytes=64))
    assert cut32["sections"][0]["truncated"] is True
    assert len(cut32["sections"][0]["body"].encode("utf-8")) <= 32
    assert len(cut64["sections"][0]["body"].encode("utf-8")) > 32
    assert len({full["receipt"], cut32["receipt"], cut64["receipt"]}) == 3


# ---------------------------------------------------------------- 映射完备性 ---


@pytest.mark.parametrize("role,action", sorted(
    (role, action) for role in ROLES for action in cwctx.ACTIONS[role]))
def test_real_repo_all_valid_role_action_pairs(role, action):
    sections, _ = cwctx.build_sections(cwctx.REPO_ROOT, role, action, None)
    assert sections
    assert all(s["body"] for s in sections)


def test_all_mapped_headings_and_anchors_exist():
    """映射表中的每个标题/锚点必须真实存在（防漂移）。"""
    protocol_text = (REPO_ROOT / cwctx.PROTOCOL_PATH).read_text(encoding="utf-8")
    lines, headings = cwctx.scan_headings(protocol_text)
    titles = {h[2] for h in headings}
    anchors = set()
    for line in lines:
        m = cwctx.ANCHOR_RE.match(line)
        if m:
            anchors.add(m[1])
    for role in ROLES:
        guide_text = (REPO_ROOT / "docs/roles" / f"{role}.md").read_text(encoding="utf-8")
        gtitles = {h[2] for h in cwctx.scan_headings(guide_text)[1]}
        assert cwctx.GUIDE_HEADING in gtitles
        for action, specs in cwctx.ACTIONS[role].items():
            for doc, heading, anchor in specs:
                if doc == "protocol":
                    assert heading in titles, f"{role}/{action} 协议标题缺失: {heading}"
                    if anchor:
                        assert anchor in anchors, f"{role}/{action} 锚点缺失: {anchor}"


def test_actions_command_lists_all(iso_root):
    out = cwctx.cmd_actions(make_args(role="adjudicator", action="x", root=iso_root))
    assert set(out["actions"]) == set(cwctx.ACTIONS["adjudicator"])


# ---------------------------------------------------------------- 只读保证 ---


def test_tool_never_writes(iso_root):
    def snapshot(root):
        return {p.relative_to(root): (p.stat().st_mtime_ns, p.read_bytes())
                for p in sorted(root.rglob("*")) if p.is_file()}

    before = snapshot(iso_root)
    first = cwctx.read_once(make_args(session="A", root=iso_root))
    cwctx.read_once(make_args(session="A", prior=first["receipt"], root=iso_root))
    cwctx.cmd_actions(make_args(role="planner", action="x", root=iso_root))
    cwctx.cmd_reset(make_args(role="executor", action="claim", root=iso_root))
    cwctx.cmd_bench(make_args(session="bench", role="executor", action="claim", root=iso_root))
    assert snapshot(iso_root) == before


# ---------------------------------------------------------------- bench ---


def test_bench_real_repo_metrics():
    out = cwctx.cmd_bench(make_args(session="bench-real", role="executor",
                                    action="claim", root=cwctx.REPO_ROOT))
    assert len(out["calls"]) == 24
    states = {c["state"] for c in out["calls"]}
    assert "fresh" in states and "unchanged" in states
    totals = out["totals"]
    assert totals["naive_bytes"] > totals["warm_bytes"] > 0
    # AC1 新口径：全程=冷+暖；节省=naive-全程；比率=节省/naive
    assert totals["full_journey_bytes"] == totals["cold_bytes"] + totals["warm_bytes"]
    assert totals["saved_bytes"] == totals["naive_bytes"] - totals["full_journey_bytes"]
    assert totals["saved_ratio"] == round(totals["saved_bytes"] / totals["naive_bytes"], 4)
    assert totals["saved_bytes"] > 0
    # 弃用字段必须缺席
    assert "warm_to_naive_ratio" not in totals
    assert "warm_vs_naive_saved_bytes" not in totals
    assert out["compat"]["deprecated_fields"] == [
        "warm_to_naive_ratio", "warm_vs_naive_saved_bytes"]
    assert out["first_input"] and out["last_input"]
    assert out["first_input"]["cycle"] == 1 and out["last_input"]["cycle"] == 2
    assert totals["truncated_sections"] == 0
    assert len(totals["load_scope_sorted"]) == 12
    # 每个角色 warm 轮全部为 unchanged（同会话同内容零变更不漏报）
    warm = [c for c in out["calls"] if c["cycle"] == 2]
    assert all(c["state"] == "unchanged" for c in warm)
    assert all(c["prior_used"] for c in warm)


# ---------------------------------------------------------------- AC1 公式回归 ---


def test_bench_metrics_formula_regression():
    """AC1 公式回归：全程/节省字节与比率按定义成立。"""
    m = cwctx.bench_metrics(naive_bytes=1000, cold_bytes=600, warm_bytes=300)
    assert m["full_journey_bytes"] == 900          # cold+warm
    assert m["saved_bytes"] == 100                 # naive-cold-warm
    assert m["full_journey_ratio"] == 0.9
    assert m["saved_ratio"] == 0.1


def test_bench_metrics_asymmetric_cycles():
    """cold 与 warm 不对称（第二轮去重后更少）时指标仍按公式成立。"""
    m = cwctx.bench_metrics(naive_bytes=2000, cold_bytes=1200, warm_bytes=400)
    assert m["cold_bytes"] != m["warm_bytes"]
    assert m["full_journey_bytes"] == 1600
    assert m["saved_bytes"] == 400
    assert m["full_journey_ratio"] == 0.8
    assert m["saved_ratio"] == 0.2


def test_bench_metrics_known_sample():
    """AC1 已知样本：191056/95360/15971 → 111331 / 79725 / ~41.73%。"""
    m = cwctx.bench_metrics(191056, 95360, 15971)
    assert m["full_journey_bytes"] == 111331
    assert m["saved_bytes"] == 79725
    assert m["saved_ratio"] == round(79725 / 191056, 4)
    assert abs(m["saved_ratio"] - 0.4173) < 1e-9


def test_bench_metrics_zero_denominator_is_none():
    """零分母（naive=0）比率返回 None，不抛异常、不以 0 冒充。"""
    m = cwctx.bench_metrics(0, 0, 0)
    assert m["full_journey_ratio"] is None
    assert m["saved_ratio"] is None
    assert m["saved_bytes"] == 0


def test_bench_metrics_negative_savings_not_truncated():
    """负收益如实返回（去重反而更贵），不截断为 0 或正数。"""
    m = cwctx.bench_metrics(100, 80, 40)
    assert m["full_journey_bytes"] == 120
    assert m["saved_bytes"] == -20
    assert m["saved_ratio"] == -0.2
    assert m["full_journey_ratio"] == 1.2


# ---------------------------------------------------------------- AC2 链接拒绝 ---


def _make_reparse_link(target: Path, link: Path) -> str:
    """构造真实 reparse point；返回链接类型标签。

    能力链：原生 os.symlink（真 symlink）→ junction（mklink /J，真实 NTFS
    reparse point，无需特权）→ 两者皆不可用时大声失败（pytest.skip 不得
    充当通过，AC2 明确要求）。
    """
    try:
        os.symlink(target, link)
        return "symlink"
    except OSError:
        pass
    proc = subprocess.run(
        ["cmd", "/c", "mklink", "/J", str(link), str(target)],
        capture_output=True,
    )
    if proc.returncode == 0 and link.exists():
        return "junction"
    raise AssertionError(
        "无法构造任何真实 reparse point：本机既无符号链接权限，junction "
        f"也失败（rc={proc.returncode}, "
        f"stderr={proc.stderr.decode('utf-8', 'replace')!r}）。"
        "AC2 要求真实链接拒绝测试，不得跳过。"
    )


def test_reparse_point_escape_rejected(iso_root, tmp_path):
    """真实 reparse point（symlink 或 junction）指向界外必须被拒绝。"""
    link = iso_root / "docs" / "roles" / "planner.md"
    original = link.read_bytes()
    outside = tmp_path.parent / "outside_target_dir"
    outside.mkdir()
    (outside / "target.md").write_bytes(b"outside content")
    link.unlink()
    try:
        kind = _make_reparse_link(outside, link)
        with pytest.raises(cwctx.ContextError) as ei:
            cwctx.open_whitelist_doc(iso_root, "docs/roles/planner.md")
        assert ei.value.code == "E_PATH_ESCAPE", (
            f"真实 {kind} 指向界外必须 E_PATH_ESCAPE，实际 {ei.value.code}"
        )
    finally:
        link.unlink()
        link.write_bytes(original)


def test_regular_file_readable_control(iso_root):
    """合法普通文件对照：白名单路径上普通文件必须可读且指纹正确。"""
    path = iso_root / "docs" / "roles" / "planner.md"
    original = path.read_bytes()
    payload = "# P\n\n## 按当前动作加载\n\nplain control\n".encode("utf-8")
    path.write_bytes(payload)
    try:
        raw, text, digest = cwctx.open_whitelist_doc(
            iso_root, "docs/roles/planner.md")
        assert raw == payload
        assert text == payload.decode("utf-8-sig")
        assert digest == cwctx.sha256_hex(payload)
    finally:
        path.write_bytes(original)


# ---------------------------------------------------------------- CLI 端到端 ---


def test_cli_read_dedup_roundtrip():
    first = parse(run_cli("--enable", "read", "--role", "executor",
                          "--action", "claim", "--session", "cli-1"))
    assert first["state"] == "fresh"
    second = parse(run_cli("--enable", "read", "--role", "executor",
                           "--action", "claim", "--session", "cli-1",
                           "--prior", first["receipt"]))
    assert second["state"] == "unchanged"
    assert all("body" not in s for s in second["sections"])


def test_cli_error_exit_code():
    proc = run_cli("--enable", "read", "--role", "executor", "--action", "nope",
                   "--session", "s")
    assert proc.returncode == 2
    assert parse(proc)["code"] == "E_UNKNOWN_ACTION"


def test_cli_root_isolation(tmp_path):
    for rel in cwctx.WHITELIST:
        target = tmp_path / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes((REPO_ROOT / rel).read_bytes())
    out = parse(run_cli("--enable", "--root", str(tmp_path), "read",
                        "--role", "planner", "--action", "plan", "--session", "iso"))
    assert out["state"] == "fresh"
    assert {s["path"] for s in out["sections"]} == {cwctx.PROTOCOL_PATH,
                                                    "docs/roles/planner.md"}


# ---------------------------------------------------------------- P3-G compact ---

BASELINE_COMMIT = "5995cee33c7eab9a5469db4bb022daeadc372302"


def test_read_compact_unchanged_short_receipt(iso_root):
    """AC2：unchanged 且无截断时 --compact 返回短回执，保留状态/回执/授权/范围/指引。"""
    first = cwctx.read_once(make_args(session="A", root=iso_root))
    default = cwctx.read_once(make_args(session="A", prior=first["receipt"],
                                        root=iso_root))
    compact = cwctx.read_once(make_args(session="A", prior=first["receipt"],
                                        root=iso_root, compact=True))
    assert compact["state"] == "unchanged"
    assert compact["compact"] is True
    assert compact["authority"] is False
    assert compact["receipt"] == first["receipt"] == default["receipt"]
    assert "sections" not in compact
    assert compact["section_count"] == len(first["sections"])
    assert compact["body_omitted_bytes"] == default["body_omitted_bytes"]
    assert compact["notice"]
    # 必要范围字段必须保留，范围变化不得误省
    for key in ("tool", "role", "action", "session", "workspace_id",
                "workspace_instance_id", "task_id", "step_id"):
        assert key in compact, key


def test_read_compact_receipt_interops_with_default(iso_root):
    """AC2：回执计算不含 compact 标志——默认与精简模式互相可去重，无新旧模式失配。"""
    first = cwctx.read_once(make_args(session="A", root=iso_root))
    via_compact = cwctx.read_once(make_args(session="A", prior=first["receipt"],
                                            root=iso_root, compact=True))
    assert via_compact["state"] == "unchanged"
    second = cwctx.read_once(make_args(session="A", root=iso_root, compact=True))
    via_default = cwctx.read_once(make_args(session="A", prior=second["receipt"],
                                            root=iso_root))
    assert via_default["state"] == "unchanged"
    assert via_compact["receipt"] == via_default["receipt"] == first["receipt"]


def test_read_compact_fresh_identical_to_default(iso_root):
    """AC2：首读时 --compact 与默认输出逐字节一致（保持原文、标志、溯源）。"""
    d = cwctx.read_once(make_args(session="CF", root=iso_root))
    c = cwctx.read_once(make_args(session="CF", root=iso_root, compact=True))
    assert d["state"] == "fresh"
    assert cwctx.canonical_json(d) == cwctx.canonical_json(c)


def test_read_compact_reread_identical_to_default(iso_root):
    """AC2：强制重读时 --compact 与默认输出逐字节一致。"""
    d = cwctx.read_once(make_args(session="CR", root=iso_root, re_read=True))
    c = cwctx.read_once(make_args(session="CR", root=iso_root, re_read=True,
                                  compact=True))
    assert d["state"] == "re-read"
    assert cwctx.canonical_json(d) == cwctx.canonical_json(c)


def test_read_compact_changed_identical_to_default(iso_root):
    """AC2：内容变化时 --compact 与默认输出逐字节一致（重发原文）。"""
    first = cwctx.read_once(make_args(session="A", root=iso_root))
    guide = iso_root / "docs" / "roles" / "executor.md"
    original = guide.read_bytes()
    guide.write_bytes(original + b"\n<!-- compact changed -->\n")
    try:
        d = cwctx.read_once(make_args(session="A", prior=first["receipt"],
                                      root=iso_root))
        c = cwctx.read_once(make_args(session="A", prior=first["receipt"],
                                      root=iso_root, compact=True))
        assert d["state"] == "changed"
        assert cwctx.canonical_json(d) == cwctx.canonical_json(c)
    finally:
        guide.write_bytes(original)


def test_read_compact_truncated_unchanged_not_short(iso_root):
    """AC2：截断时即使 unchanged 也不得短回执（与默认一致）。"""
    (iso_root / "docs" / "roles" / "reviewer.md").write_text(
        "# R\n\n## 按当前动作加载\n\n" + "长" * 500 + "\n", encoding="utf-8")
    first = cwctx.read_once(make_args(role="reviewer", action="entry", session="CT",
                                      root=iso_root, max_bytes=32))
    assert first["sections"][0]["truncated"] is True
    d = cwctx.read_once(make_args(role="reviewer", action="entry", session="CT",
                                  root=iso_root, prior=first["receipt"],
                                  max_bytes=32))
    c = cwctx.read_once(make_args(role="reviewer", action="entry", session="CT",
                                  root=iso_root, prior=first["receipt"],
                                  max_bytes=32, compact=True))
    assert d["state"] == "unchanged"
    assert cwctx.canonical_json(d) == cwctx.canonical_json(c)


def test_read_compact_shorter_than_default_unchanged(iso_root):
    """AC3：未变化回执须有实测字节减少。"""
    first = cwctx.read_once(make_args(session="A", root=iso_root))
    d = cwctx.read_once(make_args(session="A", prior=first["receipt"], root=iso_root))
    c = cwctx.read_once(make_args(session="A", prior=first["receipt"], root=iso_root,
                                  compact=True))
    assert len(cwctx.canonical_json(c)) < len(cwctx.canonical_json(d))


def test_read_compact_scope_change_not_suppressed(iso_root):
    """AC2：短回执后更换任务/会话等范围必须重发正文，不得误省。"""
    first = cwctx.read_once(make_args(session="A", task_id="T-1", root=iso_root,
                                      compact=True))
    same = cwctx.read_once(make_args(session="A", task_id="T-1",
                                     prior=first["receipt"], root=iso_root,
                                     compact=True))
    assert same["state"] == "unchanged"
    changed = cwctx.read_once(make_args(session="A", task_id="T-2",
                                        prior=first["receipt"], root=iso_root,
                                        compact=True))
    assert changed["state"] == "changed"
    assert all("body" in s for s in changed["sections"])
    cross = cwctx.read_once(make_args(session="B", task_id="T-1",
                                      prior=first["receipt"], root=iso_root,
                                      compact=True))
    assert cross["state"] == "changed"
    assert all("body" in s for s in cross["sections"])


def test_read_compact_no_long_term_cache(iso_root):
    """AC2：工具不保存状态——短回执后再次无 prior 读取仍返回完整原文。"""
    first = cwctx.read_once(make_args(session="A", root=iso_root, compact=True))
    assert first["state"] == "fresh"
    assert all("body" in s for s in first["sections"])
    again = cwctx.read_once(make_args(session="A", root=iso_root, compact=True))
    assert again["state"] == "fresh"
    assert all("body" in s for s in again["sections"])


def test_actions_compact_lists_all_and_examples(iso_root):
    """AC1：--compact 从现行 ACTIONS 枚举全部合法动作并给出可执行范式。"""
    default = cwctx.cmd_actions(make_args(role="executor", action="x", root=iso_root))
    compact = cwctx.cmd_actions(make_args(role="executor", action="x", root=iso_root,
                                          compact=True))
    assert compact["kind"] == "actions_compact"
    assert compact["actions"] == list(cwctx.ACTIONS["executor"])
    assert set(compact["actions"]) == set(default["actions"])
    assert compact["authority"] is False
    assert len(compact["examples"]) == len(cwctx.ACTIONS["executor"])
    for action, example in zip(compact["actions"], compact["examples"]):
        assert example == (
            "python scripts/cw_context_session.py --enable read "
            f"--role executor --action {action} --session <session>"
        ), example


def test_actions_compact_shorter_and_no_body_leak(iso_root):
    """AC1/AC3：动作清单须有实测字节减少且不泄露文档正文。"""
    default = cwctx.cmd_actions(make_args(role="adjudicator", action="x", root=iso_root))
    compact = cwctx.cmd_actions(make_args(role="adjudicator", action="x", root=iso_root,
                                          compact=True))
    assert len(cwctx.canonical_json(compact)) < len(cwctx.canonical_json(default))
    blob = cwctx.canonical_json(compact).decode("utf-8")
    for rel in cwctx.WHITELIST:
        text = (iso_root / rel).read_text(encoding="utf-8")
        assert text[:200] not in blob, rel


def test_cli_actions_compact_lists_all():
    out = parse(run_cli("--enable", "actions", "--role", "adjudicator", "--compact"))
    assert out["kind"] == "actions_compact"
    assert out["actions"] == list(cwctx.ACTIONS["adjudicator"])
    assert all("--role adjudicator" in ex and "--action " in ex
               for ex in out["examples"])


def test_cli_actions_compact_examples_executable():
    """AC1：示例范式替换 <session> 后必须真实可执行。"""
    out = parse(run_cli("--enable", "actions", "--role", "reviewer", "--compact"))
    env = {k: v for k, v in os.environ.items() if k != "CW_CONTEXT_ROOT"}
    env["PYTHONUTF8"] = "1"
    for example in out["examples"]:
        argv = example.replace("<session>", "exec-test").split()
        assert argv[0] == "python"
        argv[0] = sys.executable
        proc = subprocess.run(argv, capture_output=True, cwd=str(REPO_ROOT), env=env)
        assert proc.returncode == 0, example
        payload = json.loads(proc.stdout.decode("utf-8"))
        assert payload["kind"] == "read"
        assert payload["state"] == "fresh"
        assert payload["authority"] is False


def test_cli_actions_compact_shorter_than_default():
    c = run_cli("--enable", "actions", "--role", "executor", "--compact")
    d = run_cli("--enable", "actions", "--role", "executor")
    assert len(c.stdout) < len(d.stdout)


def test_cli_actions_bad_role_rejected():
    """AC1：错误角色须明确拒绝（argparse choices，退出码 2）。"""
    proc = run_cli("--enable", "actions", "--role", "nope")
    assert proc.returncode == 2


def test_cli_read_compact_unchanged_short_receipt():
    first = parse(run_cli("--enable", "read", "--role", "executor",
                          "--action", "claim", "--session", "cli-c"))
    second = parse(run_cli("--enable", "read", "--role", "executor",
                           "--action", "claim", "--session", "cli-c", "--compact",
                           "--prior", first["receipt"]))
    assert second["state"] == "unchanged"
    assert second["compact"] is True
    assert "sections" not in second
    assert second["receipt"] == first["receipt"]
    assert second["authority"] is False


def test_cli_read_compact_fresh_identical_to_default():
    a = run_cli("--enable", "read", "--role", "reviewer", "--action", "entry",
                "--session", "cli-f1")
    b = run_cli("--enable", "read", "--role", "reviewer", "--action", "entry",
                "--session", "cli-f1", "--compact")
    assert a.stdout == b.stdout


def test_cli_default_flag_off_output_unchanged():
    """AC1：不带 --compact 时输出保持默认形态（无 compact 键、unchanged 仍有节元数据）。"""
    first = parse(run_cli("--enable", "read", "--role", "executor",
                          "--action", "claim", "--session", "cli-d"))
    second = parse(run_cli("--enable", "read", "--role", "executor",
                           "--action", "claim", "--session", "cli-d",
                           "--prior", first["receipt"]))
    assert "compact" not in second
    assert second["sections"]
    assert all("body" not in s for s in second["sections"])
    assert second["body_omitted_bytes"] > 0


def test_cli_default_output_matches_baseline(tmp_path):
    """AC1：默认输出（不带 --compact）与冻结基线 5995cee3 逐字节一致。"""
    proc = subprocess.run(
        ["git", "show", f"{BASELINE_COMMIT}:scripts/cw_context_session.py"],
        capture_output=True, cwd=str(REPO_ROOT))
    assert proc.returncode == 0
    baseline = tmp_path / "cw_context_session_baseline.py"
    baseline.write_bytes(proc.stdout)
    env = {k: v for k, v in os.environ.items() if k != "CW_CONTEXT_ROOT"}
    env["CW_CONTEXT_SESSION_ENABLE"] = "1"
    env["PYTHONUTF8"] = "1"
    scenarios = [
        ("read", "--role", "executor", "--action", "claim", "--session", "base-1"),
        ("read", "--role", "executor", "--action", "claim", "--session", "base-1",
         "--mode", "text"),
        ("actions", "--role", "executor"),
    ]
    for scenario in scenarios:
        new = subprocess.run([sys.executable, str(TOOL), "--root", str(REPO_ROOT),
                              *scenario],
                             capture_output=True, cwd=str(REPO_ROOT), env=env)
        old = subprocess.run([sys.executable, str(baseline), "--root", str(REPO_ROOT),
                              *scenario],
                             capture_output=True, cwd=str(REPO_ROOT), env=env)
        assert new.returncode == old.returncode, scenario
        assert new.stdout == old.stdout, scenario
