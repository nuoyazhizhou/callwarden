"""B5a Adjudicator evidence manifest generator (final readback + hash + redaction check)."""

import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

CANONICAL = Path("C:/git_work/callwarden")
EV = CANONICAL / "evidence/B5a/20261226-r1-adjudicator"
TASK_ID = "T-1798334273140-ce92b12e"
WS_INST = "4baea3ff12c2ea5c"

raw = subprocess.run(
    ["cw", "task", "next-action", TASK_ID, "--workspace-instance-id", WS_INST, "--json"],
    cwd=str(CANONICAL), capture_output=True, text=True, encoding="utf-8", errors="replace",
)
if raw.returncode != 0:
    raise RuntimeError(f"next-action rc={raw.returncode}: {raw.stderr[:400]}")
final_proj = json.loads(raw.stdout)
assert final_proj["lifecycle_status"] == "closed" and final_proj["workflow_status"] == "completed", final_proj

artifacts = {}
token_hits = []
for p in sorted(EV.rglob("*")):
    if not p.is_file() or p.name == "manifest.json":
        continue
    rel = p.relative_to(EV).as_posix()
    data = p.read_bytes()
    artifacts[rel] = hashlib.sha256(data).hexdigest()
    txt = data.decode("utf-8", errors="replace")
    for m in re.finditer(r'"(?:lease_token|token|raw_token)"\s*:\s*"([0-9a-fA-F]{32,})"', txt):
        token_hits.append(rel)
assert not token_hits, f"raw token like value found: {token_hits}"

manifest = {
    "schema": "callwarden-adjudicator-evidence-manifest/v1",
    "dispatch_id": "DSP-B5A-20261226-04",
    "task_id": TASK_ID,
    "step_id": "S-1798334370817-0fefa4a8",
    "node": "B5a",
    "ac": "AC-B5a",
    "role": "adjudicator",
    "identity": {
        "agent_id": "wb-adj-b5a-ce92b12e-r1",
        "agent_instance_id": "inst-wb-adj-b5a-ce92b12e-r1-20261226",
        "session_id": "sess-wb-adj-b5a-ce92b12e-r1-20261226",
        "model_id": "hy4.1-flash",
        "role": "adjudicator",
    },
    "outcome": "adjudicator_accepted",
    "terminal_projection": {
        "lifecycle_status": final_proj["lifecycle_status"],
        "workflow_status": final_proj["workflow_status"],
        "review_state": final_proj["review"]["state"],
        "blocking_reasons": final_proj["blocking_reasons"],
        "inbound_handoff_event_id": final_proj["inbound_handoff"]["handoff_event_id"],
        "inbound_handoff_outcome": final_proj["inbound_handoff"]["outcome"],
    },
    "verdict_id": "V-9a0672fbe912b7f70e918d40",
    "handoff_event_id": "he-d0b34cf783fef4dee5e8b61b",
    "handoff_request_id": "rq-T-1798334273140-ce92b12e-adj-handoff-1",
    "candidate_head": "aaaa673e33e80383813d67f85badda0cc9864914",
    "candidate_diff_sha256": "260d99c61cd74fa9d07e9f91e25493af49f617aeb91f8786c4ad171129c44425",
    "frozen_inputs_sha256": {
        "evidence/B5a/20261226-r1/manifest.json": "6bb601e5405235b4a4e2783ae20a7cd57473b83a4359ba4fe5250ed9843d58ad",
        "evidence/B5a/20261226-r1-review/manifest.json": "00783f2cd7cbe918471906acea7fd3f5ba4978b3226f4d24ee90a8c55ed679f0",
        "docs/reports/review-T-1798334273140-ce92b12e-20261226.md": "9447fea06c1f8f35ba4bfa202e8cbb436130789fa6d2ac383e7b8a5a201caac0",
        "evidence/B5a/20261226-r1-tester/manifest.json": "c6200f1e3729e42af55ad4cced8b1849a7bc8311da8d569e27e1cffed010311e",
        "evidence/B5a/20261226-r1-tester/AC-B5a.md": "a45975b9fb1e652ad3813c8192be1967674758e57546ef09699ee7a8c40a3275",
    },
    "non_blocking_findings": ["F1 suggestion owner_route=planner", "F2 info owner_route=executor"],
    "redaction": {"raw_lease_token_in_evidence": False, "token_like_hits": token_hits},
    "artifacts_sha256": artifacts,
    "artifacts_count": len(artifacts),
    "manifest_self_sha256_note": "本清单不含自身哈希；交付时由接收方现场复算",
}
(EV / "manifest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print(json.dumps({"artifacts_count": len(artifacts), "terminal": manifest["terminal_projection"],
                  "manifest_sha256": hashlib.sha256((EV / "manifest.json").read_bytes()).hexdigest()},
                 ensure_ascii=False, indent=2))
sys.exit(0)
