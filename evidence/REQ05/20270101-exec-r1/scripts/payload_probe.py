# -*- coding: utf-8 -*-
"""Pre-flight probe (does not touch product files)."""
from __future__ import annotations

import shutil
import sys
import textwrap
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[4]
sys.path.insert(0, str(Path(__file__).resolve().parent))
import s2_payloads  # noqa: E402

probe = ROOT / "evidence" / "REQ05" / "20270101-exec-r1" / "logs" / "payload_probe"
if probe.exists():
    shutil.rmtree(probe)
(probe / ".github" / "workflows").mkdir(parents=True)
shutil.copy2(ROOT / ".github" / "workflows" / "release.yml", probe / ".github" / "workflows" / "release.yml")
out, meta = s2_payloads.build_release_yml(probe)
(probe / ".github" / "workflows" / "release.yml").write_text(out, encoding="utf-8")
y = yaml.safe_load(out)
steps = {s.get("name"): s for s in y["jobs"]["github-release"]["steps"]}
block = steps["Verify daemon assets and write SHA-256SUMS"]["run"]
lines = block.splitlines()
i0 = next(i for i, l in enumerate(lines) if l.strip() == "python - <<'PY'")
i1 = next(i for i in range(i0 + 1, len(lines)) if lines[i].strip() == "PY")
code = textwrap.dedent("\n".join(lines[i0 + 1:i1])) + "\n"
compile(code, "<verify>", "exec")
print("meta=", meta)
print("jobs=", sorted(y["jobs"]))
print("heredoc compiled OK, lines=", len(code.splitlines()))
print("release.yml tail:")
print("\n".join(out.splitlines()[-20:]))
