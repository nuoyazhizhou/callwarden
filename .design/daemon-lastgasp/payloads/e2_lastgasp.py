"""E2：daemon last-gasp 三场景实验（C5，卡 T-1795945067436-04adf1c4）。

承接 daemon-liveness 终审 F-1 的 last-gasp 半边验收（AC-2-2 / AC-3-2）：
验证 panic hook 与优雅退出埋点向 <runtime>/last-gasp.jsonl 写结构化记录。

三重隔离（沿用 daemon-liveness E2 先例，绝不碰共享实例）：
  - USERPROFILE=<tmp>（HOME 同步重定向）→ manifest / 单实例锁 / PKI /
    last-gasp.jsonl 全落 <tmp>/.callwarden（http_server.rs http_manifest_dir
    读 USERPROFILE/HOME）
  - CW_DAEMON_TASK_DB=<tmp>\\task.db
  - --http-bind 127.0.0.1:<独立端口>（自动挑选空闲端口）

场景（C5）：
  (a) exit-record      ：直启隔离 daemon → 等 health 就绪 → `cw daemon stop`
                        （同 USERPROFILE 重定向，走 daemon.shutdown RPC 优雅路径，
                        E9 reuse）→ 进程退出后断言 last-gasp.jsonl 出现
                        reason="exit"、message 含 "shutdown RPC"、pid 匹配。
  (b) panic-record     ：直启隔离 daemon → 等 health 就绪 → 用同一二进制跑
                        `lastgasp-panic-selftest`（同 USERPROFILE，hidden 子命令
                        不进 serve 路径）→ 进程退出（101）后断言新增
                        reason="panic"、message 含 "lastgasp selftest:"、
                        location 非空、pid 匹配。
  (c) taskkill-control ：直启隔离 daemon → 记录当前行数 → `taskkill /F` 强杀 →
                        断言行数不变（负对照：能力边界，无新记录即 PASS；
                        沙箱拦截则记 N/A 留证）。

共享实例：只读 `cw daemon health` 前后留痕（AC-3-2），不重启、不杀、不写其
manifest/registry/DB。本脚本不含任何共享实例写操作。

二进制：rust_ext/target/debug/cw-daemon.exe（debug 构建，含本卡 last-gasp 改动，
sha256 见结果 JSON 的 binary_sha256 字段）。

清理：仅杀本实验 daemon pid（TerminateProcess）；删 <tmp>。
输出：e2-lastgasp-results.json（与本脚本同目录）。

用法：python e2_lastgasp.py [--scenario a|b|c|all] [--keep-tmp]
"""
from __future__ import annotations

import ctypes
import ctypes.wintypes as wt
import datetime
import glob
import hashlib
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time

REPO_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
DAEMON_BIN = os.path.join(REPO_ROOT, "rust_ext", "target", "debug", "cw-daemon.exe")
CW_EXE = "cw"
STILL_ACTIVE = 0x00000103
PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
kernel32 = ctypes.windll.kernel32


def sha256_of(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def alive(pid: int) -> bool:
    h = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not h:
        return False
    code = wt.DWORD()
    ok = kernel32.GetExitCodeProcess(h, ctypes.byref(code))
    kernel32.CloseHandle(h)
    return bool(ok) and code.value == STILL_ACTIVE


def terminate(pid: int) -> None:
    """仅杀本实验 daemon（能力边界：强杀实验实例，不碰共享实例）。"""
    h = kernel32.OpenProcess(0x0001, False, pid)
    if h:
        kernel32.TerminateProcess(h, 1)
        kernel32.CloseHandle(h)


def find_free_port(start: int = 6399) -> int:
    for port in range(start, start + 50):
        try:
            with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
                s.bind(("127.0.0.1", port))
            return port
        except OSError:
            continue
    raise RuntimeError("no free port in range")


def isolated_env(tmp: str) -> dict:
    env = dict(os.environ)
    env["USERPROFILE"] = tmp
    env["HOME"] = tmp
    env["CW_DAEMON_TASK_DB"] = os.path.join(tmp, "task.db")
    env["CW_DAEMON_TRANSPORT"] = "http"
    # Python CLI 的 pki 委托定位到本卡新构建二进制（避免命中已安装旧运行时）
    env["CW_DAEMON_BIN"] = DAEMON_BIN
    env.pop("CW_DAEMON_HTTP_ENDPOINT", None)
    return env


def bootstrap_pki(tmp: str, port: int) -> None:
    """离线初始化隔离 PKI（CA + 服务端证书 + pr_owner 客户端身份）。

    `cw pki init` 是幂等离线操作（本地 CA 签发，不连 daemon），落在
    <tmp>/.callwarden/pki（USERPROFILE 重定向同根）。daemon 启动时 ensure_ca
    幂等复用同一 CA，mTLS 客户端即可用 pr_owner 身份连隔离实例。"""
    r = subprocess.run(
        [CW_EXE, "pki", "init", "--bind", f"127.0.0.1:{port}"],
        cwd=REPO_ROOT, env=isolated_env(tmp),
        capture_output=True, text=True, timeout=120,
    )
    if r.returncode != 0:
        raise RuntimeError(f"pki init failed rc={r.returncode}: {r.stderr[:400]}")


def manifest_glob(tmp: str) -> list:
    return glob.glob(os.path.join(tmp, ".callwarden", "http-daemon.*.manifest.json"))


def last_gasp_file(tmp: str) -> str:
    return os.path.join(tmp, ".callwarden", "runtime", "last-gasp.jsonl")


def read_records(tmp: str) -> list:
    path = last_gasp_file(tmp)
    if not os.path.exists(path):
        return []
    records = []
    with open(path, "r", encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            try:
                records.append(json.loads(line))
            except json.JSONDecodeError:
                records.append({"_raw": line})
    return records


def wait_ready(tmp: str, timeout: float = 90.0) -> dict:
    """等隔离 daemon 就绪：manifest 出现 + `cw daemon health` 通过（全链路含 mTLS）。

    返回 {"endpoint":..., "pid":...}（来自 manifest）。"""
    deadline = time.time() + timeout
    manifest = None
    while time.time() < deadline:
        files = manifest_glob(tmp)
        if files:
            try:
                with open(files[0], "r", encoding="utf-8-sig") as f:
                    manifest = json.load(f)
                if manifest.get("pid"):
                    break
            except (OSError, json.JSONDecodeError):
                pass
        time.sleep(1.0)
    if not manifest:
        raise RuntimeError("isolated daemon manifest not ready in %.0fs" % timeout)
    # health 就绪轮询（cw daemon health 走 USERPROFILE 重定向发现隔离实例）
    while time.time() < deadline:
        r = subprocess.run(
            [CW_EXE, "daemon", "health"],
            cwd=REPO_ROOT, env=isolated_env(tmp),
            capture_output=True, text=True, timeout=30,
        )
        if r.returncode == 0:
            return {"endpoint": manifest.get("endpoint"), "pid": manifest["pid"]}
        time.sleep(2.0)
    raise RuntimeError("isolated daemon health not ready in %.0fs" % timeout)


def start_daemon(tmp: str, port: int):
    """直启隔离 daemon（DETACHED_PROCESS；stderr 留 <tmp>/daemon-stderr.log 供取证）。"""
    env = isolated_env(tmp)
    errlog = open(os.path.join(tmp, "daemon-stderr.log"), "ab")
    proc = subprocess.Popen(
        [DAEMON_BIN, "--http-bind", f"127.0.0.1:{port}"],
        cwd=REPO_ROOT, env=env,
        stdout=subprocess.DEVNULL, stderr=errlog,
        creationflags=0x00000008 | 0x200,  # DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
        close_fds=True,
    )
    errlog.close()
    return proc


def shared_health() -> dict:
    """共享 daemon 只读 health 留痕（AC-3-2）。不重启、不杀、不写。"""
    try:
        r = subprocess.run(
            [CW_EXE, "daemon", "health"],
            cwd=REPO_ROOT, capture_output=True, text=True, timeout=30,
        )
        try:
            return {"rc": r.returncode, "body": json.loads(r.stdout)}
        except json.JSONDecodeError:
            return {"rc": r.returncode, "stdout": r.stdout[:500], "stderr": r.stderr[:500]}
    except Exception as e:  # noqa: BLE001 — 留证用途，吞异常记录原文
        return {"rc": None, "error": repr(e)}


def cleanup(tmp: str, pid: int | None) -> None:
    if pid and alive(pid):
        terminate(pid)
    shutil.rmtree(tmp, ignore_errors=True)


# ---------------------------------------------------------------- 场景 (a)
def scenario_a() -> dict:
    """cw daemon stop（daemon.shutdown RPC 优雅路径）→ 断言 exit 记录。"""
    result = {"scenario": "a-exit-record"}
    tmp = tempfile.mkdtemp(prefix="cw-e2gasp-a-")
    port = find_free_port()
    result["endpoint"] = f"https://127.0.0.1:{port}"
    proc = None
    try:
        bootstrap_pki(tmp, port)
        proc = start_daemon(tmp, port)
        ready = wait_ready(tmp)
        pid = ready["pid"]
        result["daemon_pid"] = pid
        result["manifest_endpoint"] = ready.get("endpoint")
        result["records_before"] = len(read_records(tmp))

        # 优雅停止：cw daemon stop（USERPROFILE 同重定向 → 发现隔离实例）
        stop = subprocess.run(
            [CW_EXE, "daemon", "stop", "--wait", "30"],
            cwd=REPO_ROOT, env=isolated_env(tmp),
            capture_output=True, text=True, timeout=60,
        )
        try:
            result["stop_output"] = json.loads(stop.stdout)
        except json.JSONDecodeError:
            result["stop_output"] = {"rc": stop.returncode,
                                     "stdout": stop.stdout[:800],
                                     "stderr": stop.stderr[:800]}

        # 等进程真退出
        deadline = time.time() + 30
        while alive(pid) and time.time() < deadline:
            time.sleep(0.5)
        result["process_exited"] = not alive(pid)

        records = read_records(tmp)
        result["records_after"] = len(records)
        matched = None
        for rec in reversed(records):
            if rec.get("reason") == "exit":
                matched = rec
                break
        result["matched_record"] = matched
        result["pass"] = bool(
            result["process_exited"]
            and matched
            and "shutdown RPC" in str(matched.get("message", ""))
            and matched.get("pid") == pid
        )
    except Exception as e:  # noqa: BLE001 — 失败留证
        result["pass"] = False
        result["error"] = repr(e)
    finally:
        cleanup(tmp, proc.pid if proc else None)
    return result


# ---------------------------------------------------------------- 场景 (b)
def scenario_b() -> dict:
    """lastgasp-panic-selftest 注入 panic → 断言 panic 记录。"""
    result = {"scenario": "b-panic-record"}
    tmp = tempfile.mkdtemp(prefix="cw-e2gasp-b-")
    port = find_free_port()
    result["endpoint"] = f"https://127.0.0.1:{port}"
    proc = None
    try:
        bootstrap_pki(tmp, port)
        proc = start_daemon(tmp, port)
        ready = wait_ready(tmp)
        daemon_pid = ready["pid"]
        result["daemon_pid"] = daemon_pid
        result["records_before"] = len(read_records(tmp))

        # 同一二进制 + 同 USERPROFILE 跑 hidden selftest（不进 serve 路径）
        selftest = subprocess.Popen(
            [DAEMON_BIN, "lastgasp-panic-selftest"],
            cwd=REPO_ROOT, env=isolated_env(tmp),
            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            text=True,
        )
        _out, _err = selftest.communicate(timeout=60)
        result["selftest_pid"] = selftest.pid
        result["selftest_returncode"] = selftest.returncode
        result["selftest_stderr_tail"] = _err[-800:]

        records = read_records(tmp)
        result["records_after"] = len(records)
        matched = None
        for rec in reversed(records):
            if rec.get("reason") == "panic":
                matched = rec
                break
        result["matched_record"] = matched
        result["pass"] = bool(
            matched
            and "lastgasp selftest:" in str(matched.get("message", ""))
            and str(matched.get("location", "")).strip() not in ("", "None")
            and matched.get("pid") == selftest.pid
            and result["records_after"] == result["records_before"] + 1
        )
    except Exception as e:  # noqa: BLE001 — 失败留证
        result["pass"] = False
        result["error"] = repr(e)
    finally:
        cleanup(tmp, proc.pid if proc else None)
    return result


# ---------------------------------------------------------------- 场景 (c)
def scenario_c() -> dict:
    """taskkill /F 强杀负对照 → 断言无新记录（能力边界，无记录即 PASS）。"""
    result = {"scenario": "c-taskkill-control"}
    tmp = tempfile.mkdtemp(prefix="cw-e2gasp-c-")
    port = find_free_port()
    result["endpoint"] = f"https://127.0.0.1:{port}"
    proc = None
    try:
        bootstrap_pki(tmp, port)
        proc = start_daemon(tmp, port)
        ready = wait_ready(tmp)
        pid = ready["pid"]
        result["daemon_pid"] = pid
        result["records_before"] = len(read_records(tmp))

        # taskkill /F 强杀（能力边界场景：hook 不执行）
        # 中文 Windows 下 taskkill 输出为 GBK——errors=replace 防解码中断
        kill = subprocess.run(
            ["taskkill", "/F", "/PID", str(pid)],
            cwd=REPO_ROOT, capture_output=True, timeout=30,
            text=True, encoding="gbk", errors="replace",
        )
        result["taskkill_rc"] = kill.returncode
        result["taskkill_output"] = ((kill.stdout or "") + (kill.stderr or "")).strip()[:400]
        if kill.returncode != 0:
            # 沙箱拦截：记 N/A 留证（pass=None），由主理人裁定补跑环境
            result["pass"] = None
            result["na_reason"] = "taskkill 被拦截/失败（见 taskkill_output）"
        else:
            deadline = time.time() + 15
            while alive(pid) and time.time() < deadline:
                time.sleep(0.5)
            result["process_exited"] = not alive(pid)
            result["records_after"] = len(read_records(tmp))
            result["matched_record"] = None
            result["pass"] = bool(
                result["process_exited"]
                and result["records_after"] == result["records_before"]
            )
    except Exception as e:  # noqa: BLE001 — 失败留证
        result["pass"] = False
        result["error"] = repr(e)
    finally:
        cleanup(tmp, proc.pid if proc else None)
    return result


def main() -> int:
    scenario = "all"
    if "--scenario" in sys.argv:
        scenario = sys.argv[sys.argv.index("--scenario") + 1]
    if not os.path.exists(DAEMON_BIN):
        print("daemon binary not found:", DAEMON_BIN)
        return 2

    results = {
        "task": "T-1795945067436-04adf1c4",
        "feature": "daemon-lastgasp",
        "generated_at": datetime.datetime.now().astimezone().isoformat(timespec="seconds"),
        "daemon_bin": DAEMON_BIN,
        "build_profile": "debug",
        "binary_sha256": sha256_of(DAEMON_BIN),
        "isolation": "USERPROFILE+HOME=<tmp>, CW_DAEMON_TASK_DB=<tmp>/task.db, "
                     "独立 endpoint；仅杀实验 pid；实验后删 <tmp>",
        "shared_daemon_health_before": shared_health(),
        "scenarios": [],
    }

    runners = {"a": scenario_a, "b": scenario_b, "c": scenario_c}
    order = ["a", "b", "c"] if scenario == "all" else [scenario]
    for key in order:
        print(f"== scenario ({key}) running ...", flush=True)
        r = runners[key]()
        results["scenarios"].append(r)
        print(json.dumps({k: v for k, v in r.items() if k != "matched_record"},
                         ensure_ascii=False), flush=True)

    results["shared_daemon_health_after"] = shared_health()
    passes = [s.get("pass") for s in results["scenarios"]]
    results["summary"] = {
        "pass_count": sum(1 for p in passes if p is True),
        "na_count": sum(1 for p in passes if p is None),
        "fail_count": sum(1 for p in passes if p is False),
        "all_pass_or_na": all(p is not False for p in passes),
    }

    out = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                       "e2-lastgasp-results.json")
    with open(out, "w", encoding="utf-8") as f:
        json.dump(results, f, ensure_ascii=False, indent=2)
    print("written:", out)
    print(json.dumps(results["summary"], ensure_ascii=False))
    return 0 if results["summary"]["all_pass_or_na"] else 1


if __name__ == "__main__":
    sys.exit(main())
