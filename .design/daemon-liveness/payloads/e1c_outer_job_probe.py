"""E1c：外层 job 对 breakaway 态度的定点探针（闭合 E1/E1b 的 winerror=5 差异）。

背景：E1（ctypes 未设签名，自挂静默失败 → host 仅在外层 job 中）breakaway-ok 组
spawn 带 CREATE_BREAKAWAY_FROM_JOB → winerror=5；E1b（自挂成功 → host 在
{外层, 内层 0x2800}）同 flag → 成功。两种解释待定：
  (a) 外层 job 拒绝 breakaway，嵌套 job 的 breakaway 检查由最内层 job 主导；
  (b) 外层 job 允许 breakaway，E1 的 5 另有原因。

P1：host 不创建任何 job（仅在外层 job 中）→ 带 flag spawn → 记录 winerror。
P2：host 创建 0x2800 内层 job 并自挂 → 带 flag spawn → 记录 winerror +
    IsProcessInJob(child, NULL)（孩子是否还在任何 job 中）。

用法：python e1c_outer_job_probe.py [--rounds 2]
输出：e1c-results.json（本目录）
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

kernel32.GetCurrentProcess.restype = ctypes.c_void_p
kernel32.CreateJobObjectW.restype = ctypes.c_void_p
kernel32.CreateJobObjectW.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
kernel32.SetInformationJobObject.restype = wt.BOOL
kernel32.SetInformationJobObject.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_uint32]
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


HOST_SRC = r'''
import ctypes, ctypes.wintypes as wt, json, subprocess, sys
kernel32 = ctypes.windll.kernel32
probe = sys.argv[1]; out = sys.argv[2]
JobObjectExtendedLimitInformation = 9
JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE = 0x2000
JOB_OBJECT_LIMIT_BREAKAWAY_OK = 0x800
CREATE_BREAKAWAY_FROM_JOB = 0x1000000
DETACHED_PROCESS = 8
CREATE_NEW_PROCESS_GROUP = 0x200
kernel32.GetCurrentProcess.restype = ctypes.c_void_p
kernel32.CreateJobObjectW.restype = ctypes.c_void_p
kernel32.CreateJobObjectW.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
kernel32.SetInformationJobObject.restype = wt.BOOL
kernel32.SetInformationJobObject.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_uint32]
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

d = {"probe": probe}
me = kernel32.GetCurrentProcess()
res = wt.BOOL()
ok = kernel32.IsProcessInJob(me, None, ctypes.byref(res))
d["self_in_some_job"] = int(res.value) if ok else -1

h = None
if probe == "P2":
    h = kernel32.CreateJobObjectW(None, None)
    eli = ELI()
    eli.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK
    d["set_limits_ok"] = bool(kernel32.SetInformationJobObject(h, JobObjectExtendedLimitInformation, ctypes.byref(eli), ctypes.sizeof(eli)))
    d["assign_ok"] = bool(kernel32.AssignProcessToJobObject(h, me))

flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB
cmd = [sys.executable, "-c", "import time; time.sleep(300)"]
try:
    p = subprocess.Popen(cmd, creationflags=flags, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    d["spawn"] = {"ok": True, "pid": p.pid}
    if h:
        res2 = wt.BOOL()
        res3 = wt.BOOL()
        kid = kernel32.OpenProcess(0x1000, False, p.pid)
        ok2 = kernel32.IsProcessInJob(kid, h, ctypes.byref(res2)) if kid else False
        ok3 = kernel32.IsProcessInJob(kid, None, ctypes.byref(res3)) if kid else False
        d["child_in_inner_job"] = int(res2.value) if ok2 else -1
        d["child_in_any_job"] = int(res3.value) if ok3 else -1
        if kid:
            kernel32.CloseHandle(kid)
except OSError as e:
    d["spawn"] = {"ok": False, "winerror": getattr(e, "winerror", None)}

with open(out, "w", encoding="utf-8") as f:
    json.dump(d, f, ensure_ascii=False)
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
    results = {"schema": "cw.e1c.outer-job-probe.v1", "rounds": rounds, "cases": []}
    for probe in ("P1", "P2"):
        for r in range(rounds):
            out_file = os.path.join(tmpdir, f"e1c_host_{probe}_{r}.json")
            if os.path.exists(out_file):
                os.unlink(out_file)
            src = os.path.join(tmpdir, f"e1c_host_{probe}_{r}.py")
            with open(src, "w", encoding="utf-8") as f:
                f.write(HOST_SRC)
            proc = subprocess.Popen([sys.executable, src, probe, out_file],
                                    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            try:
                proc.wait(timeout=30)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
            os.unlink(src)
            time.sleep(2)
            entry = {"probe": probe, "round": r}
            if os.path.exists(out_file):
                with open(out_file, encoding="utf-8") as f:
                    entry["host"] = json.load(f)
                os.unlink(out_file)
                sp = entry["host"].get("spawn", {})
                if sp.get("ok"):
                    entry["grandchild_alive"] = alive(sp["pid"])
                    kill(sp["pid"])
            else:
                entry["host"] = {"error": "host 未产出结果文件"}
            results["cases"].append(entry)
            print(json.dumps(entry, ensure_ascii=False))
    out = os.path.join(tmpdir, "e1c-results.json")
    with open(out, "w", encoding="utf-8") as f:
        json.dump(results, f, ensure_ascii=False, indent=2)
    print("written:", out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
