"""E2：隔离 daemon 生命周期实验（真实 cw-daemon.exe，三重隔离，不碰 6374）。

隔离三件套：
  - USERPROFILE=<tmp>  → daemon 的 manifest / single-instance 锁 / PKI 全落 <tmp>/.callwarden
    （rust_ext/src/daemon/http_server.rs:2288 http_manifest_dir 读 USERPROFILE/HOME）
  - CW_DAEMON_TASK_DB=<tmp>\task.db
  - --http-bind 127.0.0.1:6399（独立 endpoint）

模式：
  - direct      ：无 job 基线（daemon 应存活）
  - no-breakaway：宿主在无 BREAKAWAY_OK 的 KILL_ON_JOB_CLOSE job 内**降级**启动 daemon
                 （复现 H1：宿主退出 → daemon 被连坐）
  - breakaway-ok：宿主在带 BREAKAWAY_OK 的 job 内 breakaway 启动（对照组：应存活）

宿主退出后观察 ≥300s：进程存活 + TCP 6399 可连（health 的轻量代理）。
清理：仅杀本实验 daemon pid；删 <tmp>。

用法：python e2_daemon_lifecycle.py --mode no-breakaway [--observe 300]
输出：e2-results-<mode>.json
"""
from __future__ import annotations

import ctypes
import ctypes.wintypes as wt
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time

kernel32 = ctypes.windll.kernel32
STILL_ACTIVE = 0x00000103
PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
DAEMON_BIN = os.path.expanduser(r"~\.callwarden\runtime\current\cw-daemon.exe")
EP_PORT = 6399


class IO_COUNTERS(ctypes.Structure):
    _fields_ = [(n, ctypes.c_uint64) for n in (
        "ReadOperationCount", "WriteOperationCount", "OtherOperationCount",
        "ReadTransferCount", "WriteTransferCount", "OtherTransferCount")]


class JOBOBJECT_BASIC_LIMIT_INFORMATION(ctypes.Structure):
    _fields_ = [
        ("PerProcessUserTimeLimit", ctypes.c_int64),
        ("PerJobUserTimeLimit", ctypes.c_int64),
        ("LimitFlags", wt.DWORD),
        ("MinimumWorkingSetSize", ctypes.c_size_t),
        ("MaximumWorkingSetSize", ctypes.c_size_t),
        ("ActiveProcessLimit", wt.DWORD),
        ("Affinity", ctypes.c_size_t),
        ("PriorityClass", wt.DWORD),
        ("SchedulingClass", wt.DWORD),
    ]


class JOBOBJECT_EXTENDED_LIMIT_INFORMATION(ctypes.Structure):
    _fields_ = [
        ("BasicLimitInformation", JOBOBJECT_BASIC_LIMIT_INFORMATION),
        ("IoInfo", IO_COUNTERS),
        ("ProcessMemoryLimit", ctypes.c_size_t),
        ("JobMemoryLimit", ctypes.c_size_t),
        ("PeakProcessMemoryUsed", ctypes.c_size_t),
        ("PeakJobMemoryUsed", ctypes.c_size_t),
    ]


def alive(pid: int) -> bool:
    h = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not h:
        return False
    code = wt.DWORD()
    ok = kernel32.GetExitCodeProcess(h, ctypes.byref(code))
    kernel32.CloseHandle(h)
    return bool(ok) and code.value == STILL_ACTIVE


def tcp_ok(port: int, timeout: float = 2.0) -> bool:
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=timeout):
            return True
    except OSError:
        return False


def run_mode(mode: str, observe: int) -> dict:
    tmp = tempfile.mkdtemp(prefix="cw-e2-")
    result = {"mode": mode, "tmp": tmp, "daemon_bin": DAEMON_BIN,
              "endpoint": f"https://127.0.0.1:{EP_PORT}"}
    env = dict(os.environ)
    env["USERPROFILE"] = tmp
    env["HOME"] = tmp
    env["CW_DAEMON_TASK_DB"] = os.path.join(tmp, "task.db")
    env["CW_DAEMON_TRANSPORT"] = "http"
    env.pop("CW_DAEMON_HTTP_ENDPOINT", None)
    cmd = [DAEMON_BIN, "--http-bind", f"127.0.0.1:{EP_PORT}"]

    host_src = f'''
import ctypes, ctypes.wintypes as wt, json, os, subprocess, sys
kernel32 = ctypes.windll.kernel32
mode = sys.argv[1]; out = sys.argv[2]; tmp = sys.argv[3]
class IO_COUNTERS(ctypes.Structure):
    _fields_ = [(n, ctypes.c_uint64) for n in ("ReadOperationCount","WriteOperationCount","OtherOperationCount","ReadTransferCount","WriteTransferCount","OtherTransferCount")]
class BLI(ctypes.Structure):
    _fields_ = [("PerProcessUserTimeLimit", ctypes.c_int64),("PerJobUserTimeLimit", ctypes.c_int64),("LimitFlags", wt.DWORD),("MinimumWorkingSetSize", ctypes.c_size_t),("MaximumWorkingSetSize", ctypes.c_size_t),("ActiveProcessLimit", wt.DWORD),("Affinity", ctypes.c_size_t),("PriorityClass", wt.DWORD),("SchedulingClass", wt.DWORD)]
class ELI(ctypes.Structure):
    _fields_ = [("BasicLimitInformation", BLI),("IoInfo", IO_COUNTERS),("ProcessMemoryLimit", ctypes.c_size_t),("JobMemoryLimit", ctypes.c_size_t),("PeakProcessMemoryUsed", ctypes.c_size_t),("PeakJobMemoryUsed", ctypes.c_size_t)]
env = dict(os.environ); env["USERPROFILE"] = tmp; env["HOME"] = tmp
env["CW_DAEMON_TASK_DB"] = os.path.join(tmp, "task.db"); env["CW_DAEMON_TRANSPORT"] = "http"
env.pop("CW_DAEMON_HTTP_ENDPOINT", None)
cmd = [sys.argv[4], "--http-bind", "127.0.0.1:6399"]
DETACHED_PROCESS = 8; CREATE_NEW_PROCESS_GROUP = 0x200; CREATE_BREAKAWAY_FROM_JOB = 0x1000000
h = None
if mode in ("no-breakaway", "breakaway-ok"):
    h = kernel32.CreateJobObjectW(None, None)
    eli = ELI()
    eli.BasicLimitInformation.LimitFlags = 0x2000 | (0x800 if mode == "breakaway-ok" else 0)
    kernel32.SetInformationJobObject(h, 9, ctypes.byref(eli), ctypes.sizeof(eli))
    kernel32.AssignProcessToJobObject(h, kernel32.GetCurrentProcess())
flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
if mode in ("no-breakaway", "breakaway-ok"):
    flags |= CREATE_BREAKAWAY_FROM_JOB
err = None
try:
    p = subprocess.Popen(cmd, creationflags=flags, env=env,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    pid = p.pid
except OSError as e:
    pid = None; err = getattr(e, "winerror", None)
    if pid is None and mode == "no-breakaway" and err in (5, 801):
        # 静默降级（复现生产路径）
        p = subprocess.Popen(cmd, creationflags=DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
                             env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        pid = p.pid
with open(out, "w") as f:
    json.dump({{"pid": pid, "err": err}}, f)
# 宿主退出：direct/no-breakaway 模式下 job 最后句柄关闭
'''
    import tempfile as _tf
    src = os.path.join(_tf.gettempdir(), f"e2_host_{mode}_{os.getpid()}.py")
    with open(src, "w", encoding="utf-8") as f:
        f.write(host_src)
    pid_file = os.path.join(tmp, "daemon-pid.json")
    host = subprocess.Popen([sys.executable, src, mode, pid_file, tmp, DAEMON_BIN],
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    host.wait(timeout=60)
    os.unlink(src)
    with open(pid_file) as f:
        spawn = json.load(f)
    result["spawn"] = spawn
    pid = spawn.get("pid")
    if not pid:
        result["error"] = f"spawn 失败 winerror={spawn.get('err')}"
        shutil.rmtree(tmp, ignore_errors=True)
        return result

    # 宿主已退出；观察窗口
    deadline = time.time() + observe
    samples = []
    while time.time() < deadline:
        samples.append({"t": round(time.time(), 1), "alive": alive(pid),
                        "tcp": tcp_ok(EP_PORT)})
        if not samples[-1]["alive"]:
            break
        time.sleep(10)
    result["samples"] = samples
    result["final_alive"] = samples[-1]["alive"] if samples else None
    result["final_tcp"] = samples[-1]["tcp"] if samples else None
    result["manifest_in_tmp"] = os.path.exists(
        os.path.join(tmp, ".callwarden"))

    # 清理：仅杀本实验 daemon
    h = kernel32.OpenProcess(0x0001, False, pid)
    if h:
        kernel32.TerminateProcess(h, 1)
        kernel32.CloseHandle(h)
    shutil.rmtree(tmp, ignore_errors=True)
    return result


def main() -> int:
    mode = "no-breakaway"
    if "--mode" in sys.argv:
        mode = sys.argv[sys.argv.index("--mode") + 1]
    observe = 300
    if "--observe" in sys.argv:
        observe = int(sys.argv[sys.argv.index("--observe") + 1])
    if not os.path.exists(DAEMON_BIN):
        print("daemon binary not found:", DAEMON_BIN)
        return 2
    result = run_mode(mode, observe)
    out = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                       f"e2-results-{mode}.json")
    with open(out, "w", encoding="utf-8") as f:
        json.dump(result, f, ensure_ascii=False, indent=2)
    print(json.dumps({k: v for k, v in result.items() if k != "samples"},
                     ensure_ascii=False))
    print("written:", out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
