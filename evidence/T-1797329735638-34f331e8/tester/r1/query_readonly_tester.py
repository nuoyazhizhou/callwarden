# Tester read-only queries for T-1797389700468-db582ca4 (R3 re-verification).
# Fetches task.events / task.governance_projection.get / task.assignment.status /
# lease.list_events for OBS-001 / P3-D / P3-C via daemon read-only RPC.
# No writes, no history mutation. Raw exports land in per-case directories.
import json
import os
import sys

for _p in (r"C:/git_work", r"C:/git_work/callwarden"):
    if _p not in sys.path:
        sys.path.insert(0, _p)

from server.daemon_client import HttpDaemonRpcClient  # noqa: E402

BASE = os.path.dirname(os.path.abspath(__file__))

CASES = {
    "obs-001": "T-1797319854579-97f1d64c",
    "p3-d": "T-1797319853748-666ccba4",
    "p3-c": "T-1797300807963-f52d2118",
}

# method -> output filename
QUERIES = [
    ("task.events", "events-raw.json"),
    ("task.governance_projection.get", "projection-raw.json"),
    ("task.assignment.status", "assignment-raw.json"),
    ("lease.list_events", "lease-events-raw.json"),
]


def main() -> int:
    client = HttpDaemonRpcClient.get_instance()
    summary = {}
    for dirname, tid in CASES.items():
        outdir = os.path.join(BASE, dirname)
        os.makedirs(outdir, exist_ok=True)
        entry = {"task_id": tid}
        for method, fname in QUERIES:
            params = {"task_id": tid}
            try:
                res = client.call(method, params)
                payload = {"ok": True, "method": method, "params": params, "result": res}
            except Exception as exc:  # noqa: BLE001
                payload = {"ok": False, "method": method, "params": params, "error": repr(exc)}
            path = os.path.join(outdir, fname)
            with open(path, "w", encoding="utf-8") as fh:
                json.dump(payload, fh, ensure_ascii=False, indent=2, default=str)
            entry[fname] = {"path": path, "ok": payload["ok"]}
        summary[dirname] = entry
    print(json.dumps(summary, ensure_ascii=False, indent=2, default=str))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
