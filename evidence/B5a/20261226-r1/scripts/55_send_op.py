"""Generic op sender to the controlled holder process (no token ever leaves holder).

Usage: python 55_send_op.py <op> <rid> [spec.json]
For op=handoff, spec.json holds the handoff params (without identity/token/fencing).
"""

import json
import sys
import time
from pathlib import Path

EV = Path(r"C:/git_work/callwarden/evidence/B5a/20261226-r1")
QUEUE = Path(r"C:/Users/wanpi/AppData/Local/Temp/cw_b5a_ce92b12e_work/queue")
RES = EV / "receipts"


def main():
    op = sys.argv[1]
    rid = sys.argv[2]
    spec = {"id": rid, "op": op}
    if len(sys.argv) > 3:
        spec["params"] = json.loads(Path(sys.argv[3]).read_text(encoding="utf-8"))
    tmp = QUEUE / f"{rid}.tmp"
    tmp.write_text(json.dumps(spec, ensure_ascii=False, indent=2), encoding="utf-8")
    tmp.replace(QUEUE / f"{rid}.cmd.json")
    result_path = RES / f"{rid}.result.json"
    deadline = time.time() + 120
    while time.time() < deadline:
        if result_path.is_file():
            data = json.loads(result_path.read_text(encoding="utf-8"))
            print(json.dumps(data, ensure_ascii=False, indent=2))
            return 0 if data.get("ok") else 1
        time.sleep(0.5)
    print("TIMEOUT waiting for", result_path)
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
