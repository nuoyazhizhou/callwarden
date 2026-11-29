"""建卡辅助：读 payloads 里的 desc/steps，经 subprocess 正确传参调用 cw task create。

规避两个已知问题（沿用 daemon-lastgasp/payloads/_create_card.py 先例）：
1. PowerShell 5.1 向原生命令传多行字符串会在换行处拆断参数；
2. Bash 每次调用 cwd 重置，cd 前缀易漏。

注意：--workspace-id 必须用 daemon 权威 id=1（1193 是源目录注册 id，
传 1193 报 E_WORKSPACE_PROJECT_MISMATCH）。

用法：python _create_f3f4_cards.py
"""
import json
import os
import subprocess
import sys

REPO = r"C:\git_work\callwarden"
HERE = os.path.dirname(os.path.abspath(__file__))

CARDS = [
    {
        "key": "F3",
        "title": ("server/daemon_autostart.py:_WIN32_BREAKAWAY_FALLBACK_ERRORS fix "
                  "收窄为 {801} 并补回归锁"
                  "（daemon-liveness 终审 F-3，低，备查项转执行）"),
        "desc": "f3-card-desc.txt",
        "steps": "f3-card-steps.json",
    },
    {
        "key": "F4",
        "title": ("server/daemon_autostart.py WMI 中介 cmd 包装多层引号边界测试加固"
                  "（daemon-liveness 终审 F-4，低，备查项转执行）"),
        "desc": "f4-card-desc.txt",
        "steps": "f4-card-steps.json",
    },
]


def create_one(card: dict) -> int:
    with open(os.path.join(HERE, card["desc"]), encoding="utf-8") as f:
        desc = f.read()
    with open(os.path.join(HERE, card["steps"]), encoding="utf-8") as f:
        steps = f.read()
    json.loads(steps)  # 传入前自检 steps 是合法 JSON
    cmd = ["cw", "task", "create", "--workspace-id", "1",
           "--title", card["title"], "--desc", desc, "--steps", steps]
    proc = subprocess.run(cmd, capture_output=True, text=True,
                          encoding="utf-8", errors="replace", timeout=120)
    sys.stdout.write(proc.stdout or "")
    sys.stderr.write(proc.stderr or "")
    return proc.returncode


def main() -> int:
    os.chdir(REPO)
    rc = 0
    for card in CARDS:
        print(f"=== creating {card['key']} card ===", flush=True)
        code = create_one(card)
        if code != 0:
            rc = code
    return rc


if __name__ == "__main__":
    sys.exit(main())
