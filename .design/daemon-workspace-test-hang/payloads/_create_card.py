"""建卡辅助：读同目录 card-desc.txt / card-steps.json，经 subprocess 正确传参调用 cw task create。

沿用 .design/daemon-liveness/payloads/_create_card.py 的先例，规避两个已知问题：
1. PowerShell 5.1 向原生命令传多行字符串会在换行处拆断参数；
2. Bash 每次调用 cwd 重置，cd 前缀易漏。

硬约束：
- --workspace-id 必须是 task DB 权威 id 1（不是 registry 的 1193），否则 E_WORKSPACE_PROJECT_MISMATCH。
- 不传 --identity-policy / --role-contracts：由 daemon 注入 A' 三角色默认模板（与 CLI 说明一致）。

用法：python _create_card.py
"""
import json
import os
import subprocess
import sys

REPO = r"C:\git_work\callwarden"
HERE = os.path.dirname(os.path.abspath(__file__))
TITLE = (
    "[ROOT FIX] daemon::workspace 并行测试 hang："
    "WorkspaceRegistry::read_conn conn Mutex / validate_owned_path 属主 SID 探测 / "
    "临时 DB 文件 IO 三候选插桩定因后最小修复"
    "（T8-R-01 定位卡 T-1795895017560-df957d88 的『修复单另立』，解锁 T6-02 泄漏复验）"
)


def main() -> int:
    with open(os.path.join(HERE, "card-desc.txt"), encoding="utf-8") as f:
        desc = f.read()
    with open(os.path.join(HERE, "card-steps.json"), encoding="utf-8") as f:
        steps_raw = f.read()
    steps = json.loads(steps_raw)  # 传入前自检 steps 是合法 JSON
    for i, s in enumerate(steps):
        assert isinstance(s.get("check_items"), str), f"step#{i} check_items 必须是字符串"
        assert s.get("action") in ("implement", "fix", "test", "audit"), f"step#{i} action 非法: {s.get('action')}"
        assert s.get("target_file"), f"step#{i} target_file 为空"
    assert desc.splitlines()[0].startswith("REQ-"), "description 首行必须是 REQ-xx"

    os.chdir(REPO)
    cmd = ["cw", "task", "create", "--workspace-id", "1",
           "--title", TITLE, "--desc", desc, "--steps", steps_raw]
    proc = subprocess.run(cmd, capture_output=True, text=True,
                          encoding="utf-8", errors="replace", timeout=180)
    sys.stdout.write(proc.stdout or "")
    sys.stderr.write(proc.stderr or "")
    return proc.returncode


if __name__ == "__main__":
    sys.exit(main())
