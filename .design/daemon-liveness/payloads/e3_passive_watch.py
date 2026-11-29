"""E3：共享 daemon 被动观察（只读，零干扰）。

轮询 registry 中 active daemon（当前 pid 33172）的存活（pid+start_time 双键口径，
与 host_process_registry.is_process_alive 一致），记录死亡时点；不重启、不杀、不写。

用法：python e3_passive_watch.py [--max-minutes 120] [--interval 30]
输出：e3-watch.jsonl（本目录，逐行事件）+ 终止时打印摘要。
"""
from __future__ import annotations

import ctypes
import ctypes.wintypes as wt
import json
import os
import sys
import time

kernel32 = ctypes.windll.kernel32
STILL_ACTIVE = 0x00000103
PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
REGISTRY = os.path.expandvars(r"%USERPROFILE%\.callwarden\runtime\host-process-registry.json")


def alive(pid: int, start_time: int) -> bool:
    """双键判活：pid 存活且进程启动时间未变（防 PID 复用，F5 口径）。"""
    h = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not h:
        return False
    code = wt.DWORD()
    ok = kernel32.GetExitCodeProcess(h, ctypes.byref(code))
    kernel32.CloseHandle(h)
    if not (ok and code.value == STILL_ACTIVE):
        return False
    # start_time 校验：GetProcessTimes（Linux epoch，100ns 单位）
    ct = wt.FILETIME(); et = wt.FILETIME(); kt = wt.FILETIME(); st = wt.FILETIME()
    if not kernel32.GetProcessTimes(h, ctypes.byref(ct), ctypes.byref(et),
                                    ctypes.byref(kt), ctypes.byref(st)):
        return True  # 查不到时间则退回单键口径
    created = (ct.dwHighDateTime << 32 | ct.dwLowDateTime) / 1e7 - 11644473600
    return abs(created - start_time) < 5.0


def main() -> int:
    max_minutes = 120
    interval = 30
    if "--max-minutes" in sys.argv:
        max_minutes = float(sys.argv[sys.argv.index("--max-minutes") + 1])
    if "--interval" in sys.argv:
        interval = float(sys.argv[sys.argv.index("--interval") + 1])
    with open(REGISTRY, encoding="utf-8") as f:
        reg = json.load(f)
    active = []
    for auth, v in reg["authorities"].items():
        for e in v["entries"]:
            if e.get("status") == "active" and e.get("role") == "daemon":
                active.append(e)
    if not active:
        print("no active daemon in registry")
        return 1
    target = active[0]
    pid, start_time = target["pid"], target["process_start_time"]
    out_path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "e3-watch.jsonl")
    deadline = time.time() + max_minutes * 60
    print(f"watching pid={pid} start_time={start_time} deadline={max_minutes}min")
    with open(out_path, "a", encoding="utf-8") as out:
        while time.time() < deadline:
            a = alive(pid, start_time)
            rec = {"ts": time.time(), "pid": pid, "alive": a}
            out.write(json.dumps(rec) + "\n")
            out.flush()
            if not a:
                print(f"DEATH detected at {time.strftime('%Y-%m-%d %H:%M:%S')}")
                print(json.dumps(rec))
                return 0
            time.sleep(interval)
        print("observation window ended; daemon still alive")
    return 0


if __name__ == "__main__":
    sys.exit(main())
