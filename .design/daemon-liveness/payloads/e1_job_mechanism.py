"""E1：job object 连坐机制复现（哑进程，不涉及 daemon / 共享实例）。

验证 H1 机制链：
  - 宿主进程创建 KILL_ON_JOB_CLOSE 且**无** BREAKAWAY_OK 的 job 并把自己挂入；
  - 带 CREATE_BREAKAWAY_FROM_JOB spawn 哑孙进程 → 预期 winerror=5；
  - 降级（无 breakaway）spawn → 孙进程留在 job 里；
  - 宿主退出 → job 关闭 → 孙进程被杀（H1 预测）。
对照组：job 带 BREAKAWAY_OK → breakaway 成功 → 宿主退出后孙进程存活。

用法：python e1_job_mechanism.py [--rounds 3]
输出：e1-results.json（与本脚本同目录）
纪律：纯用户态实验，不触碰 6374 / 生产 manifest / registry / DB。
"""
from __future__ import annotations

import ctypes
import ctypes.wintypes as wt
import json
import os
import subprocess
import sys
import time

kernel32 = ctypes.windll.kernel32

JobObjectBasicLimitInformation = 2
JobObjectExtendedLimitInformation = 9
JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE = 0x00002000
JOB_OBJECT_LIMIT_BREAKAWAY_OK = 0x00000800
CREATE_BREAKAWAY_FROM_JOB = 0x01000000
DETACHED_PROCESS = 0x00000008
CREATE_NEW_PROCESS_GROUP = 0x00000200
ERROR_ACCESS_DENIED = 5
ERROR_NOT_IN_JOB = 801
STILL_ACTIVE = 0x00000103
PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
HANDLE_FLAG_INHERIT = 0x00000001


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


def _err():
    return kernel32.GetLastError()


def spawn_host(mode: str, grand_pid_path: str) -> subprocess.Popen:
    """宿主：创建 job（mode=no-breakaway / breakaway-ok）、自挂、spawn 孙进程后退出。"""
    host_src = f'''
import ctypes, ctypes.wintypes as wt, sys
kernel32 = ctypes.windll.kernel32
mode = sys.argv[1]; out = sys.argv[2]
JobObjectExtendedLimitInformation = 9
JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE = 0x2000
JOB_OBJECT_LIMIT_BREAKAWAY_OK = 0x800
CREATE_BREAKAWAY_FROM_JOB = 0x1000000
DETACHED_PROCESS = 8
CREATE_NEW_PROCESS_GROUP = 0x200
class IO_COUNTERS(ctypes.Structure):
    _fields_ = [(n, ctypes.c_uint64) for n in ("ReadOperationCount","WriteOperationCount","OtherOperationCount","ReadTransferCount","WriteTransferCount","OtherTransferCount")]
class BLI(ctypes.Structure):
    _fields_ = [("PerProcessUserTimeLimit", ctypes.c_int64),("PerJobUserTimeLimit", ctypes.c_int64),("LimitFlags", wt.DWORD),("MinimumWorkingSetSize", ctypes.c_size_t),("MaximumWorkingSetSize", ctypes.c_size_t),("ActiveProcessLimit", wt.DWORD),("Affinity", ctypes.c_size_t),("PriorityClass", wt.DWORD),("SchedulingClass", wt.DWORD)]
class ELI(ctypes.Structure):
    _fields_ = [("BasicLimitInformation", BLI),("IoInfo", IO_COUNTERS),("ProcessMemoryLimit", ctypes.c_size_t),("JobMemoryLimit", ctypes.c_size_t),("PeakProcessMemoryUsed", ctypes.c_size_t),("PeakJobMemoryUsed", ctypes.c_size_t)]
h = kernel32.CreateJobObjectW(None, None)
eli = ELI()
eli.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | (JOB_OBJECT_LIMIT_BREAKAWAY_OK if mode == "breakaway-ok" else 0)
kernel32.SetInformationJobObject(h, JobObjectExtendedLimitInformation, ctypes.byref(eli), ctypes.sizeof(eli))
kernel32.AssignProcessToJobObject(h, kernel32.GetCurrentProcess())
flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
if mode == "breakaway-ok":
    flags |= CREATE_BREAKAWAY_FROM_JOB
# 孙进程：哑 python，睡 300s
cmd = [sys.executable, "-c", "import time; time.sleep(300)"]
try:
    p = subprocess.Popen(cmd, creationflags=flags,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    result = {{"ok": True, "pid": p.pid, "breakaway": mode == "breakaway-ok"}}
except OSError as e:
    winerror = getattr(e, "winerror", None)
    if winerror in (5, 801) and mode == "no-breakaway":
        # 降级重试（与 _popen_detached_win32 同款静默降级）
        p = subprocess.Popen(cmd, creationflags=DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        result = {{"ok": True, "pid": p.pid, "downgraded": True, "winerror": winerror}}
    else:
        result = {{"ok": False, "winerror": winerror}}
import json as _j
_f = open(out, "w"); _j.dump(result, _f); _f.close()
# 宿主立即退出 → job 最后一个句柄关闭（KILL_ON_JOB_CLOSE）
'''
    import tempfile
    src = os.path.join(tempfile.gettempdir(), f"e1_host_{mode}_{os.getpid()}.py")
    with open(src, "w", encoding="utf-8") as f:
        f.write("import json, subprocess, sys\n" + host_src)
    proc = subprocess.Popen([sys.executable, src, mode, grand_pid_path],
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    proc.wait(timeout=30)
    os.unlink(src)


def alive(pid: int) -> bool:
    h = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not h:
        return False
    code = wt.DWORD()
    ok = kernel32.GetExitCodeProcess(h, ctypes.byref(code))
    kernel32.CloseHandle(h)
    return bool(ok) and code.value == STILL_ACTIVE


def main() -> int:
    rounds = 3
    if "--rounds" in sys.argv:
        rounds = int(sys.argv[sys.argv.index("--rounds") + 1])
    results = {"schema": "cw.e1.job-mechanism.v1", "rounds": rounds, "cases": []}
    tmpdir = os.path.dirname(os.path.abspath(__file__))
    for mode in ("no-breakaway", "breakaway-ok"):
        for r in range(rounds):
            pid_file = os.path.join(tmpdir, f"e1_pid_{mode}_{r}.json")
            if os.path.exists(pid_file):
                os.unlink(pid_file)
            spawn_host(mode, pid_file)
            time.sleep(3)  # 给宿主退出 + job 关闭留窗口
            entry = {"mode": mode, "round": r}
            if os.path.exists(pid_file):
                with open(pid_file) as f:
                    grand = json.load(f)
                entry["spawn"] = grand
                entry["grandchild_alive_after_host_exit"] = alive(grand["pid"]) if grand.get("ok") else None
                if grand.get("ok"):
                    # 清理：仅杀实验孙进程
                    h = kernel32.OpenProcess(0x0001, False, grand["pid"])
                    if h:
                        kernel32.TerminateProcess(h, 1)
                        kernel32.CloseHandle(h)
            else:
                entry["spawn"] = {"ok": False, "reason": "host 未产出 pid 文件"}
            results["cases"].append(entry)
            print(json.dumps(entry, ensure_ascii=False))
    out = os.path.join(tmpdir, "e1-results.json")
    with open(out, "w", encoding="utf-8") as f:
        json.dump(results, f, ensure_ascii=False, indent=2)
    print("written:", out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
