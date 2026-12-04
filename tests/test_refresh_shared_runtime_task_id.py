"""P0-J-D targeted guard for refresh_shared_runtime TaskId grammar.

This test intentionally reads the entrypoint rather than invoking it: a valid
TaskId would proceed into a real runtime refresh. It proves the source gate that
runs before any build, daemon stop, runtime replacement or database access.
"""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts" / "refresh_shared_runtime.ps1"
# stale 依据（A 类：测试侧期望陈旧）：
# 生产脚本 scripts/refresh_shared_runtime.ps1:30 的 TaskId fail-closed 门禁已收紧为
#   if ($TaskId -notmatch '^T-[0-9]+-[0-9a-z-]+$')
# 只接受真实部署任务 ID（T-<毫秒时间戳>-<小写 hex/短横线>），不再接受
# T-P0J-XXX 这类不透明治理/占位 ID。原 EXPECTED 仍接受 opaque 形式，故同步收紧。
EXPECTED = r"^T-[0-9]+-[0-9a-z-]+$"


def source_gate_pattern() -> str:
    source = SCRIPT.read_text(encoding="utf-8")
    match = re.search(r"\$TaskId\s+-notmatch\s+'([^']+)'", source)
    assert match, "refresh script must contain an explicit TaskId fail-closed gate"
    return match.group(1)


def test_refresh_runtime_accepts_real_deployment_task_ids() -> None:
    pattern = source_gate_pattern()
    assert pattern == EXPECTED
    gate = re.compile(pattern)
    for value in (
        "T-1786346158666-e9316534",
        "T-1787402257549-67ba81e6",
        "T-1787203926824-9f873bfc-sub-1",
    ):
        assert gate.fullmatch(value), value


def test_refresh_runtime_rejects_unsafe_or_non_task_inputs() -> None:
    gate = re.compile(source_gate_pattern())
    for value in (
        "", "T", "T-", "T-P0J", "T--P0J", "T-P0J-ROLE WORKER",
        "T-P0J/ROLE", "T-P0J\\ROLE", "T-P0J;Stop-Process", "--TaskId",
        "T-../../callwarden", "T-P0J-ROLE_", "T-P0J-ROLE.$",
        "T-P0J-ROLE-WORKER-IDENTITY", "T-P0J-D-DEPLOYMENT-GOVERNANCE",
        "T-1786346158666-E9316534",
    ):
        assert not gate.fullmatch(value), value


def test_refresh_runtime_single_param_defaults() -> None:
    """CG-D1J：只注入 -TaskId 即可完整部署（维护窗口与冒烟默认开启）。

    调用方不应再被迫补传 -MaintenanceWindow -MaintenanceReason -RunSmokeTests；
    脏工作树豁免必须仍默认关闭（安全门禁不随单参数化降级）。
    """
    source = SCRIPT.read_text(encoding="utf-8")
    assert re.search(r"\[switch\]\$RunSmokeTests\s*=\s*\$true", source), (
        "RunSmokeTests 应默认开启"
    )
    assert re.search(r"\[switch\]\$MaintenanceWindow\s*=\s*\$true", source), (
        "MaintenanceWindow 应默认授权"
    )
    assert "[switch]$AllowDirtyWorkTree = $true" not in source, (
        "AllowDirtyWorkTree 必须保持默认关闭"
    )
    assert "单参数部署授权" in source, "维护原因应可自动生成"
    assert "必须搭配 -MaintenanceReason" not in source, (
        "缺少 -MaintenanceReason 不应再直接 throw"
    )


def test_refresh_runtime_only_taskid_is_mandatory() -> None:
    """CG-D1J：参数表中唯一 Mandatory 的必须是 TaskId。"""
    source = SCRIPT.read_text(encoding="utf-8")
    assert source.count("[Parameter(Mandatory = $true)]") == 1
    assert re.search(
        r"\[Parameter\(Mandatory\s*=\s*\$true\)\]\s*\n\s*\[string\]\$TaskId",
        source,
    ), "Mandatory 标注必须紧邻 TaskId"


if __name__ == "__main__":
    test_refresh_runtime_accepts_real_deployment_task_ids()
    test_refresh_runtime_rejects_unsafe_or_non_task_inputs()
    test_refresh_runtime_single_param_defaults()
    test_refresh_runtime_only_taskid_is_mandatory()
    print("P0JD_TASK_ID_GATE_TESTS_OK")
