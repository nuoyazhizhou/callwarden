"""E1b：job 机制逐环诊断（定位 E1 异常结果的断点）。

E1 两轮（沙箱 / 非沙箱）均出现：no-breakaway 组孙进程宿主退出后存活、
breakaway-ok 组 winerror=5。原脚本不检查 AssignProcessToJobObject 等返回值，
无法定位断点。本脚本由 coordinator 拉起独立 host 进程，host 逐环记录：

  1. host 自身是否已在某个 job 中（IsProcessInJob, hJob=NULL）
  2. CreateJobObjectW / SetInformationJobObject 返回值
  3. AssignProcessToJobObject 返回值 + GetLastError
  4. 自身是否真的进入该 job（IsProcessInJob）
  5. job 实际 LimitFlags（QueryInformationJobObject，验证 KILL_ON 位生效）
  6. 孙进程 spawn 返回值（trigger 模式带 CREATE_BREAKAWAY_FROM_JOB，预期
     winerror=5 → 与 _popen_detached_win32 同款降级重试）
  7. 孙进程是否真的进入该 job（IsProcessInJob on child）
  8. host 退出 3s 后孙进程存活状态（KILL_ON_JOB_CLOSE 连坐判定）

modes:
  no-job        不创建 job，直接 spawn（测外层 job 存在性 + breakaway 行为基线）
  no-breakaway  job=KILL_ON 无 BREAKAWAY_OK，无 flag spawn（E1 原样复跑+诊断）
  trigger       job=KILL_ON 无 BREAKAWAY_OK，带 flag spawn（H1 触发分支，预期 5→降级→连坐）
  breakaway-ok  job=KILL_ON + BREAKAWAY_OK，带 flag spawn（对照组）

用法：python e1b_job_diagnose.py [--rounds 2]
输出：e1b-results.json（本目录）
纪律：纯用户态哑进程实验，不触碰 6374 / 生产 manifest / registry / DB。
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

JobObjectExtendedLimitInformation = 9
JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE = 0x00002000
JOB_OBJECT_LIMIT_BREAKAWAY_OK = 0x00000800
CREATE_BREAKAWAY_FROM_JOB = 0x01000000
DETACHED_PROCESS = 0x00000008
CREATE_NEW_PROCESS_GROUP = 0x00000200
STILL_ACTIVE = 0x00000103
PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
PROCESS_TERMINATE = 0x0001

# 显式签名：句柄一律 c_void_p，避免 64 位句柄被 c_int 截断
kernel32.GetCurrentProcess.restype = ctypes.c_void_p
kernel32.CreateJobObjectW.restype = ctypes.c_void_p
kernel32.CreateJobObjectW.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
kernel32.SetInformationJobObject.restype = wt.BOOL
kernel32.SetInformationJobObject.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_uint32]
kernel32.QueryInformationJobObject.restype = wt.BOOL
kernel32.QueryInformationJobObject.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p]
kernel32.AssignProcessToJobObject.restype = wt.BOOL
kernel32.AssignProcessToJobObject.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
kernel32.IsProcessInJob.restype = wt.BOOL
kernel32.IsProcessInJob.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.POINTER(wt.BOOL)]
kernel32.OpenProcess.restype = ctypes.c_void_p
kernel32.OpenProcess.argtypes = [ctypes.c_uint32, wt.BOOL, ctypes.c_uint32]
kernel32.TerminateProcess.restype = wt.BOOL
kernel32.TerminateProcess.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
kernel32.CloseHandle.restype = wt.BOOL
kernel32.CloseHandle.argtypes = [ctypes.c_void_p]
kernel32.GetExitCodeProcess.restype = wt.BOOL
kernel32.GetExitCodeProcess.argtypes = [ctypes.c_void_p, ctypes.POINTER(wt.DWORD)]
kernel32.GetLastError.restype = ctypes.c_uint32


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


def is_in_job(process_handle) -> int:
    """IsProcessInJob(hJob=NULL)：0=不在任何 job 1=在 -1=调用失败。"""
    res = wt.BOOL()
    ok = kernel32.IsProcessInJob(process_handle, None, ctypes.byref(res))
    if not ok:
        return -1
    return int(res.value)


HOST_SRC = r'''
import ctypes, ctypes.wintypes as wt, json, subprocess, sys
kernel32 = ctypes.windll.kernel32
mode = sys.argv[1]; out = sys.argv[2]
JobObjectExtendedLimitInformation = 9
JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE = 0x2000
JOB_OBJECT_LIMIT_BREAKAWAY_OK = 0x800
CREATE_BREAKAWAY_FROM_JOB = 0x1000000
DETACHED_PROCESS = 8
CREATE_NEW_PROCESS_GROUP = 0x200
ERROR_ACCESS_DENIED = 5
ERROR_NOT_IN_JOB = 801
kernel32.GetCurrentProcess.restype = ctypes.c_void_p
kernel32.CreateJobObjectW.restype = ctypes.c_void_p
kernel32.CreateJobObjectW.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
kernel32.SetInformationJobObject.restype = wt.BOOL
kernel32.SetInformationJobObject.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_uint32]
kernel32.QueryInformationJobObject.restype = wt.BOOL
kernel32.QueryInformationJobObject.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p]
kernel32.AssignProcessToJobObject.restype = wt.BOOL
kernel32.AssignProcessToJobObject.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
kernel32.IsProcessInJob.restype = wt.BOOL
kernel32.IsProcessInJob.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.POINTER(wt.BOOL)]
kernel32.OpenProcess.restype = ctypes.c_void_p
kernel32.OpenProcess.argtypes = [ctypes.c_uint32, wt.BOOL, ctypes.c_uint32]
kernel32.CloseHandle.restype = wt.BOOL
kernel32.CloseHandle.argtypes = [ctypes.c_void_p]
kernel32.GetLastError.restype = ctypes.c_uint32
class IO_COUNTERS(ctypes.Structure):
    _fields_ = [(n, ctypes.c_uint64) for n in ("ReadOperationCount","WriteOperationCount","OtherOperationCount","ReadTransferCount","WriteTransferCount","OtherTransferCount")]
class BLI(ctypes.Structure):
    _fields_ = [("PerProcessUserTimeLimit", ctypes.c_int64),("PerJobUserTimeLimit", ctypes.c_int64),("LimitFlags", wt.DWORD),("MinimumWorkingSetSize", ctypes.c_size_t),("MaximumWorkingSetSize", ctypes.c_size_t),("ActiveProcessLimit", wt.DWORD),("Affinity", ctypes.c_size_t),("PriorityClass", wt.DWORD),("SchedulingClass", wt.DWORD)]
class ELI(ctypes.Structure):
    _fields_ = [("BasicLimitInformation", BLI),("IoInfo", IO_COUNTERS),("ProcessMemoryLimit", ctypes.c_size_t),("JobMemoryLimit", ctypes.c_size_t),("PeakProcessMemoryUsed", ctypes.c_size_t),("PeakJobMemoryUsed", ctypes.c_size_t)]

d = {"mode": mode}
# 1. 自身是否已在某个 job 中（外层 job 探测）
me = kernel32.GetCurrentProcess()
res = wt.BOOL()
ok = kernel32.IsProcessInJob(me, None, ctypes.byref(res))
d["self_in_some_job"] = int(res.value) if ok else -1
d["self_in_some_job_lasterror"] = kernel32.GetLastError() if not ok else None

h = None
if mode != "no-job":
    # 2. 创建 job
    h = kernel32.CreateJobObjectW(None, None)
    d["create_job_ok"] = bool(h)
    eli = ELI()
    eli.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | (JOB_OBJECT_LIMIT_BREAKAWAY_OK if mode == "breakaway-ok" else 0)
    d["set_limits_ok"] = bool(kernel32.SetInformationJobObject(h, JobObjectExtendedLimitInformation, ctypes.byref(eli), ctypes.sizeof(eli)))
    # 3. 自挂
    d["assign_ok"] = bool(kernel32.AssignProcessToJobObject(h, me))
    d["assign_lasterror"] = kernel32.GetLastError() if not d["assign_ok"] else None
    # 4. 确认进入 job
    res2 = wt.BOOL()
    ok2 = kernel32.IsProcessInJob(me, h, ctypes.byref(res2))
    d["self_in_new_job"] = int(res2.value) if ok2 else -1
    # 5. 回读 limit flags（验证 KILL_ON 位实际生效）
    eli2 = ELI()
    ok3 = kernel32.QueryInformationJobObject(h, JobObjectExtendedLimitInformation, ctypes.byref(eli2), ctypes.sizeof(eli2), None)
    d["queried_limit_flags"] = hex(eli2.BasicLimitInformation.LimitFlags) if ok3 else None

# 6. spawn 孙进程
flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
use_breakaway = mode in ("trigger", "breakaway-ok")
if use_breakaway:
    flags |= CREATE_BREAKAWAY_FROM_JOB
cmd = [sys.executable, "-c", "import time; time.sleep(300)"]
try:
    p = subprocess.Popen(cmd, creationflags=flags, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    d["spawn"] = {"ok": True, "pid": p.pid, "used_breakaway_flag": use_breakaway}
except OSError as e:
    winerror = getattr(e, "winerror", None)
    d["spawn"] = {"ok": False, "winerror": winerror, "used_breakaway_flag": use_breakaway}
    if winerror in (ERROR_ACCESS_DENIED, ERROR_NOT_IN_JOB) and mode == "trigger":
        # 与 server/daemon_autostart.py:_popen_detached_win32 同款降级重试
        try:
            p = subprocess.Popen(cmd, creationflags=DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
                                 stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            d["spawn"] = {"ok": True, "pid": p.pid, "downgraded": True, "first_winerror": winerror}
        except OSError as e2:
            d["spawn"] = {"ok": False, "winerror": getattr(e2, "winerror", None), "downgraded_attempt": True}

# 7. 孙进程是否进入新 job
if d["spawn"].get("ok") and h:
    res3 = wt.BOOL()
    kid = kernel32.OpenProcess(0x1000, False, d["spawn"]["pid"])
    ok4 = kernel32.IsProcessInJob(kid, h, ctypes.byref(res3)) if kid else False
    d["child_in_new_job"] = int(res3.value) if ok4 else -1
    if kid:
        kernel32.CloseHandle(kid)
elif h:
    d["child_in_new_job"] = None

with open(out, "w", encoding="utf-8") as f:
    json.dump(d, f, ensure_ascii=False)
# host 退出 → 若自挂成功，job 最后句柄关闭 → KILL_ON_JOB_CLOSE 触发
'''


def alive(pid: int) -> bool:
    h = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not h:
        return False
    code = wt.DWORD()
    ok = kernel32.GetExitCodeProcess(h, ctypes.byref(code))
    kernel32.CloseHandle(h)
    return bool(ok) and code.value == STILL_ACTIVE


def kill(pid: int) -> None:
    h = kernel32.OpenProcess(PROCESS_TERMINATE, False, pid)
    if h:
        kernel32.TerminateProcess(h, 1)
        kernel32.CloseHandle(h)


def main() -> int:
    rounds = 2
    if "--rounds" in sys.argv:
        rounds = int(sys.argv[sys.argv.index("--rounds") + 1])
    tmpdir = os.path.dirname(os.path.abspath(__file__))
    results = {"schema": "cw.e1b.job-diagnose.v1", "rounds": rounds, "cases": []}
    # coordinator 自身的外层 job 探测
    results["coordinator_in_some_job"] = is_in_job(kernel32.GetCurrentProcess())
    for mode in ("no-job", "no-breakaway", "trigger", "breakaway-ok"):
        for r in range(rounds):
            out_file = os.path.join(tmpdir, f"e1b_host_{mode}_{r}.json")
            if os.path.exists(out_file):
                os.unlink(out_file)
            src = os.path.join(tmpdir, f"e1b_host_{mode}_{r}.py")
            with open(src, "w", encoding="utf-8") as f:
                f.write(HOST_SRC)
            proc = subprocess.Popen([sys.executable, src, mode, out_file],
                                    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            try:
                proc.wait(timeout=30)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
            os.unlink(src)
            time.sleep(3)  # 给 host 退出 + job 关闭留窗口
            entry = {"mode": mode, "round": r}
            if os.path.exists(out_file):
                with open(out_file, encoding="utf-8") as f:
                    entry["host"] = json.load(f)
                os.unlink(out_file)
                sp = entry["host"].get("spawn", {})
                if sp.get("ok"):
                    pid = sp["pid"]
                    entry["grandchild_alive_after_host_exit"] = alive(pid)
                    kill(pid)  # 清理实验进程
                    time.sleep(0.3)
                    entry["grandchild_killed_by_cleanup"] = not alive(pid)
            else:
                entry["host"] = {"error": "host 未产出结果文件"}
            results["cases"].append(entry)
            print(json.dumps(entry, ensure_ascii=False))
    out = os.path.join(tmpdir, "e1b-results.json")
    with open(out, "w", encoding="utf-8") as f:
        json.dump(results, f, ensure_ascii=False, indent=2)
    print("written:", out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
