#!/usr/bin/env python3
"""属性测试覆盖矩阵门禁（tasks.md 5.4 / Requirement 19 AC-5）。

校验 design §「属性测试」列出的 **CP-01 至 CP-23** 是否都有对应属性测试，且
随机化属性的迭代次数不少于 `--min-iterations`（默认 100）。

判定口径（逐 CP）：

1. **存在性**：`rust_ext/tests/**.rs` 或 `rust_ext/src/**.rs` 中至少一个文件提到
   `CP-xx` 标记（`Property N: ...（CP-xx）` 或测试名注释均可）。
2. **迭代量**：同一文件内必须能读出迭代证据，取下列三种写法的**最大值**：
   - `ITERATIONS: usize = N` / `const ITERATIONS: usize = N`
   - `for _ in 0..N`
   - `// cw-property-iterations: N`
   最大迭代数 `< --min-iterations` 即判定不合格（"没写清迭代次数"同样不合格，
   不接受模糊表述）。

**fail-closed**：缺少属性测试、迭代数不足、来源目录不存在，任一情况都返回
非零退出码；`--allow-pending` 仅用于阶段 1 的过渡记录（打印 WARN 并返回 0），
阶段 2/3 的 CP 测试落地后必须去掉该开关接入 CI。

退出码：0 = 全部合格（或 `--allow-pending` 下仅存在待补项）；1 = 门禁失败；2 = 用法/环境错误。

用法：

```text
python scripts/ci/check_property_coverage.py                  # CI 严格模式
python scripts/ci/check_property_coverage.py --allow-pending   # 阶段 1 过渡记录
python scripts/ci/check_property_coverage.py --json-out out.json
```
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path
from typing import Any

TOTAL_CPS = 23
CP_IDS = [f"CP-{index:02d}" for index in range(1, TOTAL_CPS + 1)]

ITERATION_PATTERNS = (
    re.compile(r"ITERATIONS\s*:\s*usize\s*=\s*(\d+)"),
    re.compile(r"for\s+_\s+in\s+0\.\.(\d+)"),
    re.compile(r"cw-property-iterations:\s*(\d+)"),
)


def repo_root_default() -> Path:
    """仓库根：本脚本位于 <root>/scripts/ci/。"""
    return Path(__file__).resolve().parents[2]


def iter_rust_files(tests_dir: Path, src_dir: Path):
    """遍历属性测试可能所在的 Rust 文件。"""
    for base in (tests_dir, src_dir):
        if not base.is_dir():
            continue
        for path in base.rglob("*.rs"):
            if "target" in path.parts:
                continue
            yield path


def max_iterations(text: str) -> int:
    """提取文件内声明的最大迭代次数（无声明返回 0）。"""
    values: list[int] = []
    for pattern in ITERATION_PATTERNS:
        for match in pattern.finditer(text):
            try:
                values.append(int(match.group(1)))
            except ValueError:
                continue
    return max(values) if values else 0


def collect(tests_dir: Path, src_dir: Path) -> dict[str, list[dict[str, Any]]]:
    """CP → 证据文件列表（含该文件的最大迭代数）。"""
    evidence: dict[str, list[dict[str, Any]]] = {cp: [] for cp in CP_IDS}
    for path in iter_rust_files(tests_dir, src_dir):
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
        except OSError as exc:
            raise SystemExit(f"读取失败 {path}: {exc}") from exc
        if "CP-" not in text:
            continue
        iterations = max_iterations(text)
        for cp in CP_IDS:
            if cp in text:
                evidence[cp].append(
                    {"file": str(path), "iterations": iterations}
                )
    return evidence


def evaluate(
    evidence: dict[str, list[dict[str, Any]]], min_iterations: int
) -> tuple[list[str], list[dict[str, Any]]]:
    """返回 (未通过 CP 列表, 逐 CP 矩阵行)。"""
    failing: list[str] = []
    matrix: list[dict[str, Any]] = []
    for cp in CP_IDS:
        files = evidence.get(cp, [])
        best = max((entry["iterations"] for entry in files), default=0)
        if not files:
            reason = "缺少属性测试"
            failing.append(cp)
        elif best < min_iterations:
            reason = f"迭代次数 {best} < {min_iterations}"
            failing.append(cp)
        else:
            reason = "ok"
        matrix.append(
            {
                "cp": cp,
                "status": "ok" if reason == "ok" else "fail",
                "reason": reason,
                "files": [entry["file"] for entry in files],
                "max_iterations": best,
            }
        )
    return failing, matrix


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="属性测试覆盖矩阵门禁（CP-01..CP-23，fail-closed）"
    )
    parser.add_argument(
        "--repo-root", type=Path, default=repo_root_default(), help="仓库根"
    )
    parser.add_argument(
        "--tests-dir",
        type=Path,
        help="属性测试目录（默认 <repo-root>/rust_ext/tests）",
    )
    parser.add_argument(
        "--src-dir",
        type=Path,
        help="内联属性测试源码目录（默认 <repo-root>/rust_ext/src）",
    )
    parser.add_argument(
        "--min-iterations",
        type=int,
        default=100,
        help="每个 CP 的最小迭代次数（默认 100）",
    )
    parser.add_argument(
        "--allow-pending",
        action="store_true",
        help="阶段 1 过渡：待补 CP 只告警不失败（阶段 2/3 后必须去掉）",
    )
    parser.add_argument("--json-out", type=Path, help="写入矩阵 JSON 证据")
    args = parser.parse_args(argv)

    tests_dir = args.tests_dir or (args.repo_root / "rust_ext" / "tests")
    src_dir = args.src_dir or (args.repo_root / "rust_ext" / "src")
    if not tests_dir.is_dir():
        print(f"[property-coverage] 缺少测试目录 {tests_dir}", file=sys.stderr)
        return 2
    if args.min_iterations <= 0:
        print("[property-coverage] --min-iterations 必须为正整数", file=sys.stderr)
        return 2

    evidence = collect(tests_dir, src_dir)
    failing, matrix = evaluate(evidence, args.min_iterations)

    covered = len(CP_IDS) - len(failing)
    print(
        f"[property-coverage] {covered}/{len(CP_IDS)} CP 合格"
        f"（min_iterations={args.min_iterations}，tests={tests_dir}）"
    )
    for row in matrix:
        if row["status"] != "ok":
            print(f"  - {row['cp']}: {row['reason']}")

    if args.json_out is not None:
        payload = {
            "covered": covered,
            "total": len(CP_IDS),
            "min_iterations": args.min_iterations,
            "failing": failing,
            "matrix": matrix,
        }
        try:
            args.json_out.parent.mkdir(parents=True, exist_ok=True)
            args.json_out.write_text(
                json.dumps(payload, ensure_ascii=False, indent=2) + "\n",
                encoding="utf-8",
            )
        except OSError as exc:
            print(f"[property-coverage] 写入 {args.json_out} 失败：{exc}", file=sys.stderr)
            return 2

    if failing and not args.allow_pending:
        print(
            f"[property-coverage] FAIL: {len(failing)} 个 CP 未达标 "
            f"({', '.join(failing)})；Req 19 AC-5 要求 CP-01..CP-23 全覆盖且迭代 >= {args.min_iterations}",
            file=sys.stderr,
        )
        return 1
    if failing:
        print(
            f"[property-coverage] WARN: --allow-pending 下仍有 {len(failing)} 个待补 CP "
            f"({', '.join(failing)})，阶段 2/3 落地后必须转为严格模式",
            file=sys.stderr,
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
