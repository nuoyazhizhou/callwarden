"""AC-A5 负向验证驱动：在 scratch 树对 route_matrix.rs 注入四类缺陷，证明新测试能检出。

注入类别（ contracts.md A5 负向「重复、漏项、错误 RPC 必须被检出，禁止用自身长度自证」）：
  A missing      漏项：删除 task_handoff 条目
  B duplicate    重复：复制 task_handoff 条目
  C wrong-rpc    错误 RPC：task.handoff → task.handoff.wrong
  D same-count-renamed 同数异名：task_handoff → task_handoff2（计数不变，仅名称漂移）

scratch 树与候选树同版（仅 route_matrix.rs 注入差异）；CARGO_TARGET_DIR 与候选共用，
仅重编 callwarden-core。每次注入后还原候选版。日志落 evidence/A5/v1/。
"""
import json
import os
import shutil
import subprocess
import sys

SCRATCH = r"C:/Users/wanpi/AppData/Local/Temp/cw_a5_inject_scratch"
RS = os.path.join(SCRATCH, "rust_ext", "src", "daemon", "route_matrix.rs")
EV = r"C:/git_work/callwarden/evidence/A5/v1"
CAND = r"C:/git_work/cw-a5-t1798254669712/rust_ext/src/daemon/route_matrix.rs"
TARGET = r"C:/Users/wanpi/AppData/Local/Temp/cw_a5_v1_target"

fixed = open(CAND, encoding="utf-8").read()

HANDOFF_LINE = (
    '    ToolRoute { name: "task_handoff", module: "tools_task", '
    "target_backend: Backend::TaskRpc, rpc_method: \"task.handoff\", "
    'op_class: OpClass::ProtectedMutation, batch: "existing-task", status: "stable" },\n'
)


def inject_missing(s: str) -> str:
    assert HANDOFF_LINE in s, "task_handoff 行未找到"
    return s.replace(HANDOFF_LINE, "", 1)


def inject_duplicate(s: str) -> str:
    assert HANDOFF_LINE in s, "task_handoff 行未找到"
    return s.replace(HANDOFF_LINE, HANDOFF_LINE + HANDOFF_LINE, 1)


def inject_wrong_rpc(s: str) -> str:
    assert 'rpc_method: "task.handoff"' in s
    return s.replace('rpc_method: "task.handoff"', 'rpc_method: "task.handoff.wrong"', 1)


def inject_same_count_rename(s: str) -> str:
    assert 'name: "task_handoff"' in s
    return s.replace('name: "task_handoff"', 'name: "task_handoff2"', 1)


INJECTIONS = [
    ("inject-A-missing", inject_missing),
    ("inject-B-duplicate", inject_duplicate),
    ("inject-C-wrong-rpc", inject_wrong_rpc),
    ("inject-D-same-count-renamed", inject_same_count_rename),
]


def run_test(log_path: str) -> int:
    env = dict(os.environ, CARGO_TARGET_DIR=TARGET)
    # tokenslim 是 npm .CMD 包装器，CreateProcess 不解析 PATHEXT，必须用 which 解析绝对路径
    tokenslim = shutil.which("tokenslim")
    assert tokenslim, "tokenslim 不在 PATH"
    p = subprocess.run(
        [tokenslim, "run", "cargo", "test", "--locked",
         "--manifest-path", "rust_ext/Cargo.toml", "--lib", "route_matrix"],
        cwd=SCRATCH, env=env, capture_output=True, text=True,
    )
    with open(log_path, "w", encoding="utf-8") as f:
        f.write(p.stdout)
        if p.stderr:
            f.write("\n-- stderr --\n" + p.stderr)
    return p.returncode


def write_rs(content: str) -> None:
    with open(RS, "w", encoding="utf-8", newline="") as f:
        f.write(content)


results = {}
try:
    for name, mut in INJECTIONS:
        write_rs(mut(fixed))
        log_path = os.path.join(EV, f"{name}-cargo-test.log")
        rc = run_test(log_path)
        results[name] = {"rc": rc, "log": log_path}
        print(f"{name}: rc={rc}", flush=True)
finally:
    write_rs(fixed)
    print("scratch restored to fixed version", flush=True)

print(json.dumps(results, ensure_ascii=False, indent=2))
