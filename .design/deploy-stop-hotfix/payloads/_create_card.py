"""deploy-stop hotfix 建卡辅助：读同目录 card-desc.txt / card-steps.json，经 subprocess 调用 cw task create。

沿用 .design/o06-tech-debt/payloads/_create_card.py 先例（规避 PowerShell 多行参数拆断）。
--workspace-id 1 为 task DB 权威 id（callwarden）；不传 --role-contracts，由 daemon 注入默认模板。
"""
import json
import os
import subprocess
import sys

REPO = r"C:\git_work\callwarden"
HERE = os.path.dirname(os.path.abspath(__file__))
CW = r"C:\Users\wanpi\AppData\Roaming\Python\Python314\Scripts\cw"
TITLE = (
    "[HOTFIX] 部署脚本停 daemon 止血：daemon.shutdown 优雅排空优先 + "
    "-MaintenanceWindow 显式授权 fail-closed + maintenance.json 维护通告"
    "（scripts/refresh_shared_runtime.ps1）"
)


def main() -> int:
    with open(os.path.join(HERE, "card-desc.txt"), encoding="utf-8-sig") as f:
        desc = f.read()
    with open(os.path.join(HERE, "card-steps.json"), encoding="utf-8-sig") as f:
        steps_raw = f.read()
    steps = json.loads(steps_raw)
    for i, s in enumerate(steps):
        assert isinstance(s.get("check_items"), str), f"step#{i} check_items 必须是字符串"
        assert s.get("action") in ("implement", "fix", "test", "audit"), f"step#{i} action 非法"
        assert s.get("target_file"), f"step#{i} target_file 为空"
    assert desc.splitlines()[0].startswith("REQ-"), "description 首行必须是 REQ-xx"

    os.chdir(REPO)
    cmd = [CW, "task", "create", "--workspace-id", "1",
           "--title", TITLE, "--desc", desc, "--steps", steps_raw]
    proc = subprocess.run(cmd, capture_output=True, text=True,
                          encoding="utf-8", errors="replace", timeout=180)
    sys.stdout.write(proc.stdout or "")
    sys.stderr.write(proc.stderr or "")
    return proc.returncode


if __name__ == "__main__":
    sys.exit(main())
