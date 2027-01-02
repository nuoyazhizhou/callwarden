import hashlib, sys
from pathlib import Path

required = (
    "cw-daemon-windows-amd64.exe",
    "cw-daemon-linux-amd64",
    "cw-daemon-linux-arm64",
)
base = Path("release-assets")
errors = []
sums = []
for name in required:
    asset = base / name
    sidecar = base / (name + ".sha256")
    if not asset.is_file() or asset.stat().st_size == 0:
        errors.append(f"missing or empty asset: {asset}")
        continue
    if not sidecar.is_file():
        errors.append(f"missing sidecar: {sidecar}")
        continue
    actual = hashlib.sha256(asset.read_bytes()).hexdigest()
    parts = sidecar.read_text(encoding="utf-8").strip().split()
    expected = parts[0] if parts else ""
    fname = parts[-1].lstrip("*").replace("\\", "/").split("/")[-1] if parts else ""
    if len(parts) < 2 or fname != name or expected.lower() != actual:
        errors.append(f"checksum mismatch for {name}: sidecar={expected} actual={actual}")
        continue
    sums.append(f"{actual}  {name}")
    print(f"OK {name} {actual}")
if errors:
    for e in errors:
        print("::error::" + e, file=sys.stderr)
    sys.exit(1)
(base / "SHA-256SUMS").write_text("\n".join(sums) + "\n", encoding="utf-8", newline="\n")
print("Wrote release-assets/SHA-256SUMS")
