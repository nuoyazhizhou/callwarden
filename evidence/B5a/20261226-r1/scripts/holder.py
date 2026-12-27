# DSP-B5A-20261226-01 controlled holder process.
# Role: executor / RuntimeRole: implementer / Task: T-1798334273140-ce92b12e
# Step: S-1798334370817-0fefa4a8 (action=fix)
#
# One controlled process owns the whole governance credential lifetime:
#   agent.register -> lease.acquire(role=implementer) -> task.claim
#   -> command loop (run / report / handoff / next_action / renew / release / ping / quit)
#   -> finally lease.release (same identity, same in-memory token).
#
# The raw lease token NEVER enters any file, argv, env var, log, receipt or stdout.
# Only sanitized fields (lease_id, role, fencing_counter, expires_at, ...) are persisted.
import json
import os
import subprocess
import sys
import time
import traceback
from pathlib import Path

sys.path.insert(0, r"C:\git_work")
from callwarden.server.daemon_client import HttpDaemonRpcClient

TASK_ID = "T-1798334273140-ce92b12e"
STEP_ID = "S-1798334370817-0fefa4a8"
AGENT_ID = "wb-exec-b5a-ce92b12e-r1"
INSTANCE_ID = "inst-wb-exec-b5a-ce92b12e-r1-20261226"
SESSION_ID = "sess-wb-exec-b5a-ce92b12e-r1-20261226"
MODEL_ID = "deepseek-v4.1-flash"
ROLE = "executor"
LEASE_ROLE = "implementer"
PROMPT_HASH = "sha256:705520c23d40aafb3d509b167381291daba41b06377c26871c3938d3b24efbed"
WORKSPACE_INSTANCE_ID = "4baea3ff12c2ea5c"

WORK = Path(r"C:\Users\wanpi\AppData\Local\Temp\cw_b5a_ce92b12e_work")
EVID = Path(r"C:\git_work\callwarden\evidence\B5a\20261226-r1")
CMDDIR = WORK / "queue"
RESDIR = EVID / "receipts"
LOG = EVID / "logs" / "holder.log"

IDENTITY = {
    "agent_id": AGENT_ID,
    "agent_instance_id": INSTANCE_ID,
    "client_id": "workbuddy-local",
    "provider": "workbuddy",
    "model_id": MODEL_ID,
    "model_mode": "executor-implementer",
    "system_fingerprint": "",
    "session_id": SESSION_ID,
    "role": ROLE,
    "runtime_hash": "cw-executor-senior-engineer-v1",
}

SECRET_KEYS = ("token", "lease_token", "raw_token", "authorization")


def sanitize(obj):
    if isinstance(obj, dict):
        return {k: sanitize(v) for k, v in obj.items() if k not in SECRET_KEYS}
    if isinstance(obj, list):
        return [sanitize(x) for x in obj]
    return obj


def log(msg):
    LOG.parent.mkdir(parents=True, exist_ok=True)
    line = "%s %s" % (time.strftime("%H:%M:%S"), msg)
    with LOG.open("a", encoding="utf-8") as f:
        f.write(line + "\n")


def write_state(phase, extra=None):
    state = {"phase": phase, "ts": time.time(), "task_id": TASK_ID, "step_id": STEP_ID}
    if extra:
        state.update(extra)
    (WORK / "state.json").write_text(
        json.dumps(state, ensure_ascii=False, indent=2), encoding="utf-8"
    )


def sanitized(obj, keys):
    return {k: obj.get(k) for k in keys}


def main():
    WORK.mkdir(parents=True, exist_ok=True)
    CMDDIR.mkdir(parents=True, exist_ok=True)
    RESDIR.mkdir(parents=True, exist_ok=True)
    manifest = sorted(
        (Path(os.environ["USERPROFILE"]) / ".callwarden").glob(
            "http-daemon.*.manifest.json"
        ),
        key=lambda p: p.stat().st_mtime,
        reverse=True,
    )[0]
    endpoint = json.loads(manifest.read_text(encoding="utf-8"))["endpoint"]
    client = HttpDaemonRpcClient(endpoint=endpoint, verify_health=False, validate_manifest=False)
    log("holder start endpoint=%s" % endpoint)
    write_state("starting", {"endpoint": endpoint})

    reg = client.call(
        "agent.register",
        {
            "agent_id": AGENT_ID,
            "agent_name": "WB executor Zheng Duixian for DSP-B5A-20261226-01 T-1798334273140-ce92b12e",
            "capabilities": ["cw-executor-senior-engineer"],
            "identity": IDENTITY,
        },
    )
    log(
        "agent.register ok: %s"
        % json.dumps(
            sanitized(reg, ("agent_id", "status", "agent_instance_id", "session_id", "role")),
            ensure_ascii=False,
        )
    )
    write_state("registered")

    lease = client.call(
        "lease.acquire",
        {
            "task_id": TASK_ID,
            "role": LEASE_ROLE,
            "ttl_seconds": 14400,
            "identity": IDENTITY,
        },
    )
    raw_token = lease.get("token", "")
    if not raw_token:
        log("FATAL: lease.acquire returned no raw token; keys=%s" % sorted(lease.keys()))
        write_state("fatal_no_token")
        sys.exit(2)
    fencing = lease.get("fencing_counter")
    lease_sanitized = sanitized(
        lease, ("lease_id", "fencing_counter", "acquired_at", "expires_at", "role", "task_id")
    )
    log("lease.acquire ok (token held in memory only): %s" % json.dumps(lease_sanitized, ensure_ascii=False))
    write_state(
        "lease_acquired",
        {"lease_id": lease.get("lease_id"), "fencing_counter": fencing, "expires_at": lease.get("expires_at")},
    )

    claim = client.call(
        "task.claim",
        {
            "task_id": TASK_ID,
            "agent_session_id": SESSION_ID,
            "identity": IDENTITY,
            "lease_token": raw_token,
            "fencing_counter": fencing,
            "contract_claim": {
                "skill_id": "cw-executor-senior-engineer",
                "skill_version": "1",
                "prompt_hash": PROMPT_HASH,
            },
        },
    )
    log("task.claim ok: %s" % json.dumps(sanitize(claim), ensure_ascii=False, default=str)[:4000])
    write_state("claimed", {"claim": sanitize(claim)})
    (EVID / "claim_receipt_sanitized.json").write_text(
        json.dumps(
            {
                "dispatch_id": "DSP-B5A-20261226-01",
                "task_id": TASK_ID,
                "step_id": STEP_ID,
                "identity": sanitized(IDENTITY, ("agent_id", "agent_instance_id", "session_id", "model_id", "role")),
                "register": sanitized(reg, ("agent_id", "status", "agent_instance_id", "session_id", "role")),
                "lease": lease_sanitized,
                "claim": sanitize(claim),
                "token_redaction": "raw lease token 仅 holder 进程内存使用；未落盘、未进 argv、未回显",
            },
            ensure_ascii=False,
            indent=2,
            default=str,
        ),
        encoding="utf-8",
    )

    released = False
    try:
        while True:
            cmds = sorted(CMDDIR.glob("*.cmd.json"), key=lambda p: p.stat().st_mtime)
            for c in cmds:
                spec = {}
                try:
                    spec = json.loads(c.read_text(encoding="utf-8"))
                    op = spec.get("op")
                    rid = spec.get("id", "unnamed")
                    result = {"id": rid, "op": op}
                    if op == "run":
                        cmd = spec["cmd"]
                        cwd = spec.get("cwd")
                        out_log = Path(spec["out"])
                        out_log.parent.mkdir(parents=True, exist_ok=True)
                        timeout_sec = int(spec.get("timeout_sec", 14400))
                        env_extra = spec.get("env", {})
                        env = dict(os.environ)
                        for k in (
                            "CW_DAEMON_BIN",
                            "CALLWARDEN_HOME",
                            "CALLWARDEN_WORKSPACE",
                            "CALLWARDEN_DAEMON_ENDPOINT",
                            "CW_DAEMON_ENDPOINT",
                        ):
                            env.pop(k, None)
                        env.update(env_extra)
                        log(
                            "run %s: %s (cwd=%s, out=%s)"
                            % (rid, " ".join(cmd[:6]) + (" ..." if len(cmd) > 6 else ""), cwd, out_log)
                        )
                        t0 = time.time()
                        with out_log.open("wb") as fh:
                            proc = subprocess.run(
                                cmd,
                                cwd=cwd,
                                env=env,
                                stdout=fh,
                                stderr=subprocess.STDOUT,
                                timeout=timeout_sec,
                            )
                        rc = proc.returncode
                        dur = round(time.time() - t0, 1)
                        log("run %s finished rc=%s dur=%ss" % (rid, rc, dur))
                        result.update({"rc": rc, "duration_sec": dur, "out_log": str(out_log)})
                        write_state("ran", {"last_run": result})
                    elif op == "report":
                        params = dict(spec.get("params") or {})
                        params["identity"] = IDENTITY
                        params["agent_session_id"] = SESSION_ID
                        params["lease_token"] = raw_token
                        params["fencing_counter"] = fencing
                        resp = client.call("task.report", params)
                        result.update({"ok": True, "response": sanitize(resp)})
                        log("task.report ok: %s" % json.dumps(sanitize(resp), ensure_ascii=False)[:1500])
                    elif op == "handoff":
                        params = dict(spec.get("params") or {})
                        params["identity"] = IDENTITY
                        params["lease_token"] = raw_token
                        params["fencing_counter"] = fencing
                        resp = client.call("task.handoff", params)
                        result.update({"ok": True, "response": sanitize(resp)})
                        log("task.handoff ok: %s" % json.dumps(sanitize(resp), ensure_ascii=False)[:1500])
                    elif op == "next_action":
                        resp = client.call(
                            "task.next_action",
                            {"task_id": TASK_ID, "workspace_instance_id": WORKSPACE_INSTANCE_ID},
                        )
                        result.update({"ok": True, "response": sanitize(resp)})
                    elif op == "renew":
                        r = client.call(
                            "lease.renew",
                            {"task_id": TASK_ID, "role": LEASE_ROLE, "token": raw_token, "identity": IDENTITY},
                        )
                        log(
                            "lease.renew: %s"
                            % json.dumps(sanitized(r, ("lease_id", "fencing_counter", "expires_at")), ensure_ascii=False)
                        )
                        result.update({"ok": True, "lease": sanitized(r, ("lease_id", "fencing_counter", "expires_at"))})
                    elif op == "release":
                        r = client.call(
                            "lease.release",
                            {"task_id": TASK_ID, "role": LEASE_ROLE, "token": raw_token, "identity": IDENTITY},
                        )
                        log(
                            "lease.release: %s"
                            % json.dumps(sanitized(r, ("status", "fencing_counter", "released_at", "lease_id")), ensure_ascii=False)
                        )
                        result.update({"ok": True, "release": sanitized(r, ("status", "fencing_counter", "released_at", "lease_id"))})
                        released = True
                        write_state("released")
                    elif op == "ping":
                        result.update({"ok": True, "ts": time.time()})
                    elif op == "quit":
                        log("quit requested (no release)")
                        RESDIR.joinpath(rid + ".result.json").write_text(
                            json.dumps({"id": rid, "op": "quit", "ok": True}, ensure_ascii=False), encoding="utf-8"
                        )
                        write_state("quit")
                        return
                    else:
                        raise RuntimeError("unknown op %r" % op)
                    RESDIR.joinpath(rid + ".result.json").write_text(
                        json.dumps(sanitize(result), ensure_ascii=False, indent=2, default=str), encoding="utf-8"
                    )
                except Exception:
                    log("command %s error:\n%s" % (c.name, traceback.format_exc()[-2000:]))
                    try:
                        RESDIR.joinpath(spec.get("id", c.stem) + ".result.json").write_text(
                            json.dumps(
                                {"id": spec.get("id", c.stem), "error": traceback.format_exc()[-1500:]},
                                ensure_ascii=False,
                                indent=2,
                            ),
                            encoding="utf-8",
                        )
                    finally:
                        c.unlink(missing_ok=True)
                finally:
                    c.unlink(missing_ok=True)
            if released:
                break
            time.sleep(2)
    finally:
        if not released:
            log("finally: releasing lease (same identity, same in-memory token)")
            try:
                r = client.call(
                    "lease.release",
                    {"task_id": TASK_ID, "role": LEASE_ROLE, "token": raw_token, "identity": IDENTITY},
                )
                log(
                    "finally lease.release: %s"
                    % json.dumps(sanitized(r, ("status", "fencing_counter", "released_at", "lease_id")), ensure_ascii=False)
                )
                write_state("released_in_finally")
            except Exception:
                log("finally lease.release FAILED:\n%s" % traceback.format_exc()[-1500:])
                write_state("release_failed_in_finally")
    log("holder exit")


if __name__ == "__main__":
    main()
