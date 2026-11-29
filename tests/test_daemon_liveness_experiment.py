"""E2：隔离 daemon 生命周期实验自动化壳（step#3，AC-02-2 / AC-03-2 / AC-04-1）。

三重隔离（requirements-brief §4）：临时 USERPROFILE + 临时 CW_DAEMON_TASK_DB +
``--http-bind 127.0.0.1:6399``。全程不碰共享 daemon（6374）：实验代码无任何
6374 写操作，仅实验前后各一次只读 ``GET /health`` 留痕共享实例未受扰。

场景（每组默认 3 轮，reviewer observation：提高轮次支撑终审归因）：

- ``(a) legacy-degrade``：KILL_ON job（无 BREAKAWAY_OK）内复现修复前生产降级
  路径（带 flag spawn → winerror=5 → 无 breakaway 降级）→ host 退出 → 预期
  daemon 死（H1 预测；若存活即 H1 证伪信号，测试失败）。
- ``(b) broker``：同款 job 内经生产 ``_spawn_via_broker_win32``（WMI 中介）启动
  → host 退出 → 预期 daemon 存活 >=300s 且 /health 可用（AC-02-2 / AC-03-2）。
- ``(c) breakaway-ok``：KILL_ON + BREAKAWAY_OK job 内带 flag 启动（F6 保留路径）
  → host 退出 → 预期 daemon 存活（对照组）。

运行方式::

    CW_E2_EXPERIMENT=1 python -m pytest tests/test_daemon_liveness_experiment.py -v
    python tests/test_daemon_liveness_experiment.py      # 直接跑全量
    CW_E2_ROUNDS=2 python tests/test_daemon_liveness_experiment.py   # 缩轮次冒烟

产物：``.design/daemon-liveness/payloads/e2-results.json``
（schema ``cw.e2.daemon-lifecycle.v1``）。

纪律：daemon 二进制只读执行；实验数据（manifest/DB/PKI/日志）全部落临时
USERPROFILE；实验 pid 精确清理后删临时目录。
"""
from __future__ import annotations

import ctypes
import ctypes.wintypes as wt
import json
import os
import shutil
import ssl
import subprocess
import sys
import tempfile
import time
import urllib.request

import pytest

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PAYLOADS_DIR = os.path.join(REPO_ROOT, ".design", "daemon-liveness", "payloads")
RESULTS_PATH = os.path.join(PAYLOADS_DIR, "e2-results.json")
DEFAULT_DAEMON_BIN = os.path.expanduser(
    os.path.join("~", ".callwarden", "runtime", "current", "cw-daemon.exe")
)
DAEMON_BIN = os.environ.get("CW_E2_DAEMON_BIN", DEFAULT_DAEMON_BIN)
BIND = "127.0.0.1:6399"
PORT = 6399

ROUNDS = int(os.environ.get("CW_E2_ROUNDS", "3"))
OBSERVE_SECS = {"legacy-degrade": 60, "broker": 300, "breakaway-ok": 300}
SAMPLE_INTERVAL = {"legacy-degrade": 10, "broker": 30, "breakaway-ok": 30}
HOST_WAIT_TIMEOUT_S = 150.0
HEALTH_READY_TIMEOUT_S = 90.0
HOST_EXIT_SETTLE_S = 3.0

CASES = ("legacy-degrade", "broker", "breakaway-ok")

# ---------------------------------------------------------------------------
# Win32 job 机制（与 payloads/e1b_job_diagnose.py 同款完整 ctypes 签名——
# reviewer observation #2：句柄一律 c_void_p，避免 64 位句柄被 c_int 截断）
# ---------------------------------------------------------------------------

kernel32 = ctypes.windll.kernel32

JobObjectExtendedLimitInformation = 9
JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE = 0x00002000
JOB_OBJECT_LIMIT_BREAKAWAY_OK = 0x00000800
CREATE_BREAKAWAY_FROM_JOB = 0x01000000
DETACHED_PROCESS = 0x00000008
CREATE_NEW_PROCESS_GROUP = 0x00000200
STILL_ACTIVE = 0x00000103
PROCESS_QUERY_LIMITED_INFORMATION = 0x1000

kernel32.GetCurrentProcess.restype = ctypes.c_void_p
kernel32.CreateJobObjectW.restype = ctypes.c_void_p
kernel32.CreateJobObjectW.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
kernel32.SetInformationJobObject.restype = wt.BOOL
kernel32.SetInformationJobObject.argtypes = [
    ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_uint32]
kernel32.QueryInformationJobObject.restype = wt.BOOL
kernel32.QueryInformationJobObject.argtypes = [
    ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_uint32,
    ctypes.c_void_p]
kernel32.AssignProcessToJobObject.restype = wt.BOOL
kernel32.AssignProcessToJobObject.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
kernel32.IsProcessInJob.restype = wt.BOOL
kernel32.IsProcessInJob.argtypes = [
    ctypes.c_void_p, ctypes.c_void_p, ctypes.POINTER(wt.BOOL)]
kernel32.OpenProcess.restype = ctypes.c_void_p
kernel32.OpenProcess.argtypes = [ctypes.c_uint32, wt.BOOL, ctypes.c_uint32]
kernel32.TerminateProcess.restype = wt.BOOL
kernel32.TerminateProcess.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
kernel32.CloseHandle.restype = wt.BOOL
kernel32.CloseHandle.argtypes = [ctypes.c_void_p]
kernel32.GetExitCodeProcess.restype = wt.BOOL
kernel32.GetExitCodeProcess.argtypes = [
    ctypes.c_void_p, ctypes.POINTER(wt.DWORD)]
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


def proc_alive(pid: int) -> bool:
    if not pid:
        return False
    h = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not h:
        return False
    code = wt.DWORD()
    ok = kernel32.GetExitCodeProcess(h, ctypes.byref(code))
    kernel32.CloseHandle(h)
    return bool(ok) and code.value == STILL_ACTIVE


def kill_tree(pid: int) -> bool:
    """taskkill /T /F 精确杀实验 daemon 进程树（仅实验 pid）。"""
    if not pid or not proc_alive(pid):
        return False
    subprocess.run(
        ["taskkill", "/T", "/F", "/PID", str(pid)],
        capture_output=True, timeout=15, check=False)
    deadline = time.time() + 5.0
    while time.time() < deadline:
        if not proc_alive(pid):
            return True
        time.sleep(0.3)
    return not proc_alive(pid)


def _insecure_tls_context() -> ssl.SSLContext:
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    ctx.check_hostname = False
    ctx.verify_mode = ssl.CERT_NONE
    return ctx


def health_probe(port: int = PORT, timeout: float = 3.0):
    """只读探活：GET /health（/health 免客户端证书；实验用不验签 TLS）。"""
    last_err = None
    for scheme in ("https", "http"):
        try:
            ctx = _insecure_tls_context() if scheme == "https" else None
            req = urllib.request.Request(
                f"{scheme}://127.0.0.1:{port}/health", method="GET")
            with urllib.request.urlopen(  # nosec B310 本地固定端点
                req, timeout=timeout, context=ctx) as resp:
                data = json.loads(resp.read().decode("utf-8"))
            return True, data
        except Exception as exc:  # noqa: BLE001 - 探活失败原因不参与判定
            last_err = exc
    return False, {"error": repr(last_err)}


def shared_daemon_health_snapshot() -> dict:
    """共享 daemon（6374）只读留痕——AC-04-1：实验前后未受扰证据。"""
    ok, data = health_probe(port=6374)
    return {"ok": ok, "pid": data.get("pid") if isinstance(data, dict) else None,
            "at": time.strftime("%Y-%m-%dT%H:%M:%S%z"), "raw": data}


# ---------------------------------------------------------------------------
# host 子进程源码（独立进程：创建 job / 自挂 / 启动 daemon / 等就绪 / 退出）
# ---------------------------------------------------------------------------

HOST_SRC = r'''
import ctypes, ctypes.wintypes as wt, json, os, ssl, subprocess, sys, time, urllib.request

mode, daemon_bin, bind, tmpdir, out_json, repo_root = sys.argv[1:7]
port = int(bind.split(":")[1])
sys.path.insert(0, repo_root)

kernel32 = ctypes.windll.kernel32
JobObjectExtendedLimitInformation = 9
JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE = 0x2000
JOB_OBJECT_LIMIT_BREAKAWAY_OK = 0x800
CREATE_BREAKAWAY_FROM_JOB = 0x1000000
DETACHED_PROCESS = 8
CREATE_NEW_PROCESS_GROUP = 0x200
STILL_ACTIVE = 0x103
PROCESS_QUERY_LIMITED_INFORMATION = 0x1000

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

def _tls_ctx():
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    ctx.check_hostname = False
    ctx.verify_mode = ssl.CERT_NONE
    return ctx

def health_probe():
    for scheme in ("https", "http"):
        try:
            ctx = _tls_ctx() if scheme == "https" else None
            req = urllib.request.Request(f"{scheme}://127.0.0.1:{port}/health", method="GET")
            with urllib.request.urlopen(req, timeout=3, context=ctx) as resp:
                return True, json.loads(resp.read().decode("utf-8"))
        except Exception:
            continue
    return False, None

d = {"mode": mode}

# 1) host 自身是否已在某个 job 中（外层 job 探测）
me = kernel32.GetCurrentProcess()
res = wt.BOOL()
ok = kernel32.IsProcessInJob(me, None, ctypes.byref(res))
d["self_in_some_job"] = int(res.value) if ok else -1

# 2) 场景化 job 设置
h = None
if mode != "no-job":
    h = kernel32.CreateJobObjectW(None, None)
    d["create_job_ok"] = bool(h)
    eli = ELI()
    flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    if mode == "breakaway-ok":
        flags |= JOB_OBJECT_LIMIT_BREAKAWAY_OK
    eli.BasicLimitInformation.LimitFlags = flags
    d["set_limits_ok"] = bool(kernel32.SetInformationJobObject(h, JobObjectExtendedLimitInformation, ctypes.byref(eli), ctypes.sizeof(eli)))
    d["assign_ok"] = bool(kernel32.AssignProcessToJobObject(h, me))
    res2 = wt.BOOL()
    ok2 = kernel32.IsProcessInJob(me, h, ctypes.byref(res2))
    d["self_in_new_job"] = int(res2.value) if ok2 else -1
    eli2 = ELI()
    ok3 = kernel32.QueryInformationJobObject(h, JobObjectExtendedLimitInformation, ctypes.byref(eli2), ctypes.sizeof(eli2), None)
    d["queried_limit_flags"] = hex(eli2.BasicLimitInformation.LimitFlags) if ok3 else None

# 3) 隔离 env（临时 USERPROFILE + 临时 DB）——host 自身与 daemon 共用，
#    使 host 内 import 的 _RUNTIME_DIR 与 daemon 的 manifest 全部落 tmp
env = dict(os.environ)
env["USERPROFILE"] = tmpdir
env["CW_DAEMON_TASK_DB"] = os.path.join(tmpdir, "task.db")
env["CW_DAEMON_TRANSPORT"] = "http"
env["CW_DAEMON_HTTP_BIND"] = bind
cmd = [daemon_bin, "--http-bind", bind]

# 4) 场景化启动
spawn = {"mode": mode}
if mode == "legacy-degrade":
    # 复现修复前生产路径：带 breakaway flag -> winerror=5 -> 无 breakaway 降级
    try:
        p = subprocess.Popen(cmd, creationflags=DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB,
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env, close_fds=True)
        spawn.update(ok=True, pid=p.pid, used_breakaway_flag=True, downgraded=False)
    except OSError as e:
        we = getattr(e, "winerror", None)
        spawn.update(ok=False, first_winerror=we, used_breakaway_flag=True)
        if we in (5, 801):
            try:
                p = subprocess.Popen(cmd, creationflags=DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
                                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env, close_fds=True)
                spawn.update(ok=True, pid=p.pid, downgraded=True)
            except OSError as e2:
                spawn.update(ok=False, second_winerror=getattr(e2, "winerror", None), downgraded_attempt=True)
elif mode == "broker":
    # 修复后生产路径：WMI 中介（WmiPrvSE 代启，不在调用方 job）
    from server.daemon_autostart import _spawn_via_broker_win32
    try:
        proc = _spawn_via_broker_win32(cmd, env)
        spawn.update(ok=True, pid=proc.pid, method=getattr(proc, "method", None),
                     wrapper_pid=getattr(proc, "wrapper_pid", None), via="broker")
    except OSError as exc:
        spawn.update(ok=False, error=str(exc), via="broker_failed")
elif mode == "breakaway-ok":
    # 对照：job 允许 breakaway 时 F6 保留路径
    try:
        p = subprocess.Popen(cmd, creationflags=DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB,
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env, close_fds=True)
        spawn.update(ok=True, pid=p.pid, used_breakaway_flag=True)
    except OSError as e:
        spawn.update(ok=False, winerror=getattr(e, "winerror", None), used_breakaway_flag=True)
d["spawn"] = spawn

# 5) host 退出前等 daemon health 就绪（保证三组对照的 daemon 都达到可用态）
ready = False
hpid = None
t0 = time.time()
if spawn.get("ok"):
    while time.time() - t0 < 90:
        okh, hj = health_probe()
        if okh:
            ready = True
            hpid = hj.get("pid") if isinstance(hj, dict) else None
            break
        time.sleep(1.0)
d["health_ready_before_host_exit"] = ready
d["health_pid"] = hpid
d["health_ready_secs"] = round(time.time() - t0, 1) if ready else None

# 6) daemon 相对 host 内层 job 的归属（AC-02-2 核心观测：broker 应为 0）
if spawn.get("ok") and h:
    kid = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, spawn["pid"])
    res3 = wt.BOOL()
    ok4 = kernel32.IsProcessInJob(kid, h, ctypes.byref(res3)) if kid else False
    d["daemon_in_host_job"] = int(res3.value) if ok4 else -1
    if kid:
        kernel32.CloseHandle(kid)

with open(out_json, "w", encoding="utf-8") as f:
    json.dump(d, f, ensure_ascii=False)
# host 退出 -> 内层 job 最后句柄关闭 -> KILL_ON_JOB_CLOSE 触发（若 daemon 在内）
'''


def _rmtree_retry(path: str, attempts: int = 3) -> bool:
    for _ in range(attempts):
        try:
            shutil.rmtree(path)
            return True
        except OSError:
            time.sleep(1.0)
    return False


def run_case(mode: str, round_idx: int, daemon_bin: str = DAEMON_BIN) -> dict:
    """跑单轮实验：host 启动 daemon → host 退出 → 观察窗采样 → 清理。"""
    tmpdir = tempfile.mkdtemp(prefix="cw-e2-")
    out_json = os.path.join(tmpdir, f"host_{mode}_{round_idx}.json")
    host_src = os.path.join(tmpdir, f"host_{mode}_{round_idx}.py")
    with open(host_src, "w", encoding="utf-8") as f:
        f.write(HOST_SRC)

    host_env = dict(os.environ)
    host_env["USERPROFILE"] = tmpdir
    host_env["CW_DAEMON_TASK_DB"] = os.path.join(tmpdir, "task.db")

    entry = {"case": mode, "round": round_idx}
    host_proc = subprocess.Popen(
        [sys.executable, host_src, mode, daemon_bin, BIND, tmpdir, out_json,
         REPO_ROOT],
        cwd=REPO_ROOT, env=host_env,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    try:
        _out, err = host_proc.communicate(timeout=HOST_WAIT_TIMEOUT_S)
        entry["host_exit_code"] = host_proc.returncode
    except subprocess.TimeoutExpired:
        host_proc.kill()
        host_proc.wait()
        entry["host_exit_code"] = "timeout"
        err = ""
    if err and host_proc.returncode not in (0,):
        entry["host_stderr_tail"] = err[-2000:]

    host = {}
    if os.path.exists(out_json):
        with open(out_json, encoding="utf-8") as f:
            host = json.load(f)
    else:
        host = {"error": "host 未产出结果文件"}
    entry["host"] = host

    spawn = host.get("spawn", {})
    daemon_pid = spawn.get("pid") or host.get("health_pid")
    entry["daemon_pid"] = daemon_pid
    entry["health_ready_before_host_exit"] = host.get(
        "health_ready_before_host_exit")
    entry["daemon_in_host_job"] = host.get("daemon_in_host_job")

    if not spawn.get("ok") or not daemon_pid:
        entry.update(verdict="spawn-failed", samples=[],
                     alive_after_host_exit=None, final_health_ok=None)
        entry["cleanup"] = {"killed": False, "tmp_removed": _rmtree_retry(tmpdir)}
        _record(entry)
        return entry

    # host 退出 → job 关闭连坐留出窗口
    time.sleep(HOST_EXIT_SETTLE_S)

    # 观察窗采样：legacy-degrade 60s（预期早死，死后提前结束）；
    # broker / breakaway-ok 300s（AC-02-2 要求 >=300s 存活）
    observe = OBSERVE_SECS[mode]
    interval = SAMPLE_INTERVAL[mode]
    samples = []
    start = time.time()
    died_at = None
    while time.time() - start < observe:
        alive = proc_alive(daemon_pid)
        hok, hj = health_probe()
        samples.append({
            "t": round(time.time() - start, 1),
            "alive": alive,
            "health_ok": hok,
            "health_pid": hj.get("pid") if isinstance(hj, dict) else None,
        })
        if not alive:
            died_at = round(time.time() - start, 1)
            break
        time.sleep(interval)
    # 死亡复核：10s 后确认不复活
    if died_at is not None:
        time.sleep(10.0)
        if proc_alive(daemon_pid):
            samples.append({"t": round(time.time() - start + 10.0, 1),
                            "alive": True, "health_ok": health_probe()[0],
                            "health_pid": None, "note": "revived"})
    entry["samples"] = samples
    entry["died_at_secs"] = died_at
    alive_final = proc_alive(daemon_pid)
    entry["alive_after_host_exit"] = alive_final
    final_hok, _ = health_probe()
    entry["final_health_ok"] = final_hok

    if mode == "legacy-degrade":
        entry["verdict"] = "died" if not alive_final else "survived"
    else:
        entry["verdict"] = "survived" if (alive_final and final_hok) else "died"

    # 清理：仅杀实验 pid；删临时目录
    killed = kill_tree(daemon_pid)
    entry["cleanup"] = {
        "killed": killed,
        "confirmed_dead": not proc_alive(daemon_pid),
        "tmp_removed": _rmtree_retry(tmpdir),
    }
    _record(entry)
    return entry


# ---------------------------------------------------------------------------
# 结果累积与落盘
# ---------------------------------------------------------------------------

RESULTS = {
    "schema": "cw.e2.daemon-lifecycle.v1",
    "daemon_bin": DAEMON_BIN,
    "bind": BIND,
    "rounds_per_case": ROUNDS,
    "observe_secs": OBSERVE_SECS,
    "started_at": None,
    "finished_at": None,
    "shared_daemon_health_before": None,
    "shared_daemon_health_after": None,
    "cases": [],
    "summary": None,
}


def _record(entry: dict) -> None:
    RESULTS["cases"].append(entry)
    _write_results()


def _write_results() -> None:
    os.makedirs(PAYLOADS_DIR, exist_ok=True)
    RESULTS["finished_at"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
    RESULTS["summary"] = _summarize()
    with open(RESULTS_PATH, "w", encoding="utf-8") as f:
        json.dump(RESULTS, f, ensure_ascii=False, indent=2)


def _summarize() -> dict:
    summary = {}
    for case in CASES:
        rows = [c for c in RESULTS["cases"] if c.get("case") == case]
        if not rows:
            continue
        verdicts = [r.get("verdict") for r in rows]
        if case == "legacy-degrade":
            prediction = "dies"
            match = all(v == "died" for v in verdicts)
        else:
            prediction = "survives"
            match = all(v == "survived" for v in verdicts)
        summary[case] = {
            "rounds": len(rows),
            "verdicts": verdicts,
            "h1_or_fix_prediction": prediction,
            "match": match,
        }
    return summary


def _ensure_before_snapshot() -> None:
    if RESULTS["shared_daemon_health_before"] is None:
        RESULTS["started_at"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
        RESULTS["shared_daemon_health_before"] = shared_daemon_health_snapshot()


def run_all() -> int:
    """直接执行入口：三组 × ROUNDS 轮，写 e2-results.json，返回退出码。"""
    _ensure_before_snapshot()
    for case in CASES:
        for r in range(ROUNDS):
            entry = run_case(case, r)
            print(json.dumps({
                "case": entry["case"], "round": entry["round"],
                "verdict": entry["verdict"],
                "daemon_pid": entry.get("daemon_pid"),
                "died_at_secs": entry.get("died_at_secs"),
                "alive_after_host_exit": entry.get("alive_after_host_exit"),
                "final_health_ok": entry.get("final_health_ok"),
            }, ensure_ascii=False))
    RESULTS["shared_daemon_health_after"] = shared_daemon_health_snapshot()
    _write_results()
    summary = RESULTS["summary"] or {}
    ok = all(s.get("match") for s in summary.values()) and len(summary) == len(CASES)
    print("results written:", RESULTS_PATH)
    print("summary:", json.dumps(summary, ensure_ascii=False, indent=2))
    print("shared daemon before:", RESULTS["shared_daemon_health_before"])
    print("shared daemon after:", RESULTS["shared_daemon_health_after"])
    return 0 if ok else 1


# ---------------------------------------------------------------------------
# pytest 门控（默认跳过：重实验 ~35min，需显式 CW_E2_EXPERIMENT=1）
# ---------------------------------------------------------------------------

pytestmark = pytest.mark.skipif(
    sys.platform != "win32"
    or os.environ.get("CW_E2_EXPERIMENT") != "1"
    or not os.path.exists(DAEMON_BIN),
    reason="E2 重实验：需 win32 + CW_E2_EXPERIMENT=1 + cw-daemon.exe（默认跳过）",
)


def test_e2a_legacy_degrade_daemon_dies_with_host():
    """AC-03-2 前提 / H1 可证伪预测：job 内降级启动的 daemon 随 host 死。"""
    _ensure_before_snapshot()
    cases = [run_case("legacy-degrade", r) for r in range(ROUNDS)]
    RESULTS["cases"].extend(cases)
    _write_results()
    survived = [c for c in cases if c.get("verdict") != "died"]
    assert not survived, (
        "H1 证伪信号：legacy 降级启动的 daemon 在 host 退出后存活 "
        f"{len(survived)}/{len(cases)} 轮："
        + json.dumps([{k: c.get(k) for k in ("round", "verdict", "daemon_pid")}
                      for c in survived], ensure_ascii=False))


def test_e2b_broker_daemon_survives_host_exit():
    """AC-02-2 / AC-03-2：中介启动的 daemon 不在 host job，退出后存活 >=300s。"""
    _ensure_before_snapshot()
    cases = [run_case("broker", r) for r in range(ROUNDS)]
    RESULTS["cases"].extend(cases)
    _write_results()
    bad = [c for c in cases
           if c.get("verdict") != "survived" or not c.get("final_health_ok")]
    in_job = [c for c in cases if c.get("daemon_in_host_job") != 0]
    assert not bad, (
        "中介启动的 daemon 未在 host 退出后存活 >=300s 且 health 可用："
        + json.dumps([{k: c.get(k) for k in ("round", "verdict", "daemon_pid",
                                             "final_health_ok")}
                      for c in bad], ensure_ascii=False))
    assert not in_job, (
        "AC-02-2 核心断言失败：broker 启动的 daemon 仍在 host job 中："
        + json.dumps([{k: c.get(k) for k in ("round", "daemon_in_host_job")}
                      for c in in_job], ensure_ascii=False))


def test_e2c_breakaway_ok_daemon_survives_host_exit():
    """对照组：BREAKAWAY_OK job 内 F6 保留路径，host 退出后 daemon 存活。"""
    _ensure_before_snapshot()
    cases = [run_case("breakaway-ok", r) for r in range(ROUNDS)]
    RESULTS["cases"].extend(cases)
    _write_results()
    bad = [c for c in cases if c.get("verdict") != "survived"]
    assert not bad, (
        "breakaway-ok 对照组 daemon 未存活："
        + json.dumps([{k: c.get(k) for k in ("round", "verdict", "daemon_pid")}
                      for c in bad], ensure_ascii=False))


def pytest_sessionfinish(session, exitstatus):
    if RESULTS["cases"]:
        RESULTS["shared_daemon_health_after"] = shared_daemon_health_snapshot()
        _write_results()


if __name__ == "__main__":
    sys.exit(run_all())
