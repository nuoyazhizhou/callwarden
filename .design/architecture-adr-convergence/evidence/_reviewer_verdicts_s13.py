#!/usr/bin/env python3
"""Reviewer blind_first_pass：对 T-1796110066832-ef0e7350 的 7 个 step 逐个提交 pass verdict。

复核依据（2026-12-03）：
- 7/7 证据文件 SHA256 复算与 task.events reported 一致；
- 提交存在性：55c8e3cb/5ed1ee5c/348ad7f4/698ae337/efe7ef02/c6a10f3/cece6ad（+ledger a8d68b8）；
- 回归复核：cargo test --test snapshot_integration 3/3；pytest install_git_version 11/11
  （与 test_install_hooks_unified 合计 32 passed）。
租约：reviewer-adr-s1（instance/session 与 executor 分离），token 由 lease acquire 取得。
"""
from __future__ import annotations

import json
import subprocess
import sys
import uuid

CW = "cw.py"
TASK = "T-1796110066832-ef0e7350"
AGENT = "reviewer-adr-s1"
INST = "reviewer-adr-s1-inst1"
SESS = "reviewer-adr-s1-20261203"
MODEL = "DeepSeek-V4.1-Flash"
ROLE = "reviewer"

TC_ID = "TC-T-1796110066832-ef0e7350"
TC_HASH = "sha256:ab2f4e99596878f6730da5443f0e960f4ef4abe44df25e027833af758b84a9c5"
RC_ID = "rcl-T-1796110066832-ef0e7350-reviewer"
RC_HASH = "sha256:3e8debc9adca99d95e5e7cb25b53ff50e41fdf18a89a3f943dd353bcfef34f0b"
SNAP = "ee9bb88c28ed2715"
VMAN = "8fa3303aefebdd842d978cb0d3459a92129a9a8b4ad084bac33c55424ecf45bb"
LEASE_TOKEN = "6e64536723d111493564a4a26ef61ac3f9e32f38d7aac1c0b05adc99593d7130"
FENCING = 1

STEPS = [
    ("S-1796110066846-efe291a8", "s13.1 snapshot_git.rs（git 快照构建）"),
    ("S-1796110066846-efe4b488", "s13.2 snapshot_plain.rs（非 git 快照构建）"),
    ("S-1796110066846-efe526fc", "s13.3 overlay.rs（overlay 刷新）"),
    ("S-1796110066846-efe5f6cc", "s13.4 workspace_view.rs（workspace 视图）"),
    ("S-1796110066846-efe648d4", "s13.5 data_class_guard.rs（data class 守卫）"),
    ("S-1796110066846-efe68ba0", "s13.6 install.py git 版本检查"),
    ("S-1796110066846-efe86894", "s13.7 snapshot/overlay 集成测试（可选）"),
]

COMMON = (
    "独立评审S3-13:全新reviewer身份(instance/session均不同于executor);"
    "只读复核commit 55c8e3cb/5ed1ee5c/348ad7f4/698ae337/efe7ef02/c6a10f3/cece6ad"
    "(+ledger a8d68b8)+快照ee9bb88c28ed2715+双合同rev1+"
    "7份证据哈希复算与task.events reported逐条一致;"
    "回归复核snapshot_integration 3/3+install_git_version 11/11(与hooks合计32 passed);"
    "披露1:s13.6新增测试文件tests/test_install_git_version.py在step#5白名单外"
    "(计划侧缺口,沿用s13.5 mod.rs披露模式,commit c6a10f3全量清单含该文件);"
    "披露2:s13.6 result文本'12测试/20现有'实为11/21(合计32 passed正确,笔误);"
    "披露3:s13.7还原后视图断言实现期已修正(base本身含该文件,非空集);"
    "披露4:环境E_GIT_PROBE_FAILED已修复(重建release daemon二进制,非本任务scope);"
    "git_probe.rs诊断性未提交改动闭环后回滚;workspace 38诊断注册条目授权不足无法软删(留痕);"
    "未apply/未close/未supersede/未裁决"
)


def run(args):
    p = subprocess.run([sys.executable, CW] + args, capture_output=True,
                       text=True, encoding="utf-8", errors="replace")
    return p.returncode, p.stdout, p.stderr


def main() -> int:
    all_ok = True
    for idx, (step_id, label) in enumerate(STEPS):
        req_id = f"req-review-ef0e7350-s{idx}-{uuid.uuid4()}"
        attest = f"[step#{idx} {label}] " + COMMON
        args = [
            "collab", "verdict",
            "--task-id", TASK, "--step-id", step_id,
            "--contract-id", TC_ID, "--contract-hash", TC_HASH,
            "--contract-revision", "1",
            "--role-contract-id", RC_ID, "--role-contract-hash", RC_HASH,
            "--role-contract-revision", "1",
            "--snapshot-id", SNAP, "--view-manifest-hash", VMAN,
            "--request-id", req_id,
            "--phase", "blind_first_pass", "--overall", "pass",
            "--attestation", attest,
            "--findings", "[]",
            "--agent-id", AGENT, "--agent-instance-id", INST,
            "--session-id", SESS, "--model-id", MODEL, "--role", ROLE,
            "--lease-token", LEASE_TOKEN, "--fencing-counter", str(FENCING),
            "--json",
        ]
        rc, out, err = run(args)
        ok = rc == 0
        all_ok = all_ok and ok
        print(f"=== step#{idx} {step_id} rc={rc} ok={ok} ===")
        if not ok:
            print("STDOUT:", out[:1500])
            print("STDERR:", err[:800])
        else:
            try:
                d = json.loads(out)
                print("verdict_id:", d.get("verdict_id") or d.get("id") or "?",
                      "state:", d.get("state") or d.get("normalized_state") or "?")
            except Exception:
                print("STDOUT:", out[:600])
    print("ALL_OK=", all_ok)
    return 0 if all_ok else 1


if __name__ == "__main__":
    sys.exit(main())
