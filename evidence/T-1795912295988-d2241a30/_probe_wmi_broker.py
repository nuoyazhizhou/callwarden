"""C2 中介机制活体验证（无害命令，不碰任何 daemon）。

用 _spawn_via_broker_win32 启动 cmd.exe /c echo，验证：
WMI Win32.Process.Create 调用链 / 结果文件回读 / pid 定位 / 日志重定向。
runtime 目录重定向到临时目录，不写生产 runtime。
"""
import os
import sys
import tempfile

sys.path.insert(0, r"C:\git_work\callwarden")

import callwarden.server.host_process_registry as hpr_prod  # noqa: E402
from callwarden.server import daemon_autostart as da  # noqa: E402

tmp = tempfile.mkdtemp(prefix="cw-broker-probe-")
hpr_prod._RUNTIME_DIR = tmp
log_path = os.path.join(tmp, "daemon-stderr.log")

# 首选路径：WMI（cmd /c echo 会经外层 cmd 包装，输出落 log）
proc = da._spawn_via_wmi_win32(
    ["cmd.exe", "/c", "echo", "broker-probe-ok"], {"PROBE": "1"})
print("wmi broker proc pid:", proc.pid, "method:", proc.method,
      "wrapper_pid:", proc.wrapper_pid)

# 等包装 cmd 写完日志
import time
time.sleep(1.5)
content = ""
if os.path.exists(log_path):
    with open(log_path, "r", encoding="utf-8", errors="replace") as fh:
        content = fh.read()
print("log content:", repr(content.strip()))
print("log non-empty:", bool(content.strip()))

# 进程确实存在过（cmd 短命，可能已退出——记录 pid 供核对）
print("RESULT:", "PASS" if proc.pid > 0 and content.strip() else "FAIL")
