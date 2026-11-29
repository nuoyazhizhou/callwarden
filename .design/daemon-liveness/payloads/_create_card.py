"""建卡辅助：读 payloads 里的 desc/steps，经 subprocess 正确传参调用 cw task create。

规避两个已知问题：
1. PowerShell 5.1 向原生命令传多行字符串会在换行处拆断参数；
2. Bash 每次调用 cwd 重置，cd 前缀易漏。

用法：python _create_card.py
"""
import json
import os
import subprocess
import sys

REPO = r"C:\git_work\callwarden"
HERE = os.path.dirname(os.path.abspath(__file__))
TITLE = ("[ROOT FIX 2] daemon_autostart.py:_popen_detached_win32 fix "
         "job 拒绝 breakaway 时静默降级改为中介启动并补 daemon 死亡可观测"
         "（续 F6，根修卡 T-1795507699058-41d9fcbc 残留 O-R6）")


def main() -> int:
    with open(os.path.join(HERE, "card-desc.txt"), encoding="utf-8") as f:
        desc = f.read()
    with open(os.path.join(HERE, "card-steps.json"), encoding="utf-8") as f:
        steps = f.read()
    json.loads(steps)  # 传入前自检 steps 是合法 JSON
    os.chdir(REPO)
    cmd = ["cw", "task", "create", "--workspace-id", "1",
           "--title", TITLE, "--desc", desc, "--steps", steps]
    proc = subprocess.run(cmd, capture_output=True, text=True,
                          encoding="utf-8", errors="replace", timeout=120)
    sys.stdout.write(proc.stdout or "")
    sys.stderr.write(proc.stderr or "")
    return proc.returncode


if __name__ == "__main__":
    sys.exit(main())
