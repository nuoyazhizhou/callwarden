#!/usr/bin/env python3
"""迁移冻结 CI 门禁（ADR-003 决定 5；Requirement 3 / Requirement 19 AC-1、AC-3）。

作用：
- 扫描 Python 生产代码（`cli/`、`server/`、`cicd/`）中的四类双实现信号：
  `import callwarden_core`、`from callwarden_core`、`sqlite3.connect(`、`CodeGraphDB(`。
- 检查 `rust_ext/Cargo.toml` 的 `[[bin]]` 数量与 `autobins` 取值。

两种模式：
- `no-new`（阶段 0 起默认）：基线清单之外的新出现即失败；Cargo 的 bin 数量与
  autobins 取值必须与基线一致。
- `zero`（阶段 4 之后）：任何 Python 命中即失败；`autobins` 必须显式为 `false`，
  且 `crate-type` 不得包含 `cdylib`。

基线清单（`scripts/ci/baselines/`）由 `--write-baseline` 生成，必须随评审提交，
不得在门禁运行中自动更新。
"""

from __future__ import annotations

import argparse
import re
import sys
from collections import Counter
from pathlib import Path

# 扫描目录（相对仓库根）
SCAN_DIRS = ("cli", "server", "cicd")

# 双实现信号：key 同时作为基线清单里的模式列
PATTERNS = {
    "import callwarden_core": re.compile(r"\bimport\s+callwarden_core\b"),
    "from callwarden_core": re.compile(r"\bfrom\s+callwarden_core\b"),
    "sqlite3.connect(": re.compile(r"\bsqlite3\.connect\("),
    "CodeGraphDB(": re.compile(r"\bCodeGraphDB\s*\("),
}

# 跳过目录
SKIP_DIR_NAMES = {"__pycache__", ".mypy_cache", ".pytest_cache", "node_modules"}

BASELINE_PY = "python_authority_refs.txt"
BASELINE_CARGO = "cargo_bins.txt"


def repo_root_default() -> Path:
    """仓库根：本脚本位于 <root>/scripts/ci/。"""
    return Path(__file__).resolve().parents[2]


def iter_python_files(root: Path):
    """遍历 SCAN_DIRS 下的生产 Python 文件。"""
    for dir_name in SCAN_DIRS:
        base = root / dir_name
        if not base.is_dir():
            continue
        for path in base.rglob("*.py"):
            if any(part in SKIP_DIR_NAMES for part in path.parts):
                continue
            yield path


def scan_python(root: Path) -> Counter:
    """统计 (模式 key, 相对路径) → 出现次数。"""
    findings: Counter = Counter()
    for path in iter_python_files(root):
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
        except OSError as exc:
            raise SystemExit(f"读取失败 {path}: {exc}") from exc
        rel = path.relative_to(root).as_posix()
        for key, pattern in PATTERNS.items():
            hits = len(pattern.findall(text))
            if hits:
                findings[(key, rel)] += hits
    return findings


def parse_cargo(root: Path) -> dict:
    """读取 rust_ext/Cargo.toml 的 bin 数量、autobins 值与 crate-type。"""
    cargo_path = root / "rust_ext" / "Cargo.toml"
    if not cargo_path.is_file():
        raise SystemExit(f"缺少 {cargo_path}，无法执行迁移冻结门禁")
    text = cargo_path.read_text(encoding="utf-8")

    bin_count = len(re.findall(r"^\s*\[\[bin\]\]\s*$", text, flags=re.MULTILINE))

    autobins = "absent"
    autobins_match = re.search(
        r"^\s*autobins\s*=\s*(true|false)\s*$", text, flags=re.MULTILINE | re.IGNORECASE
    )
    if autobins_match:
        autobins = autobins_match.group(1).lower()

    crate_type_match = re.search(
        r"^\s*crate-type\s*=\s*\[(.*?)\]", text, flags=re.MULTILINE | re.DOTALL
    )
    crate_type = crate_type_match.group(1) if crate_type_match else ""
    has_cdylib = "cdylib" in crate_type

    return {
        "bin_count": bin_count,
        "autobins": autobins,
        "has_cdylib": has_cdylib,
    }


def read_python_baseline(baseline_dir: Path) -> Counter:
    """读取 Python 基线清单；缺失即 fail-closed。"""
    path = baseline_dir / BASELINE_PY
    if not path.is_file():
        raise SystemExit(
            f"缺少基线清单 {path}；请先用 --write-baseline 生成并随评审提交"
        )
    baseline: Counter = Counter()
    for lineno, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = raw.rstrip("\n").split("\t")
        if len(parts) != 3:
            raise SystemExit(f"{path}:{lineno} 格式错误，应为 <模式>\\t<路径>\\t<次数>")
        key, rel, count_text = parts
        if key not in PATTERNS:
            raise SystemExit(f"{path}:{lineno} 未知模式 {key!r}")
        if not count_text.isdigit():
            raise SystemExit(f"{path}:{lineno} 次数不是非负整数：{count_text!r}")
        baseline[(key, rel)] += int(count_text)
    return baseline


def read_cargo_baseline(baseline_dir: Path) -> dict:
    """读取 Cargo 基线；缺失即 fail-closed。"""
    path = baseline_dir / BASELINE_CARGO
    if not path.is_file():
        raise SystemExit(
            f"缺少基线清单 {path}；请先用 --write-baseline 生成并随评审提交"
        )
    values: dict = {}
    for lineno, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if "=" not in line:
            raise SystemExit(f"{path}:{lineno} 格式错误，应为 key=value")
        key, value = line.split("=", 1)
        values[key.strip()] = value.strip()
    if "bin_count" not in values or "autobins" not in values:
        raise SystemExit(f"{path} 缺少 bin_count / autobins 字段")
    if not values["bin_count"].isdigit():
        raise SystemExit(f"{path} bin_count 不是非负整数：{values['bin_count']!r}")
    values["bin_count"] = int(values["bin_count"])
    return values


def write_baselines(root: Path, baseline_dir: Path) -> None:
    """按当前仓库状态生成基线清单。"""
    baseline_dir.mkdir(parents=True, exist_ok=True)
    findings = scan_python(root)
    py_lines = [
        "# 迁移冻结 Python 基线：<模式>\\t<相对路径>\\t<出现次数>",
        "# 阶段 0 采集（ADR-003 决定 5 / Requirement 3、19）。新增行必须经评审。",
    ]
    for (key, rel), count in sorted(findings.items(), key=lambda item: (item[0][1], item[0][0])):
        py_lines.append(f"{key}\t{rel}\t{count}")
    (baseline_dir / BASELINE_PY).write_text("\n".join(py_lines) + "\n", encoding="utf-8")

    cargo = parse_cargo(root)
    cargo_lines = [
        "# 迁移冻结 Cargo 基线（阶段 0 采集）",
        f"bin_count={cargo['bin_count']}",
        f"autobins={cargo['autobins']}",
    ]
    (baseline_dir / BASELINE_CARGO).write_text(
        "\n".join(cargo_lines) + "\n", encoding="utf-8"
    )
    print(f"基线已写入 {baseline_dir}（Python 命中 {len(findings)} 组）")


def check_no_new(root: Path, baseline_dir: Path) -> list[str]:
    """不得新增模式：基线之外的新出现、超量出现均失败。"""
    problems: list[str] = []
    baseline = read_python_baseline(baseline_dir)
    findings = scan_python(root)

    for (key, rel), count in sorted(findings.items()):
        allowed = baseline.get((key, rel), 0)
        if count > allowed:
            problems.append(
                f"{rel}: {key} 出现 {count} 次，超出基线 {allowed} 次（禁止新增双实现）"
            )

    cargo = parse_cargo(root)
    cargo_base = read_cargo_baseline(baseline_dir)
    if cargo["bin_count"] != cargo_base["bin_count"]:
        problems.append(
            f"rust_ext/Cargo.toml [[bin]] 数量 {cargo['bin_count']} 与基线 "
            f"{cargo_base['bin_count']} 不一致（禁止新增二进制入口）"
        )
    if cargo["autobins"] != cargo_base["autobins"]:
        problems.append(
            f"rust_ext/Cargo.toml autobins={cargo['autobins']} 与基线 "
            f"{cargo_base['autobins']} 不一致"
        )
    return problems


def check_zero(root: Path, baseline_dir: Path) -> list[str]:
    """必须为零模式（阶段 4 之后）：Python 命中必须为 0，Cargo 必须收敛。"""
    problems: list[str] = []
    findings = scan_python(root)
    for (key, rel), count in sorted(findings.items()):
        problems.append(f"{rel}: {key} 出现 {count} 次（阶段 4 后要求为 0）")

    cargo = parse_cargo(root)
    if cargo["autobins"] != "false":
        problems.append(
            f"rust_ext/Cargo.toml 的 autobins 必须显式为 false（当前 {cargo['autobins']}）"
        )
    if cargo["has_cdylib"]:
        problems.append("rust_ext/Cargo.toml 的 crate-type 不得包含 cdylib（阶段 4 后）")
    return problems


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="迁移冻结 CI 门禁：禁止新增 Python/Rust 双实现"
    )
    parser.add_argument(
        "--mode",
        choices=("no-new", "zero"),
        default="no-new",
        help="no-new=基线之外新出现即失败（阶段 0 起默认）；zero=要求零命中（阶段 4 后）",
    )
    parser.add_argument(
        "--root",
        default="",
        help="仓库根目录（默认按脚本位置推导）",
    )
    parser.add_argument(
        "--baselines-dir",
        default="",
        help="基线清单目录（默认 <root>/scripts/ci/baselines）",
    )
    parser.add_argument(
        "--write-baseline",
        action="store_true",
        help="按当前仓库状态重写基线清单（仅在评审通过时使用）",
    )
    args = parser.parse_args(argv)

    root = Path(args.root).resolve() if args.root else repo_root_default()
    if not root.is_dir():
        print(f"仓库根不存在：{root}", file=sys.stderr)
        return 2
    baseline_dir = (
        Path(args.baselines_dir).resolve()
        if args.baselines_dir
        else root / "scripts" / "ci" / "baselines"
    )

    if args.write_baseline:
        write_baselines(root, baseline_dir)
        return 0

    if args.mode == "zero":
        problems = check_zero(root, baseline_dir)
    else:
        problems = check_no_new(root, baseline_dir)

    if problems:
        print("✗ 迁移冻结门禁失败：", file=sys.stderr)
        for problem in problems:
            print(f"  - {problem}", file=sys.stderr)
        return 1

    print(f"✓ 迁移冻结门禁通过（mode={args.mode}, root={root}）")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
