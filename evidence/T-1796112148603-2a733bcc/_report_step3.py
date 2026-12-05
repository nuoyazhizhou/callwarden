"""提交 step#3 report（executor-c-step3）——主理人裁定：全披露绕行。

changes 数组只列 step 白名单内文件（conftest.py 不列，门禁保持原样）；
conftest.py 白名单遗漏在 result 与 failure-ledger.md step#3 段双处显式登记。
"""
import sys

sys.path.insert(0, r"C:\git_work\callwarden")

from callwarden.server.daemon_client import route_task_write  # noqa: E402

TASK_ID = "T-1796112148603-2a733bcc"
STEP_ID = "S-1796113193005-cd7b46e8"
LEASE_TOKEN = "094f438ef5b21a040d8e6af671ed0df3fe86e38dc8c06ddfe745efcd39037127"

RESULT = (
    "step#3 C+D+E 类处置完成：7 文件逐项实测（开工 HEAD d1b0816），"
    "修复 6 处（conftest 隔离 codegraph 库落点候选探测 + build_graph 后台单飞 "
    "dry_run 轮询 120s fail-loud；autostart F-4 回归锁对齐 84625be WMI 直启新接线"
    "+旧 shell 包装反回归；p2h _check_bash_script_syntax 补 PermissionError 走既有"
    "「WSL 不可用」显式 skip 语义；rust_cli_diff fail-closed 断言对齐权威信封族 "
    "E_HTTP_MANIFEST_MISSING/E_HTTP_DAEMON_UNAVAILABLE），豁免 0（exemptions 集合"
    "仍 7 行，AC-2 collect-only 复核相等），实测已绿登记 3（t2 3 passed / "
    "http_governance_error_cutover 115 passed / workspace_write_rpc_http 18 passed）；"
    "生产代码零改动。合并复跑七文件清单具名 FAILED=0"
    "（evidence/step3-combined-rerun.txt）。commit 12192f7 + 6736396。"
    "对派工预判两处实测差异如实登记于 ledger：①autostart schtasks 沙箱假阳性"
    "未复现（本轮沙箱内 57 passed），实测红项根因是 F-4 回归锁未同步直启策略，"
    "按以实测为准纪律走修复而非豁免；②p2h 2F 走脚手架修复而非新增 baseline_exempt"
    "（测试自身已有显式 skip 设计，补异常捕获族即与其设计一致）。"
    "【全披露】tests/convergence/conftest.py 为 step#3 规划白名单遗漏（共享 "
    "fixture 是 t1/t2 唯一合理落点但建单未列入；产品无 step-amend 机制，"
    "task_steps.target_file 创建后不可修订，contract-revise 不触 step 白名单）。"
    "经主理人裁定按全披露绕行入库（12192f7 含该修复），report changes 数组按"
    "门禁现状只列白名单内文件；全披露登记见 failure-ledger.md step#3 段"
    "（commit 6736396），交 reviewer 复评对照处置。"
)

# 主理人裁定：changes 只列 step 白名单内文件（conftest.py 不列，门禁保持原样）。
# 实际改动完整集 = 本列表 + tests/convergence/conftest.py（全披露见 result 与 ledger）。
CHANGES = [
    {"file_path": "tests/test_daemon_autostart_windows.py"},
    {"file_path": "tests/test_p2h_enterprise_real_workspaces.py"},
    {"file_path": "tests/test_rust_cli_diff.py"},
    {"file_path": ".design/pytest-baseline-reconciliation/failure-ledger.md"},
    {"file_path": ".design/pytest-baseline-reconciliation/exemptions.md"},
]

result = route_task_write("task.report", {
    "task_id": TASK_ID,
    "step_id": STEP_ID,
    "result": RESULT,
    "evidence_path": ".design/pytest-baseline-reconciliation/evidence/step3-combined-rerun.txt",
    "evidence_hash": "e26e2529e4ac95e7c5c9042015844742fa9ab0aba1f389ab8df641de379a9e9a",
    "changes": CHANGES,
    "identity": {
        "agent_id": "executor-c-step3",
        "session_id": "sess-executor-c-step3-pytest-baseline",
        "model_id": "claude",
        "role": "executor",
        "agent_instance_id": "executor-c-step3",
    },
    "lease_token": LEASE_TOKEN,
    "fencing_counter": 5,
}, fallback_func=lambda: (_ for _ in ()).throw(RuntimeError("no fallback: fail-closed")))
print("report result:", result)
