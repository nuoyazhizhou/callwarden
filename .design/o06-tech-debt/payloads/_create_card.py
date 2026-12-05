"""O-06 建卡辅助：读同目录 card-desc.txt / card-steps.json，经 subprocess 正确传参调用 cw task create。

沿用 .design/daemon-workspace-test-hang/payloads/_create_card.py 的先例，规避两个已知问题：
1. PowerShell 5.1 向原生命令传多行字符串会在换行处拆断参数；
2. Bash 每次调用 cwd 重置，cd 前缀易漏。

硬约束：
- --workspace-id 必须是 task DB 权威 id 1（= callwarden；不是 registry ROWID），否则 E_WORKSPACE_PROJECT_MISMATCH。
- 不传 --identity-policy / --role-contracts：由 daemon 注入 A' 三角色默认模板（与 CLI 说明一致）。
- target_file 一律逗号分隔多文件（'+' 是本卡第 1 项要修的缺陷本身，禁用）。
- check_items 必须是字符串；action 仅 implement/fix/test/audit；description 首行 REQ-。

用法：python _create_card.py
"""
import json
import os
import subprocess
import sys

REPO = r"C:\git_work\callwarden"
HERE = os.path.dirname(os.path.abspath(__file__))
CW = r"C:\Users\wanpi\AppData\Roaming\Python\Python314\Scripts\cw"
TITLE = (
    "[DEBT] O-06 验证期技术债收口："
    "handle_task_report target_file 分隔符 / evaluate_next_action_inner applied_pending_close 豁免 / "
    "DaemonState::default 指纹 2 次哈希去重与注释订正 / wshang_probe 移除 / "
    "DAEMON_ENV_LOCK 跨模块共享 / ac-map 冻结名勘误"
    "（上游 T-1795956932379-8a5cda68 closed @0594d07）"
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
        assert "+" not in s["target_file"], f"step#{i} target_file 含 '+'（缺陷本身，禁用）"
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
