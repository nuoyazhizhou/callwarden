"""T-1796049599272-3ba58568 step#3：HOTFIX 部署停 daemon 止血的静态/解析级验收。

任务卡约束：验收期间不得真实执行部署、不得真停 daemon——本文件与仓库既有
脚本静态断言先例（test_refresh_shared_runtime_task_id.py、
test_daemon_autostart_windows.py 的 F-4 接线段）同一形态：只读脚本文本做
结构/正则断言，绝不 invoke 脚本、不触碰 daemon 与 registry。

覆盖（Executor 自列 5 重点 + 任务卡 E1-E6）：
F1 E1 路径——shutdown 被拒回退 Stop-Process（detail=shutdown_rejected，
   mechanism=stop_process/force，保留 10s→Force 分级）；
F2 E2 路径——shutdown 受理后 pid 存活超时回退（shutdown_accepted_then_fallback）、
   受理且退出确认 → mechanism=shutdown_rpc；
F3 E3/预检——健康判定=Endpoint 探活+pid 归属（僵尸不要求授权）；
   健康 daemon+无 -MaintenanceWindow → MAINTENANCE_WINDOW_REQUIRED 且预检
   先于构建、拒绝时 evidence 落 authorized=false；窗口缺 reason 最早期 throw；
F4 E5/E6——maintenance.json 写失败 E5_MAINTENANCE_NOTICE_FAILED fail-closed
   中止；finally 标记 ended_at 后删除（删除失败保留标记版）且不吞原始错误；
F5 设计不变量——Atomic-Json 本体未被加 -ErrorAction Stop（主 evidence 路径
   finally 不新增 throw）；Write-MaintenanceNotice 同目录 tmp+rename 原子写；
   Test-DaemonEndpointAlive 的 pid 归属防错杀语义；不改 Get-AllDaemons 全量
   枚举语义、不改 Ensure-DaemonSingleInstance reuse/start 判定；不经
   `cw daemon stop`（其 CLI 内置 taskkill /F 回退会抢脚本层分级语义）；
   回滚路径（E4）与主路径同走 Stop-Owned 优雅停止。
"""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts" / "refresh_shared_runtime.ps1"
SOURCE = SCRIPT.read_text(encoding="utf-8")


def function_block(name: str, source: str = SOURCE) -> str:
    """按花括号计数提取 PowerShell 函数体（本脚本无未配对花括号的 here-string）。"""
    match = re.search(rf"^function {re.escape(name)}[^{{]*{{", source, re.M)
    assert match, f"function {name} not found in script"
    start = match.end() - 1
    depth = 0
    for i in range(start, len(source)):
        if source[i] == "{":
            depth += 1
        elif source[i] == "}":
            depth -= 1
            if depth == 0:
                return source[start : i + 1]
    raise AssertionError(f"unbalanced braces scanning function {name}")


def last_finally_block(source: str = SOURCE) -> str:
    """主流程唯一 finally 块（braces 计数）。"""
    idx = source.rfind("finally {")
    assert idx >= 0, "main finally block not found"
    start = idx + len("finally ")  # at '{'
    depth = 0
    for i in range(start, len(source)):
        if source[i] == "{":
            depth += 1
        elif source[i] == "}":
            depth -= 1
            if depth == 0:
                return source[start : i + 1]
    raise AssertionError("unbalanced braces scanning finally")


STOP_OWNED = function_block("Stop-Owned")
ENDPOINT_ALIVE = function_block("Test-DaemonEndpointAlive")
SHUTDOWN_RPC = function_block("Invoke-DaemonShutdownRpc")
NOTICE = function_block("Write-MaintenanceNotice")
ATOMIC = function_block("Atomic-Json")
ALL_DAEMONS = function_block("Get-AllDaemons")
SINGLE_INSTANCE = function_block("Ensure-DaemonSingleInstance")
FINALLY = last_finally_block()


# ----------------------------------------------------------------------
# F1（E1）：shutdown 被拒 → 回退 Stop-Process，保留 10s→Force 分级
# ----------------------------------------------------------------------

def test_e1_shutdown_rejection_falls_back_with_recorded_detail() -> None:
    assert 'detail = "shutdown_rejected: $($rpc.detail)"' in STOP_OWNED
    # 回退决策必须发生在脚本层（else 分支后落到既有 Stop-Process 路径）
    reject_idx = STOP_OWNED.index("shutdown_rejected")
    fallback_idx = STOP_OWNED.index("Stop-Process -Id $Item.pid -ErrorAction Stop")
    assert fallback_idx > reject_idx, "回退 Stop-Process 必须在拒绝分支之后"
    # 既有分级语义保留：10s 等待后 -Force
    assert "Wait-Process -Id $Item.pid -Timeout 10" in STOP_OWNED
    assert "Stop-Process -Id $Item.pid -Force" in STOP_OWNED
    assert '$mechanism = "stop_process"' in STOP_OWNED
    assert '$mechanism = "force"' in STOP_OWNED


# ----------------------------------------------------------------------
# F2（E2）：shutdown 受理 → 等待退出；超时回退并记录
# ----------------------------------------------------------------------

def test_e2_shutdown_accepted_wait_then_timeout_fallback() -> None:
    assert "Wait-Process -Id $Item.pid -Timeout 20" in STOP_OWNED, (
        "E2：受理后必须等待 drain+退出（20s 覆盖 CW_HTTP_DRAIN_TIMEOUT_SECS 默认 10s+余量）"
    )
    accept_idx = STOP_OWNED.index("daemon.shutdown 已受理")
    wait_idx = STOP_OWNED.index("Wait-Process -Id $Item.pid -Timeout 20")
    exit_check_idx = STOP_OWNED.index(
        "if (-not (Get-Process -Id $Item.pid -ErrorAction SilentlyContinue))")
    assert 0 < accept_idx < wait_idx < exit_check_idx, "受理→等待→退出确认的次序"
    assert 'mechanism = "shutdown_rpc"' in STOP_OWNED, "退出确认后 mechanism=shutdown_rpc"
    assert "shutdown_accepted_then_fallback" in STOP_OWNED, (
        "E2 超时回退必须记录 shutdown_accepted_then_fallback"
    )
    # 退出确认先于 shutdown_rpc 台账登记
    rpc_log_idx = STOP_OWNED.index('mechanism = "shutdown_rpc"')
    assert exit_check_idx < rpc_log_idx


# ----------------------------------------------------------------------
# F3（E3/预检）：僵尸不要求授权；健康 daemon 未授权 → fail-closed 非零退出
# ----------------------------------------------------------------------

def test_e3_precheck_healthy_means_endpoint_alive_not_mere_process() -> None:
    # 健康判定复用探活+pid 归属，不是"进程存在"
    assert (
        "$healthyDaemons = @(Get-AllDaemons | Where-Object { Test-DaemonEndpointAlive $_ })"
        in SOURCE
    )
    # 探活函数：ping 不通 / 异常 / pid 不归属 一律 $false（僵尸→非候选）
    assert "if (-not $probe.ok) { return $false }" in ENDPOINT_ALIVE
    assert "} catch { return $false }" in ENDPOINT_ALIVE
    assert "([int]$probeJson.pid -eq [int]$Item.pid)" in ENDPOINT_ALIVE


def test_e3_unauthorized_with_healthy_daemon_fails_closed_before_build() -> None:
    required_idx = SOURCE.index("MAINTENANCE_WINDOW_REQUIRED")
    build_idx = SOURCE.index('cargoArgs = @("build"')
    assert required_idx < build_idx, "授权预检必须先于任何构建"
    # 拒绝信息明确指引授权方式且声明零动作
    throw_text = SOURCE[required_idx - 400 : required_idx + 400]
    assert "MaintenanceReason" in throw_text
    assert "未构建、未替换、未停止任何进程" in throw_text
    # 拒绝前 evidence 已落 maintenance 记录（authorized=false 可审计）
    maintenance_idx = SOURCE.index("$result.maintenance = [ordered]@{")
    assert maintenance_idx < required_idx
    assert "authorized = [bool]$MaintenanceWindow" in SOURCE[maintenance_idx:required_idx]


def test_maintenance_window_requires_reason_earliest_guard() -> None:
    # 设计决策②：窗口必须搭配原因，且位于 try 之前（最早期 fail-closed）
    guard_idx = SOURCE.index(
        "if ($MaintenanceWindow -and [string]::IsNullOrWhiteSpace($MaintenanceReason))")
    try_idx = SOURCE.index("\ntry {")
    assert guard_idx < try_idx, "缺 reason 的拒绝必须发生在任何部署动作之前"
    assert "授权需可追溯" in SOURCE[guard_idx : guard_idx + 200]


# ----------------------------------------------------------------------
# F4（E5/E6）：maintenance.json 原子写 fail-closed + finally 收口
# ----------------------------------------------------------------------

def test_e5_notice_write_failure_fails_closed() -> None:
    assert SOURCE.count("E5_MAINTENANCE_NOTICE_FAILED") >= 2, (
        "E5 必须覆盖写失败与校验失败两条 fail-closed 出口"
    )
    assert 'Set-Content -LiteralPath $tmp -Encoding utf8 -ErrorAction Stop' in NOTICE
    assert "Move-Item -LiteralPath $tmp -Destination $path -Force -ErrorAction Stop" in NOTICE
    # 临时文件与目标同目录（rename 原子性前提）
    assert '$tmp = "$path.$([guid]::NewGuid().ToString(\'N\')).tmp"' in NOTICE
    # 写后回读校验 task_id
    assert "ConvertFrom-Json" in NOTICE
    assert "$verify.task_id -ne $NoticeTaskId" in NOTICE
    # catch 清理临时文件，不留半写残留
    assert "Remove-Item -LiteralPath $tmp -ErrorAction SilentlyContinue" in NOTICE


def test_e5_notice_written_before_any_stop_or_build() -> None:
    notice_call_idx = SOURCE.index("Write-MaintenanceNotice -NoticeTaskId $TaskId")
    build_idx = SOURCE.index('cargoArgs = @("build"')
    try_idx = SOURCE.index("\ntry {")
    assert notice_call_idx < build_idx, "通告写入必须先于构建"
    # 主流程首个运行时停止调用点（try 之后；try 前的命中是函数定义体文本）
    first_stop_owned_call_idx = SOURCE.index("Stop-Owned $_", try_idx)
    assert notice_call_idx < first_stop_owned_call_idx, "通告写入必须先于任何进程停止"


def test_e6_finally_marks_ended_at_then_deletes_without_masking() -> None:
    # 主流程 finally：脚本最后一个 finally，且为唯一携带 evidence/通告收口标记者
    # （各 helper 函数（Ping/Digest/Invoke-DaemonShutdownRpc 等）自带 finally，
    # 不做全局计数——主流程收口以下列标记为准）
    assert "$result.maintenance.ended_at" in FINALLY
    assert "Atomic-Json $evidencePath $result" in FINALLY
    # 文件侧：标记 ended_at → 删除；删除失败保留标记版（卡片允许二选一）
    assert "Add-Member -NotePropertyName ended_at" in FINALLY
    mark_idx = FINALLY.index("Add-Member -NotePropertyName ended_at")
    remove_idx = FINALLY.index("Remove-Item -LiteralPath $noticePath -Force -ErrorAction Stop")
    assert mark_idx < remove_idx, "先标记 ended_at 再删除"
    # 收口 catch 只警告不抛——不吞原始结果
    cleanup_catch = FINALLY[remove_idx:]
    assert "维护通告收口异常" in cleanup_catch
    assert "throw" not in cleanup_catch
    # E6 依据旗标
    assert "$script:MaintenanceNoticeWritten" in SOURCE
    assert "$script:MaintenanceNoticeWritten = $false" in SOURCE


# ----------------------------------------------------------------------
# F5：设计不变量（本体不变 / 原子写 / 防错杀 / 排除项 / E4 / 设计决策①）
# ----------------------------------------------------------------------

def test_atomic_json_body_unchanged_no_erroraction_stop() -> None:
    # 主 evidence 写入路径：finally 中不得新增 throw 面；本体保持无 -ErrorAction Stop
    assert "ErrorAction Stop" not in ATOMIC
    assert 'Move-Item -LiteralPath $tmp -Destination $Path -Force' in ATOMIC
    assert '$tmp = "$Path.$([guid]::NewGuid().ToString(\'N\')).tmp"' in ATOMIC


def test_endpoint_pid_ownership_guard_prevents_wrong_kill() -> None:
    # Stop-Owned 仅对 daemon 且 Endpoint 探活归属本条目时走优雅停
    assert 'if ($Item.kind -eq "daemon" -and (Test-DaemonEndpointAlive $Item))' in STOP_OWNED
    # 归属不匹配/ping 失败/异常 → false → 不走优雅停（冗余 B 在位、健康 A 不被错杀）
    assert "return $false" in ENDPOINT_ALIVE


def test_no_cw_daemon_stop_invocation_design_decision_1() -> None:
    # 设计决策①：不经 cw daemon stop（其 CLI 在 shutdown 被拒时内部 taskkill /F）。
    # 剥离注释行后断言（实现说明注释中会提到 "cw daemon stop" 字样）
    code_only = "\n".join(
        line for line in SOURCE.splitlines() if not line.strip().startswith("#"))
    assert "daemon stop" not in code_only, "脚本代码不得调用 cw daemon stop（内置硬停回退）"
    assert '"daemon.shutdown", {}' in SHUTDOWN_RPC, "优雅停必须直发 daemon.shutdown RPC"
    # env 护栏：endpoint/bin/PYTHONPATH 保存恢复
    for var in ("CW_DAEMON_ENDPOINT", "CW_DAEMON_BIN", "PYTHONPATH"):
        assert var in SHUTDOWN_RPC


def test_get_all_daemons_enumeration_semantics_unchanged() -> None:
    # 排除项：全量枚举语义不动（仍按 Name 过滤、不按 repo 路径过滤）
    assert '-Filter "Name=\'cw-daemon.exe\'"' in ALL_DAEMONS
    assert "repoPattern" not in ALL_DAEMONS and "runtimePattern" not in ALL_DAEMONS


def test_single_instance_reuse_start_decision_unchanged() -> None:
    # 排除项：reuse/start 判定不动（探针复用 + 冗余清理 + Start-DaemonDetached 启动）
    assert '$probe.ok' in SINGLE_INSTANCE
    assert '$reusePid = $candidatePid' in SINGLE_INSTANCE
    assert "Where-Object { $_.pid -ne $reusePid }" in SINGLE_INSTANCE
    assert "return Start-DaemonDetached" in SINGLE_INSTANCE


def test_e4_rollback_paths_route_through_graceful_stop_owned() -> None:
    # 回滚两分支都经 Get-AllDaemons | Stop-Owned（优雅停止自动继承）
    rollback_markers = list(re.finditer(r"@\(?Get-AllDaemons\)? \| ForEach-Object \{ Stop-Owned \$_ \}", SOURCE))
    assert len(rollback_markers) >= 2, "主路径 + 回滚路径至少两处 Get-AllDaemons|Stop-Owned"


def test_maintenance_notice_schema_and_payload() -> None:
    assert 'schema = "cw.runtime_maintenance.v1"' in NOTICE
    for field in ("task_id", "reason", "started_at", "planned_action"):
        assert field in NOTICE
    # 通告路径固定在 ~/.callwarden/runtime/maintenance.json（RuntimeRoot）
    assert 'Join-Path $RuntimeRoot "maintenance.json"' in NOTICE
