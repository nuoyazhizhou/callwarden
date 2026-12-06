#!/usr/bin/env python3
"""发布物检查 CI 门禁（ADR-003 / Requirement 15.6）。

阶段 4 后 Rust 侧只剩 `cw-daemon` 一个二进制，PyO3 扩展
（`callwarden_core`）与 Rust CLI 二进制（`cw.exe` / `cw-client.exe`）
已删除。本脚本扫描发布产物（默认 `dist/`），确保这些已删除的二进制
与扩展没有被重新打进发布物：

- 目录/文件系统层面：命中 `cw.exe`、`cw-client.exe`、`cw-client`
  （POSIX）或任意 `callwarden_core*` 扩展（.pyd/.so/.dll/.dylib）即失败；
- 归档层面：`.whl` / `.zip` / `.tar.gz` / `.tgz` 内部条目同样检查。

用法：
    python scripts/ci/check_release_artifacts.py [--path dist]

退出码：0=通过；1=发现禁用产物；2=路径缺失或读取失败（fail-closed）。
"""

from __future__ import annotations

import argparse
import re
import sys
import tarfile
import zipfile
from pathlib import Path

# 禁止出现在发布物中的文件名（大小写不敏感）
FORBIDDEN_NAMES = {
    "cw.exe",
    "cw-client.exe",
    "cw-client",
}

# 禁止出现的扩展名模块（callwarden_core.*）
FORBIDDEN_MODULE_RE = re.compile(
    r"^callwarden_core(?:[.-].*)?\.(?:pyd|so|dll|dylib)$", re.IGNORECASE
)

ARCHIVE_SUFFIXES = (".whl", ".zip", ".tar.gz", ".tgz", ".tar")


def is_forbidden(name: str) -> bool:
    """判断单个条目名是否属于禁用发布物。"""
    base = name.replace("\\", "/").rsplit("/", 1)[-1]
    if base.lower() in FORBIDDEN_NAMES:
        return True
    return bool(FORBIDDEN_MODULE_RE.match(base))


def scan_archive(path: Path) -> list[str]:
    """扫描归档内部条目，返回命中的禁用名列表。"""
    hits: list[str] = []
    name = path.name.lower()
    try:
        if name.endswith((".whl", ".zip")):
            with zipfile.ZipFile(path) as zf:
                for entry in zf.namelist():
                    if is_forbidden(entry):
                        hits.append(f"{path.name}!{entry}")
        elif name.endswith(ARCHIVE_SUFFIXES):
            with tarfile.open(path) as tf:
                for member in tf.getmembers():
                    if is_forbidden(member.name):
                        hits.append(f"{path.name}!{member.name}")
    except (OSError, zipfile.BadZipFile, tarfile.TarError) as exc:
        print(f"读取归档失败 {path}: {exc}", file=sys.stderr)
        raise SystemExit(2) from exc
    return hits


def scan_path(root: Path) -> list[str]:
    """递归扫描目录（或单文件），返回禁用产物命中列表。"""
    if not root.exists():
        print(f"发布物路径不存在：{root}（fail-closed）", file=sys.stderr)
        raise SystemExit(2)

    hits: list[str] = []
    targets = [root] if root.is_file() else sorted(root.rglob("*"))
    for path in targets:
        if not path.is_file():
            continue
        rel = path.name if root.is_file() else path.relative_to(root).as_posix()
        if is_forbidden(path.name):
            hits.append(rel)
            continue
        if path.name.lower().endswith(ARCHIVE_SUFFIXES):
            hits.extend(scan_archive(path))
    return hits


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="发布物检查：禁止已删除的 Rust 二进制与 PyO3 扩展回流"
    )
    parser.add_argument(
        "--path",
        default="dist",
        help="发布产物路径（默认 dist/，相对当前工作目录）",
    )
    args = parser.parse_args(argv)

    root = Path(args.path)
    hits = scan_path(root)
    if hits:
        print("✗ 发布物检查失败：发现已删除的二进制/扩展：", file=sys.stderr)
        for hit in hits:
            print(f"  - {hit}", file=sys.stderr)
        return 1

    print(f"✓ 发布物检查通过（{root}：无 cw.exe / cw-client.exe / callwarden_core）")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
