#!/usr/bin/env python3
"""Cargo 产物 CI 门禁（Requirement 19 AC-3；tasks.md 21.1）。

校验 `rust_ext/Cargo.toml` 的产物声明，防止阶段 4 收敛结果被回退：

1. `autobins` 必须显式为 `false`——禁止 `src/bin/*` 自动发现未声明二进制；
2. `[[bin]]` 数量必须为 1，且 name 为 `cw-daemon`（唯一发布二进制）；
3. `[lib] crate-type` 不得包含 `cdylib`——阶段 4（任务 20.7）起不再构建
   Python 扩展，`callwarden_core` 只以 `rlib` 形式供 daemon/tests 链接。

用法：
    python scripts/ci/check_cargo_bins.py [--manifest rust_ext/Cargo.toml]

退出码：0 通过；1 任一规则不满足。
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

EXPECTED_BIN_NAME = "cw-daemon"
EXPECTED_BIN_COUNT = 1


def repo_root_default() -> Path:
    """仓库根：本脚本位于 <root>/scripts/ci/。"""
    return Path(__file__).resolve().parents[2]


def read_text(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def parse_autobins(text: str) -> str:
    """返回 'true' / 'false' / 'absent'。"""
    match = re.search(
        r"^\s*autobins\s*=\s*(true|false)\s*$", text, flags=re.MULTILINE | re.IGNORECASE
    )
    return match.group(1).lower() if match else "absent"


def parse_crate_type(text: str) -> str:
    match = re.search(
        r"^\s*crate-type\s*=\s*\[(.*?)\]", text, flags=re.MULTILINE | re.DOTALL
    )
    return match.group(1) if match else ""


def parse_bin_names(text: str) -> list[str]:
    """解析所有 `[[bin]]` 段的 name 字段。"""
    names: list[str] = []
    for block in re.split(r"^\s*\[\[bin\]\]\s*$", text, flags=re.MULTILINE)[1:]:
        # 段内容截止到下一个表头
        body = re.split(r"^\s*\[", block, maxsplit=1, flags=re.MULTILINE)[0]
        match = re.search(r'^\s*name\s*=\s*"([^"]+)"', body, flags=re.MULTILINE)
        names.append(match.group(1) if match else "<missing>")
    return names


def check(manifest: Path) -> list[str]:
    if not manifest.is_file():
        return [f"Cargo.toml 不存在：{manifest}"]

    text = read_text(manifest)
    violations: list[str] = []

    autobins = parse_autobins(text)
    if autobins != "false":
        violations.append(
            f"autobins 必须显式为 false（当前 {autobins}）；"
            "禁止 src/bin/* 自动发现未声明二进制"
        )

    bin_names = parse_bin_names(text)
    if len(bin_names) != EXPECTED_BIN_COUNT:
        violations.append(
            f"[[bin]] 数量必须为 {EXPECTED_BIN_COUNT}（当前 {len(bin_names)}：{bin_names}）"
        )
    elif bin_names[0] != EXPECTED_BIN_NAME:
        violations.append(
            f"唯一 [[bin]] 必须名为 {EXPECTED_BIN_NAME}（当前 {bin_names[0]}）"
        )

    crate_type = parse_crate_type(text)
    if not crate_type:
        violations.append("缺少 [lib] crate-type 声明（阶段 4 要求显式 [\"rlib\"]）")
    elif "cdylib" in crate_type:
        violations.append(
            "crate-type 不得包含 cdylib（阶段 4 起不再构建 Python 扩展；当前 "
            f"[{crate_type.strip()}]）"
        )

    return violations


def main(argv: list[str] | None = None) -> int:
    root = repo_root_default()
    parser = argparse.ArgumentParser(description="Cargo 产物 CI 门禁")
    parser.add_argument(
        "--manifest",
        default=str(root / "rust_ext" / "Cargo.toml"),
        help="Cargo.toml 路径（默认 rust_ext/Cargo.toml）",
    )
    args = parser.parse_args(argv)

    manifest = Path(args.manifest)
    violations = check(manifest)
    if violations:
        print(f"✗ Cargo 产物门禁失败：{manifest}")
        for item in violations:
            print(f"  - {item}")
        return 1

    print(f"✓ Cargo 产物门禁通过（autobins=false, [[bin]]={EXPECTED_BIN_NAME}, crate-type 无 cdylib）")
    return 0


if __name__ == "__main__":
    sys.exit(main())
