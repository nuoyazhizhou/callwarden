"""Python 薄客户端 `--timing` 诊断选项（tasks.md 1.3 / design §3.1）

设计基线：`.kiro/specs/architecture-adr-convergence/design.md` §3.1
（命令耗时四段拆分 S1–S4 + `TimingReport`）、§3 组件 8（ThinClient.call(timing=True)）；
Requirements 13.2。

职责（全部在客户端侧，不含业务逻辑、不打开数据库）：

- 解析诊断开关：`--timing` 命令行 flag 或环境变量 `CW_TIMING=1`；
- `CW_TIMING=1`（或 flag）转成请求头 `X-CW-Timing: 1`，供传输层附加；
- 采集 S1（CLI 启动 → 请求发出）与 S2（请求发出 → 读完响应）；
- 把 S1/S2 与 daemon 返回的 `TimingReport`（含 S3/S4 派生值）合并，
  进程退出时输出**一行 JSON**。

与 daemon 的分工：S3/S4 与 `sql_statements` 只有 daemon 能采集（Rust
`daemon::diagnostics::timing`，tasks.md 1.2）。本模块不伪造这些字段：
传输层尚未接线时 `daemon` 段为 `null`，`segments` 里对应项也为 `null`。

接线方式（传输层唯一入口）：在 HTTP 请求构造处调用 [`request_headers`] 取头，
在请求发出/响应读完处调用 [`mark_request_sent`] / [`mark_response_received`]。
本 step 的冻结 scope 只含 `cli/timing_option.py` 与 `cli/main.py` 的单点挂接，
传输层（`server/daemon_client.py`）的调用点不在其中，已在 task.report 登记为治理缺口。
"""

from __future__ import annotations

import atexit
import json
import logging
import os
import sys
import time
from typing import Any, Dict, List, Optional

logger = logging.getLogger(__name__)

#: 诊断开关的环境变量名（design §3.1：客户端把 CW_TIMING=1 转成请求头）
TIMING_ENV = "CW_TIMING"

#: 诊断开关对应的请求头名（与 daemon 侧 `timing::TIMING_HEADER` 一致）
TIMING_HEADER = "X-CW-Timing"

#: 与 daemon `TimingFlag::from_header_value` 一致的开启取值（小写比较）
_ENABLED_VALUES = frozenset({"1", "true"})

#: 进程内最早可观测的单调时刻（模块 import 时刻）。
#: S1 的理论起点是 OS 记录的进程创建时间，Python 侧读不到；本模块由
#: `cli.main` 在参数解析前导入，因此这里是 CLI 侧最接近的可用起点。
_PROCESS_START_MONO = time.monotonic()

#: 全局会话单例（None = 诊断未启用）
_SESSION: Optional["TimingSession"] = None


class TimingSession:
    """一次 CLI 调用的计时会话（S1/S2 客户端段 + daemon 报告合并）"""

    def __init__(self, trigger: str) -> None:
        """初始化。

        Args:
            trigger: 触发来源，`flag`（`--timing`）或 `env`（`CW_TIMING=1`），用于留痕。
        """
        self.trigger = trigger
        #: S1 起点（单调时钟，秒）
        self.s1_start_mono = _PROCESS_START_MONO
        #: 请求发出时刻（单调时钟，秒）
        self.t_request_sent: Optional[float] = None
        #: 响应读完时刻（单调时钟，秒）
        self.t_response_received: Optional[float] = None
        #: 最近一次 RPC 方法名（便于把报告对应到具体命令）
        self.method: Optional[str] = None
        #: daemon 返回的 TimingReport（原样保存，不改字段名）
        self.daemon_report: Optional[Dict[str, Any]] = None
        #: 客户端侧错误摘要（传输失败时便于区分「慢」与「失败」）
        self.error: Optional[str] = None

    # ---- 传输层调用点 ----

    def mark_request_sent(self, method: Optional[str] = None) -> None:
        """标记请求即将发出（S1 终点 / S2 起点）"""
        self.method = method or self.method
        self.t_request_sent = time.monotonic()

    def mark_response_received(self, daemon_report: Optional[Dict[str, Any]] = None) -> None:
        """标记响应已读完（S2 终点），并保存 daemon 侧的 TimingReport（可为 None）"""
        self.t_response_received = time.monotonic()
        if isinstance(daemon_report, dict):
            self.daemon_report = daemon_report

    def mark_error(self, message: str) -> None:
        """记录客户端侧失败摘要"""
        self.error = message

    # ---- 报告 ----

    def to_report(self, now: Optional[float] = None) -> Dict[str, Any]:
        """把 S1/S2 与 daemon `TimingReport` 合并成一行 JSON 的内容

        段定义严格对齐 design §3.1：
        S1 = 进程启动 → 请求即将发出；S2 = 请求发出 → 客户端读完响应；
        S3 = daemon 收到完整请求体 → handler 开始；S4 = handler 开始 → handler 返回。
        daemon 段缺失时 S2 仍可给出（纯客户端），S3/S4 为 `None`。
        """
        current = time.monotonic() if now is None else now
        sent = self.t_request_sent
        received = self.t_response_received

        s1_end = sent if sent is not None else current
        segments: Dict[str, Optional[int]] = {
            "s1_cli_startup_ns": _to_ns(s1_end - self.s1_start_mono),
            "s2_transport_ns": (
                _to_ns(received - sent) if (sent is not None and received is not None) else None
            ),
            "s3_daemon_dispatch_ns": None,
            "s4_sql_business_ns": None,
        }

        daemon = self.daemon_report
        if isinstance(daemon, dict):
            recv = _as_int(daemon.get("t_recv_complete_ns"))
            handler_start = _as_int(daemon.get("t_handler_start_ns"))
            handler_end = _as_int(daemon.get("t_handler_end_ns"))
            if recv is not None and handler_start is not None:
                segments["s3_daemon_dispatch_ns"] = max(0, handler_start - recv)
            if handler_start is not None and handler_end is not None:
                segments["s4_sql_business_ns"] = max(0, handler_end - handler_start)

        return {
            "timing": {
                "trigger": self.trigger,
                "method": self.method,
                "segments": segments,
                "daemon": daemon,
                "error": self.error,
            }
        }

    def emit(self, stream: Optional[Any] = None) -> None:
        """输出一行 JSON（不换行分块，便于被管道/日志逐行消费）"""
        target = sys.stdout if stream is None else stream
        target.write(json.dumps(self.to_report(), ensure_ascii=False, sort_keys=False) + "\n")
        target.flush()


def _to_ns(seconds: float) -> int:
    """秒（单调时钟差值）转纳秒整数"""
    return int(round(seconds * 1_000_000_000))


def _as_int(value: Any) -> Optional[int]:
    """把 JSON 中的数值安全转成 int；非数值返回 None"""
    if isinstance(value, bool):
        return None
    if isinstance(value, int):
        return value
    if isinstance(value, float):
        return int(value)
    return None


def env_enabled() -> bool:
    """环境变量是否要求开启诊断（`CW_TIMING=1` / `true`，大小写不敏感）"""
    raw = os.environ.get(TIMING_ENV)
    if raw is None:
        return False
    return raw.strip().lower() in _ENABLED_VALUES


def add_timing_argument(parser: Any) -> None:
    """向 argparse 解析器注册 `--timing`（供 `create_parser` 单点调用）"""
    parser.add_argument(
        "--timing",
        action="store_true",
        help="输出一行 JSON 诊断报告（S1–S4 + daemon TimingReport）；等价于 CW_TIMING=1",
    )


def consume_global_flag(argv: List[str]) -> bool:
    """从 argv 中提取 `--timing` 并就地移除（可出现在任意位置）

    该 flag 是全局诊断开关，`cli/` 全包没有任何子命令使用同名参数，
    因此不套用 `--workspace` 的前缀区限制：`cw stats --timing` 与
    `cw --timing stats` 等价，避免用户在子命令尾部书写时被 argparse
    报成未知参数。

    Returns:
        True 表示命令行给出了 `--timing`。
    """
    found = False
    index = 1
    while index < len(argv):
        if argv[index] == "--timing":
            del argv[index]
            found = True
            continue
        index += 1
    return found


def activate(trigger: str) -> TimingSession:
    """启用诊断会话（幂等）

    Args:
        trigger: 触发来源标记（`flag` / `env`）。

    Returns:
        当前会话实例。
    """
    global _SESSION
    if _SESSION is None:
        _SESSION = TimingSession(trigger)
        atexit.register(_emit_at_exit)
    return _SESSION


def is_active() -> bool:
    """诊断是否已启用"""
    return _SESSION is not None


def session() -> Optional[TimingSession]:
    """当前会话（未启用时为 None）"""
    return _SESSION


def request_headers() -> Dict[str, str]:
    """诊断开启时返回应附加的请求头，否则返回空字典

    传输层在构造 HTTP 请求头时合并本字典即可；未启用时返回 `{}`，
    保证正常请求不带任何额外头（Req 13.3 的客户端侧对应保证）。
    """
    if _SESSION is None:
        return {}
    return {TIMING_HEADER: "1"}


def mark_request_sent(method: Optional[str] = None) -> None:
    """传输层：请求即将发出（未启用时为空操作）"""
    if _SESSION is not None:
        _SESSION.mark_request_sent(method)


def mark_response_received(daemon_report: Optional[Dict[str, Any]] = None) -> None:
    """传输层：响应已读完（未启用时为空操作）"""
    if _SESSION is not None:
        _SESSION.mark_response_received(daemon_report)


def mark_error(message: str) -> None:
    """传输层/命令层：记录失败摘要（未启用时为空操作）"""
    if _SESSION is not None:
        _SESSION.mark_error(message)


def reset() -> None:
    """清空会话（供测试与同一进程内多次调用复用）"""
    global _SESSION
    _SESSION = None


def _emit_at_exit() -> None:
    """进程退出时输出一行 JSON

    诊断输出不得影响主命令退出状态，因此异常只记日志、不重抛。
    """
    current = _SESSION
    if current is None:
        return
    try:
        current.emit()
    except Exception as exc:  # noqa: BLE001 - 退出钩子内不得中断进程
        logger.warning("timing 报告输出失败: %s", exc)
