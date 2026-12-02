#!/usr/bin/env python3
"""启动基准门禁（tasks.md 5.3 / Requirement 12 AC-9、Requirement 19 AC-4、AC-7）。

作用：运行 `rust_ext/benches/startup_bench.rs`（libtest 测试目标），解析它输出的
`CW_STARTUP_BENCH {...}` 机器可读行，对两个库规模的启动成本做 fail-closed 判定：

1. **比值门禁（Req 19 AC-4）**：大库 / 小库的启动中位耗时比值不得超过
   `--threshold-ratio`（默认 2.0）。指纹改造后启动成本应与库大小无关。
2. **绝对门禁（Req 12 AC-9）**：当最大实测规模 >= `--require-large-mb`
   （默认 1600，即 1.6 GB 级）时，指纹阶段中位耗时必须 < `--max-fingerprint-ms`
   （默认 1000 ms）。
3. **缺失即失败（Req 19 AC-7）**：以下任一情况都判定门禁失败，绝不把「没跑」
   当成「通过」——
   - `cargo` 无法启动、超时、非零退出；
   - 输出中没有 `CW_STARTUP_BENCH` 测量行；
   - 测量值不足两个不同规模；
   - 基准被跳过（`running 0 tests` / `test result: ok. 0 passed`）；
   - 任何测量行 JSON 损坏或缺字段。

退出码：0 = 通过；1 = 门禁失败；2 = 基础设施/用法错误（CI 同样视为失败）。

本地快速验证（不写 GB 级库）：

```text
python scripts/ci/check_startup_bench.py --require-large-mb 0
```
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path
from typing import Any

MEASUREMENT_PREFIX = "CW_STARTUP_BENCH "
BENCH_TARGET = "startup_bench"
REQUIRED_FIELDS = ("db_mb", "bytes", "fingerprint_ms", "startup_ms", "iterations")
SKIP_MARKERS = ("running 0 tests", "test result: ok. 0 passed")


def repo_root_default() -> Path:
    """仓库根：本脚本位于 <root>/scripts/ci/。"""
    return Path(__file__).resolve().parents[2]


def parse_measurements(text: str) -> list[dict[str, Any]]:
    """从 cargo 输出中提取测量行；格式错误直接抛 ValueError。"""
    measurements: list[dict[str, Any]] = []
    for line in text.splitlines():
        stripped = line.strip()
        if MEASUREMENT_PREFIX not in stripped:
            continue
        payload = stripped.split(MEASUREMENT_PREFIX, 1)[1].strip()
        try:
            record = json.loads(payload)
        except json.JSONDecodeError as exc:
            raise ValueError(f"测量行不是合法 JSON: {payload!r} ({exc})") from exc
        if not isinstance(record, dict):
            raise ValueError(f"测量行必须是 JSON 对象: {payload!r}")
        missing = [field for field in REQUIRED_FIELDS if field not in record]
        if missing:
            raise ValueError(f"测量行缺少字段 {missing}: {payload!r}")
        for field in ("fingerprint_ms", "startup_ms"):
            value = record[field]
            if not isinstance(value, (int, float)) or value < 0:
                raise ValueError(f"测量行 {field} 必须是非负数: {payload!r}")
        measurements.append(record)
    return measurements


def run_bench(
    rust_ext: Path,
    cargo: str,
    timeout: int,
) -> tuple[int, str]:
    """运行基准测试目标；返回 (退出码, 合并输出)。"""
    cmd = [
        cargo,
        "test",
        "--no-default-features",
        "--features",
        "sqlite-bundled",
        "--bench",
        BENCH_TARGET,
        "--",
        "--ignored",
        "--nocapture",
    ]
    env = dict(os.environ)
    env.setdefault("RUST_BACKTRACE", "1")
    try:
        proc = subprocess.run(
            cmd,
            cwd=str(rust_ext),
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
            env=env,
        )
    except FileNotFoundError as exc:
        raise SystemExit(f"无法启动 {cargo!r}: {exc}") from exc
    except subprocess.TimeoutExpired as exc:
        output = exc.output or ""
        if isinstance(output, bytes):
            output = output.decode("utf-8", "replace")
        raise SystemExit(f"基准超时（{timeout}s）\n{output}") from exc
    return proc.returncode, proc.stdout or ""


def evaluate(
    measurements: list[dict[str, Any]],
    threshold_ratio: float,
    max_fingerprint_ms: float,
    require_large_mb: float,
) -> tuple[bool, list[str], dict[str, Any]]:
    """按三条门禁判定；返回 (是否通过, 失败原因列表, 摘要)。"""
    failures: list[str] = []
    if len(measurements) < 2:
        failures.append(
            f"需要两个库规模的测量值，实际 {len(measurements)} 个（Req 19 AC-7：缺失即失败）"
        )
        return False, failures, {}

    sizes = sorted(measurements, key=lambda record: float(record["db_mb"]))
    small, large = sizes[0], sizes[-1]
    if float(large["db_mb"]) <= float(small["db_mb"]):
        failures.append(
            f"两个规模必须不同：{small['db_mb']} MB 与 {large['db_mb']} MB"
        )

    small_startup = max(float(small["startup_ms"]), 1e-3)
    large_startup = float(large["startup_ms"])
    ratio = large_startup / small_startup
    if ratio > threshold_ratio:
        failures.append(
            f"启动时间比值 {ratio:.2f} 超过阈值 {threshold_ratio:.2f}"
            f"（{small['db_mb']} MB: {small_startup:.3f} ms → "
            f"{large['db_mb']} MB: {large_startup:.3f} ms）"
        )

    large_fp = float(large["fingerprint_ms"])
    if require_large_mb > 0 and float(large["db_mb"]) >= require_large_mb:
        if large_fp >= max_fingerprint_ms:
            failures.append(
                f"指纹阶段中位耗时 {large_fp:.1f} ms 未达到 < {max_fingerprint_ms:.0f} ms"
                f"（{large['db_mb']} MB，Req 12 AC-9）"
            )
    elif require_large_mb > 0:
        failures.append(
            f"最大实测规模 {large['db_mb']} MB 小于要求的 {require_large_mb:.0f} MB，"
            "无法验证 1.6 GB 级门禁（Req 12 AC-9 / 19 AC-7）"
        )

    summary = {
        "small": {
            "db_mb": small["db_mb"],
            "startup_ms": small_startup,
            "fingerprint_ms": float(small["fingerprint_ms"]),
        },
        "large": {
            "db_mb": large["db_mb"],
            "startup_ms": large_startup,
            "fingerprint_ms": large_fp,
        },
        "startup_ratio": round(ratio, 4),
        "threshold_ratio": threshold_ratio,
        "max_fingerprint_ms": max_fingerprint_ms,
        "require_large_mb": require_large_mb,
        "measurements": measurements,
    }
    return not failures, failures, summary


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="启动基准门禁（fail-closed；无测量值即失败）"
    )
    parser.add_argument(
        "--repo-root",
        type=Path,
        default=repo_root_default(),
        help="仓库根（默认由脚本位置推导）",
    )
    parser.add_argument("--cargo", default=os.environ.get("CARGO", "cargo"))
    parser.add_argument("--timeout", type=int, default=1800, help="基准超时秒数")
    parser.add_argument(
        "--threshold-ratio",
        type=float,
        default=2.0,
        help="大库/小库启动中位耗时比值上限（默认 2.0）",
    )
    parser.add_argument(
        "--max-fingerprint-ms",
        type=float,
        default=1000.0,
        help="1.6 GB 级库指纹阶段中位耗时上限（默认 1000 ms）",
    )
    parser.add_argument(
        "--require-large-mb",
        type=float,
        default=1600.0,
        help="要求达到的最大库规模（MB，默认 1600；本地快速验证传 0 关闭）",
    )
    parser.add_argument(
        "--measurements",
        type=Path,
        help="直接解析既有 cargo 输出文件（跳过运行，用于离线复核）",
    )
    parser.add_argument("--json-out", type=Path, help="把判定摘要写入 JSON 证据文件")
    args = parser.parse_args(argv)

    if args.measurements is not None:
        try:
            text = args.measurements.read_text(encoding="utf-8", errors="replace")
        except OSError as exc:
            print(f"[startup-bench] 无法读取 {args.measurements}: {exc}", file=sys.stderr)
            return 2
        exit_code = 0
    else:
        rust_ext = args.repo_root / "rust_ext"
        if not rust_ext.is_dir():
            print(f"[startup-bench] 缺少 {rust_ext}，无法运行基准", file=sys.stderr)
            return 2
        exit_code, text = run_bench(rust_ext, args.cargo, args.timeout)

    if exit_code != 0:
        print(
            f"[startup-bench] 基准进程非零退出（{exit_code}），按门禁失败处理\n{text}",
            file=sys.stderr,
        )
        return 1

    for marker in SKIP_MARKERS:
        if marker in text:
            print(
                f"[startup-bench] 基准被跳过（命中 {marker!r}），"
                "Req 19 AC-7 要求缺失测量即失败",
                file=sys.stderr,
            )
            return 1

    try:
        measurements = parse_measurements(text)
    except ValueError as exc:
        print(f"[startup-bench] 测量行解析失败：{exc}", file=sys.stderr)
        return 1

    if not measurements:
        print(
            "[startup-bench] 未发现任何 CW_STARTUP_BENCH 测量行，"
            "Req 19 AC-7 要求缺失测量即失败",
            file=sys.stderr,
        )
        return 1

    passed, failures, summary = evaluate(
        measurements,
        args.threshold_ratio,
        args.max_fingerprint_ms,
        args.require_large_mb,
    )

    if args.json_out is not None:
        payload = {
            "passed": passed,
            "failures": failures,
            "summary": summary,
        }
        try:
            args.json_out.parent.mkdir(parents=True, exist_ok=True)
            args.json_out.write_text(
                json.dumps(payload, ensure_ascii=False, indent=2) + "\n",
                encoding="utf-8",
            )
        except OSError as exc:
            print(f"[startup-bench] 写入 {args.json_out} 失败：{exc}", file=sys.stderr)
            return 2

    if not passed:
        for reason in failures:
            print(f"[startup-bench] FAIL: {reason}", file=sys.stderr)
        return 1

    print(
        "[startup-bench] PASS "
        f"startup_ratio={summary['startup_ratio']:.2f}"
        f" (<= {args.threshold_ratio:.2f}) "
        f"large_fingerprint_ms={summary['large']['fingerprint_ms']:.1f}"
        f" ({summary['large']['db_mb']} MB)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
