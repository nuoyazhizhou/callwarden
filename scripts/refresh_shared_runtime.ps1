#!/usr/bin/env pwsh

[CmdletBinding()]
param(
    # The task engine invokes this script automatically only for the
    # CallWarden self-bootstrap workspace (or an explicit deployment contract).
    # Ordinary projects should not call the deployment path implicitly.
    [Parameter(Mandatory = $true)]
    [string]$TaskId,
    [ValidateSet("debug", "release")]
    [string]$Configuration = "release",
    [switch]$RestartMcp,
    # CG-D1J（T-1796427841661-a6de1c54）：单参数调用——调用方只注入 -TaskId 即可
    # 完成构建/切换/冒烟；`-RunSmokeTests:$false` 可显式关闭。
    [switch]$RunSmokeTests = $true,
    [switch]$NoPersistDaemonPath,
    # 维护窗口：默认授权（TaskId 即调用凭证，避免每次补传 3 个参数）。本机共享单
    # daemon，部署仍会中断在途 RPC/lease；保留 `-MaintenanceWindow:$false` 显式关闭，
    # 原因为空时自动生成含 TaskId 的可追溯原因（见下方校验段）。
    [switch]$MaintenanceWindow = $true,
    [string]$MaintenanceReason = "",
    # CG-R1-S（T-1796396388483-6353f1f0）：脏工作树显式豁免。默认 fail-closed——
    # 脚本从 $RepoRoot 工作树构建，evidence 只记 git_head，未提交改动会被编进生产
    # （事故：T-1796393867020-50704040 把 ADR-S3 在途切库改动带上生产后回滚）。
    [switch]$AllowDirtyWorkTree,
    [string]$DirtyWorkTreeReason = "",
    [string]$TargetDir = "",
    [int]$KeepVersions = 3
)

Set-StrictMode -Version Latest
# PS 5.1 兼容（T-1787203926824-9f873bfc-sub-1 部署修复）：EAP=Stop 下
# `@(& native 2>&1)` 会把原生 stderr 首行（cargo "Compiling ..."、cw.exe 的
# Python traceback 等）转为终止错误，导致脚本在构建/验证阶段莫名中止。
# 脚本全部关键路径已显式检查 $LASTEXITCODE 并 throw，故改用 Continue 不削弱安全
# 性；真正的异常（throw/终止性错误）仍会进入 catch 触发回滚。
$ErrorActionPreference = "Continue"

if ($TaskId -notmatch '^T-[0-9]+-[0-9a-z-]+$') {
    throw "TaskId 必须是实际任务 ID，例如 T-1786346158666-e9316534；禁止使用占位符"
}

# CG-D1J：单参数调用时自动生成可追溯原因（原实现要求显式
# -MaintenanceWindow -MaintenanceReason，是单参数调用的主要摩擦点）。
if ($MaintenanceWindow -and [string]::IsNullOrWhiteSpace($MaintenanceReason)) {
    $MaintenanceReason = "TaskId $TaskId 单参数部署授权（脚本默认维护窗口，CG-D1J）"
}

# CG-R1-S：豁免脏工作树同样必须可追溯，否则等于给「把未提交改动编进生产」开永久后门。
if ($AllowDirtyWorkTree -and [string]::IsNullOrWhiteSpace($DirtyWorkTreeReason)) {
    throw "-AllowDirtyWorkTree 必须搭配 -DirtyWorkTreeReason '<原因>'（豁免需可追溯）"
}
$maintenanceStartedAt = [DateTime]::UtcNow.ToString("o")

# home 根解析单一入口（CG-D1O）：CALLWARDEN_HOME（trim 后非空）> USERPROFILE > HOME。
# 隔离 harness 只设 CALLWARDEN_HOME 时必须使用隔离根，禁止读写生产目录。
function Get-CallwardenHomeRoot {
    foreach ($name in @("CALLWARDEN_HOME", "USERPROFILE", "HOME")) {
        $value = [Environment]::GetEnvironmentVariable($name)
        if (-not [string]::IsNullOrWhiteSpace($value)) { return $value.Trim() }
    }
    return $null
}

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$RustManifest = Join-Path $RepoRoot "rust_ext\Cargo.toml"
$PythonExe = "C:\Python314\python.exe"
$CallwardenHomeRoot = Get-CallwardenHomeRoot
if ([string]::IsNullOrWhiteSpace($CallwardenHomeRoot)) {
    throw "无法确定用户主目录：CALLWARDEN_HOME/USERPROFILE/HOME 均缺失，拒绝以相对路径推导 runtime 根"
}
$RuntimeRoot = Join-Path $CallwardenHomeRoot ".callwarden\runtime"
$VersionRoot = Join-Path $RuntimeRoot "versions"
$CurrentRoot = Join-Path $RuntimeRoot "current"
$EvidenceRoot = Join-Path $RuntimeRoot "evidence"
# 修复（2026-12-01 真实部署实证）：daemon 的 cwd 必须落在跨部署稳定的目录。
# 原实现传 $RepoRoot——若在临时干净部署树里构建（避开 canonical 在途改动），
# 守护进程会持有该临时目录作为 cwd；目录一旦清理，daemon 就挂着一个已失效的
# cwd（本次实证：worktree remove 时因 daemon 占用 cwd 而无法删除目录）。
# 固定到 ~/.callwarden：不被部署替换、不被版本清理，长期稳定。
$DaemonCwd = Join-Path $CallwardenHomeRoot ".callwarden"
if (-not (Test-Path -LiteralPath $DaemonCwd)) { $DaemonCwd = $RepoRoot }
if ([string]::IsNullOrWhiteSpace($TargetDir)) {
    $TargetDir = Join-Path $RepoRoot "rust_ext\target\stage-refresh"
}
$TargetDir = [IO.Path]::GetFullPath($TargetDir)

function Info([string]$Message) { Write-Host "[runtime-refresh] $Message" -ForegroundColor Cyan }
function Digest([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $null }
    # Some supervisor-launched Windows PowerShell sessions do not auto-load
    # Microsoft.PowerShell.Utility, so Get-FileHash is unavailable exactly
    # when a controlled runtime switch needs its receipt.  Keep the cmdlet
    # fast path, but make the receipt independent of module autoloading.
    if (Get-Command Get-FileHash -ErrorAction SilentlyContinue) {
        return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    }
    $stream = [System.IO.File]::OpenRead($Path)
    $sha256 = [System.Security.Cryptography.SHA256]::Create()
    try {
        $hash = $sha256.ComputeHash($stream)
        return ([System.BitConverter]::ToString($hash) -replace '-', '').ToLowerInvariant()
    } finally {
        $sha256.Dispose()
        $stream.Dispose()
    }
}

# Resolve-DuplicateEnvKeys — 会话 env 若同时含仅大小写不同的键（Path/PATH、
# HTTP_PROXY/http_proxy …），Start-Process 把当前进程 env 复制进子进程时用
# 大小写敏感 Hashtable，抛 "已添加项。字典中的关键字:'Path' 所添加的关键字:'PATH'"
# 导致 daemon 启动失败（2026-09-25 F-014 部署实测命中）。保留首个、移除其余，
# 只动脚本进程级 env，不碰机器/用户级。
function Resolve-DuplicateEnvKeys {
    $seen = @{}
    foreach ($k in [Environment]::GetEnvironmentVariables().Keys) {
        $key = [string]$k
        $low = $key.ToLowerInvariant()
        if ($seen.ContainsKey($low)) {
            Remove-Item -LiteralPath "Env:$key" -ErrorAction SilentlyContinue
        } else {
            $seen[$low] = $true
        }
    }
}

# Set-MsvcBuildEnv — 等价 scripts/msvc-env.sh：在干净 PowerShell 会话下注入 MSVC 工具集
# + Windows SDK 的 LIB/INCLUDE/PATH，避免 cargo 链接期报 LNK1181: cannot open kernel32.lib。
# 此前 13:30 部署成功是继承了宿主 LIB；15:39 由干净会话发起时缺少 → cargo build 失败
# (T-1787203926824-9f873bfc)。自动探测 VS/SDK，不写死版本号；仅设置脚本进程内环境。
function Set-MsvcBuildEnv {
    $vsRoot = $null
    foreach ($base in @("C:\Program Files\Microsoft Visual Studio", "C:\Program Files (x86)\Microsoft Visual Studio")) {
        if (Test-Path -LiteralPath $base) { $vsRoot = $base; break }
    }
    if ($null -eq $vsRoot) { throw "未找到 Visual Studio 安装目录，无法注入 LIB" }
    $vsEd = $null
    foreach ($verDir in Get-ChildItem -LiteralPath $vsRoot -Directory -ErrorAction SilentlyContinue) {
        if ($verDir.Name -notmatch '^20\d\d$') { continue }
        foreach ($ed in Get-ChildItem -LiteralPath $verDir.FullName -Directory -ErrorAction SilentlyContinue) {
            if (Test-Path -LiteralPath (Join-Path $ed.FullName "VC\Auxiliary\Build")) { $vsEd = $ed.FullName; break }
        }
        if ($null -ne $vsEd) { break }
    }
    if ($null -eq $vsEd) { throw "未找到含 VC 工具集的 VS 版本目录" }
    $msvcVer = $null
    foreach ($d in Get-ChildItem -LiteralPath (Join-Path $vsEd "VC\Tools\MSVC") -Directory -ErrorAction SilentlyContinue) { $msvcVer = $d.Name }
    if ([string]::IsNullOrWhiteSpace($msvcVer)) { throw "未找到 VC/Tools/MSVC/<ver>" }
    $msvcTools = Join-Path $vsEd "VC\Tools\MSVC\$msvcVer"
    $msvcBin = Join-Path $msvcTools "bin\Hostx64\x64"
    $msvcLib = Join-Path $msvcTools "lib\x64"

    $sdkRoot = $null
    foreach ($base in @("C:\Program Files (x86)\Windows Kits\10\Lib", "C:\Program Files\Windows Kits\10\Lib")) {
        if (Test-Path -LiteralPath $base) { $sdkRoot = $base; break }
    }
    if ($null -eq $sdkRoot) { throw "未找到 Windows Kits/10/Lib" }
    $sdkVer = $null
    foreach ($d in Get-ChildItem -LiteralPath $sdkRoot -Directory -ErrorAction SilentlyContinue) { $sdkVer = $d.Name }
    if ([string]::IsNullOrWhiteSpace($sdkVer)) { throw "未找到 SDK 版本目录" }
    $sdkLib = Join-Path $sdkRoot $sdkVer

    $umLib = Join-Path $sdkLib "um\x64"
    $ucrtLib = Join-Path $sdkLib "ucrt\x64"
    $env:LIB = "$msvcLib;$umLib;$ucrtLib"
    $env:INCLUDE = "$(Join-Path $msvcTools 'include');$(Join-Path $sdkLib 'um');$(Join-Path $sdkLib 'ucrt');$(Join-Path $sdkLib 'shared')"
    if (-not ($env:PATH -split ';' -contains $msvcBin)) {
        $env:PATH = "$msvcBin;$($env:PATH)"
    }
    Info "MSVC build env injected: MSVC=$msvcTools SDK=$sdkLib"
}

# Replace-FileWithRetry — [IO.File]::Replace 的幂等封装（T-1787203926824-9f873bfc）。
#
# Windows 下目标文件被正在运行的进程（cw.py server MCP / compat_worker / daemon）
# 以 DLL/pyd 方式映射时，Replace/Delete 会抛共享冲突（"无法删除要被替换的文件"）。
# 构建阶段刻意不停止现有 MCP/daemon，因此部署阶段需要：
#   1. 有界重试（容忍瞬时句柄释放）；
#   2. 持续失败时给出可操作的错误信息（列出占用方，提示 -RestartMcp 或手动停止）。
# 失败后抛出异常；调用方（Deploy-CoreExtensions / Restore-CoreExtensions）按原
# 回滚语义处理。
function Replace-FileWithRetry([string]$Stage, [string]$Destination, [string]$Backup,
    [int]$Attempts = 5, [int]$DelayMs = 1000) {
    $lastError = $null
    for ($i = 1; $i -le $Attempts; $i++) {
        try {
            [IO.File]::Replace($Stage, $Destination, $Backup, $true)
            return
        } catch {
            $lastError = $_
            if ($i -lt $Attempts) {
                Start-Sleep -Milliseconds $DelayMs
            }
        }
    }
    $hint = ""
    try {
        $holders = @()
        foreach ($p in @(Owned-Processes)) {
            $holders += "$($p.kind)(PID $($p.pid))"
        }
        if ($holders.Count -gt 0) {
            $hint = " 检测到运行中的占用进程: $($holders -join ', ')。"
        }
    } catch { }
    throw "无法替换 $Destination：目标文件被正在运行的进程占用" +
        "（$($lastError.Exception.Message)）。$hint 请先停止占用进程后重试，" +
        "或在调用脚本时传入 -RestartMcp 由脚本停止 MCP 再部署。"
}

function Require-WindowsPython314 {
    if (-not (Test-Path -LiteralPath $PythonExe -PathType Leaf)) {
        throw "找不到 Windows 权威 Python 3.14: $PythonExe"
    }
    $identity = @(& $PythonExe -c "import sys; print(sys.executable); print(f'{sys.version_info.major}.{sys.version_info.minor}')" 2>&1)
    if ($LASTEXITCODE -ne 0 -or $identity.Count -lt 2 -or $identity[1].Trim() -ne "3.14") {
        throw "runtime refresh 必须使用 Python 3.14: $($identity -join '; ')"
    }
    return [pscustomobject]@{ executable = $identity[0].Trim(); version = $identity[1].Trim() }
}

function Inspect-PythonRuntimeDependency([string]$BinaryPath, [string]$Label) {
    $dumpbin = Get-Command dumpbin.exe -ErrorAction SilentlyContinue
    if ($null -eq $dumpbin) {
        throw "找不到 dumpbin.exe，无法核验 cw-daemon.exe 的 Python DLL 依赖；拒绝部署"
    }
    $output = @(& $dumpbin.Source /dependents $BinaryPath 2>&1)
    if ($LASTEXITCODE -ne 0) {
        throw "dumpbin /dependents 失败，exit=$LASTEXITCODE"
    }
    $joined = $output -join "`n"
    $pythonDlls = @([regex]::Matches($joined, '(?im)^\s*(python\d+\.dll)\s*$') |
        ForEach-Object { $_.Groups[1].Value.ToLowerInvariant() } | Select-Object -Unique)
    $unexpected = @($pythonDlls | Where-Object { $_ -ne "python314.dll" })
    if ($unexpected.Count -gt 0) {
        throw "$Label 链接了非 Python 3.14 runtime：$($unexpected -join ', ')；拒绝部署"
    }
    # cw-daemon 可以是纯 Rust/Python-free 二进制；此时没有 python*.dll 是合法的。
    # 只有直接导入 Python DLL 时才要求其精确为 python314.dll。
    $mode = if ($pythonDlls.Count -eq 0) { "python_free" } else { "python314_direct" }
    return [pscustomobject]@{ mode = $mode; dependencies = $pythonDlls; output = $joined }
}

function Resolve-CoreRuntimeTargets {
    # `cw.py` 在仓库根运行时可加载顶层 Pyd；已安装的 `cw.exe` 则从同一
    # Python 3.14 user site-packages 导入 package extension。两者都必须验证。
    $targets = @()
    $repoPyd = Join-Path $RepoRoot "callwarden_core.pyd"
    if (Test-Path -LiteralPath $repoPyd -PathType Leaf) {
        $targets += [pscustomobject]@{ kind = "repository_source"; path = [IO.Path]::GetFullPath($repoPyd) }
    }

    $tempDir = [IO.Path]::GetTempPath()
    Push-Location $tempDir
    try {
        $probe = @(& $PythonExe -c "import importlib; print(importlib.import_module('callwarden_core.callwarden_core').__file__)" 2>&1)
        $probeCode = $LASTEXITCODE
    } finally {
        Pop-Location
    }
    if ($probeCode -ne 0 -or $probe.Count -ne 1 -or [string]::IsNullOrWhiteSpace($probe[0])) {
        throw "无法解析已安装 cw.exe 的 callwarden_core extension 路径：$($probe -join '; ')"
    }
    $installedPyd = [IO.Path]::GetFullPath($probe[0].Trim())
    if (-not (Test-Path -LiteralPath $installedPyd -PathType Leaf)) {
        throw "已安装 callwarden_core extension 不存在: $installedPyd"
    }
    $targets += [pscustomobject]@{ kind = "python314_site_package"; path = $installedPyd }

    $scriptsProbe = @(& $PythonExe -c "import sysconfig; print(sysconfig.get_path('scripts', scheme=sysconfig.get_preferred_scheme('user')))" 2>&1)
    $scriptsCode = $LASTEXITCODE
    if ($scriptsCode -ne 0 -or $scriptsProbe.Count -ne 1) {
        throw "无法解析 Python 3.14 user scripts 路径：$($scriptsProbe -join '; ')"
    }
    $cwExe = Join-Path $scriptsProbe[0].Trim() "cw.exe"
    if (-not (Test-Path -LiteralPath $cwExe -PathType Leaf)) {
        throw "找不到与 Python 3.14 对应的权威 cw.exe: $cwExe"
    }

    $deduped = @($targets | Group-Object { $_.path.ToLowerInvariant() } | ForEach-Object { $_.Group[0] })
    return [pscustomobject]@{ targets = $deduped; cw_exe = $cwExe }
}

function Deploy-CoreExtensions([string]$SourcePath, [object[]]$Targets, [string]$BackupRoot) {
    if (-not (Test-Path -LiteralPath $SourcePath -PathType Leaf)) {
        throw "缺少本次构建的 callwarden_core library: $SourcePath"
    }
    $expectedHash = Digest $SourcePath
    if ([string]::IsNullOrWhiteSpace($expectedHash)) { throw "无法计算 callwarden_core build hash" }
    New-Item -ItemType Directory -Force -Path $BackupRoot | Out-Null

    $deployed = @()
    try {
        foreach ($target in $Targets) {
            $destination = [string]$target.path
            if (-not (Test-Path -LiteralPath $destination -PathType Leaf)) {
                throw "拒绝向不存在的 extension target 写入: $destination"
            }
            $backup = Join-Path $BackupRoot ("{0}-{1}" -f $target.kind, [IO.Path]::GetFileName($destination))
            $stage = "$destination.$([guid]::NewGuid().ToString('N')).new"
            try {
                Copy-Item -LiteralPath $SourcePath -Destination $stage -ErrorAction Stop
                Replace-FileWithRetry $stage $destination $backup
            } finally {
                if (Test-Path -LiteralPath $stage -PathType Leaf) { Remove-Item -LiteralPath $stage -Force }
            }
            $installedHash = Digest $destination
            $record = [pscustomobject]@{ kind = $target.kind; path = $destination; backup = $backup; sha256 = $installedHash; python_dependency_mode = $null; python_dependencies = @() }
            $deployed += $record
            if ($installedHash -ne $expectedHash) {
                throw "callwarden_core 部署 hash 不一致: $destination"
            }
            $dependency = Inspect-PythonRuntimeDependency $destination ([string]$target.kind)
            $record.python_dependency_mode = $dependency.mode
            $record.python_dependencies = $dependency.dependencies
        }
    } catch {
        Restore-CoreExtensions $deployed
        throw
    }
    return @($deployed)
}

function Restore-CoreExtensions([object[]]$Deployed) {
    foreach ($item in @($Deployed)) {
        if ($null -eq $item -or -not (Test-Path -LiteralPath $item.backup -PathType Leaf)) { continue }
        $stage = "$($item.path).$([guid]::NewGuid().ToString('N')).rollback"
        try {
            Copy-Item -LiteralPath $item.backup -Destination $stage -ErrorAction Stop
            Replace-FileWithRetry $stage $item.path $item.backup -Attempts 2 -DelayMs 500
        } finally {
            if (Test-Path -LiteralPath $stage -PathType Leaf) { Remove-Item -LiteralPath $stage -Force }
        }
    }
}

function Verify-AuthorityCli([string]$CwExePath, [string]$VerificationTaskId) {
    # cw.exe（Rust 二进制）按 UTF-8 输出 stdout/stderr；PowerShell 5.1 默认用
    # OEM 代码页（中文系统为 GBK/CP936）解码原生命令输出 → 中文与 ✓ 等字符乱码
    # （历史证据 20260924-101625 的 authority_cli.output 出现 "鉁?"/"宸蹭笉瀛樻椿"）。
    # 捕获期间临时切换 OutputEncoding 为 UTF-8，事后恢复。
    $prevEncoding = [Console]::OutputEncoding
    try {
        [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
        $output = @(& $CwExePath lease status $VerificationTaskId --role implementer 2>&1)
        $code = $LASTEXITCODE
    } finally {
        [Console]::OutputEncoding = $prevEncoding
    }
    $text = $output -join "`n"
    # authority 验证只关心"新部署的 callwarden_core 能否无迁移错误打开权威库"。
    # 迁移/打开类错误必须 fail-closed；业务错误（如 E_TASK_WORKSPACE_UNBOUND：
    # 任务未绑定 workspace）与部署无关，仅记录不阻断——v58 迁移后新建的
    # task_workspace_bindings 表对历史任务可能为空（T-1787203926824-9f873bfc）。
    if ($text -match 'MIGRATION_FAILED|SCHEMA_TOO_NEW|INTEGRITY_FAILED|DB_OPEN_FAILED|ImportError|SCHEMA_CREATE_FAILED') {
        throw "权威 cw.exe lease status 未通过 migration authority 验证：$text"
    }
    if ($code -ne 0) {
        Info "权威 cw.exe lease status 返回业务错误（exit=$code），migration authority 通过：$($text -replace '\s+', ' ')"
    }
    return [pscustomobject]@{ executable = $CwExePath; exit_code = $code; output = $text }
}

function Owned-Processes {
    $repoPattern = [regex]::Escape($RepoRoot.TrimEnd("\"))
    $runtimePattern = [regex]::Escape($RuntimeRoot.TrimEnd("\"))
    $items = @()
    foreach ($p in @(Get-CimInstance Win32_Process)) {
        $cmd = [string]$p.CommandLine
        $exe = [string]$p.ExecutablePath
        $normalizedCmd = $cmd.Replace('/', '\')
        $normalizedExe = $exe.Replace('/', '\')
        $daemon = ($p.Name -match "^cw-daemon(?:\.exe)?$") -and
            (($normalizedExe -match $repoPattern) -or ($normalizedCmd -match $repoPattern) -or
             ($normalizedExe -match $runtimePattern) -or ($normalizedCmd -match $runtimePattern))
        $mcp = (($normalizedCmd -match "cw\.py[\s\\]+server") -or
            ($normalizedCmd -match "compat_worker\.py")) -and
            ($normalizedCmd -match $repoPattern)
        if ($daemon -or $mcp) {
            $items += [pscustomobject]@{
                pid = [int]$p.ProcessId; name = [string]$p.Name
                executable = $exe; command_line = $cmd
                kind = if ($daemon) { "daemon" } else { "mcp" }
            }
        }
    }
    return @($items)
}

# HOTFIX（T-1796049599272-3ba58568 step#0）：每个被停进程的 mechanism 记录
# （shutdown_rpc / stop_process / force），主流程 finally 写入 evidence JSON。
$script:DaemonStopLog = @()
# HOTFIX（T-1796049599272-3ba58568 step#2）：维护通告文件是否已写（E6 finally 收口依据）。
$script:MaintenanceNoticeWritten = $false

function Stop-Owned([pscustomobject]$Item) {
    if ($Item.pid -eq $PID) { throw "拒绝停止当前脚本进程" }
    $process = Get-Process -Id $Item.pid -ErrorAction SilentlyContinue
    if ($null -eq $process) { return }
    Info "停止 Call Warden $($Item.kind): PID $($Item.pid)"
    $mechanism = "stop_process"
    $detail = $null
    if ($Item.kind -eq "daemon" -and (Test-DaemonEndpointAlive $Item)) {
        # HOTFIX（T-1796049599272-3ba58568 step#0）：健康且可经 Endpoint 探活的
        # daemon 先走 daemon.shutdown 优雅排空（drain 在途 RPC/lease），仅在
        # shutdown 未受理（E1：allow_remote 拒绝/旧 daemon 无此方法）或受理后
        # 超时未退出（E2：drain 期 RPC 不可达 ≠ 进程退出）时回退既有
        # Stop-Process（保留 10s → -Force 语义）。不可探活的冗余/僵尸实例
        # 不走此路径（维持既有 Stop-Owned 直接停）。
        $rpc = Invoke-DaemonShutdownRpc $Item
        if ($rpc.ok) {
            Info "daemon.shutdown 已受理 PID $($Item.pid)，等待 drain + 退出（E2：RPC 不可达 ≠ 进程退出）"
            try { Wait-Process -Id $Item.pid -Timeout 20 -ErrorAction Stop } catch {}
            if (-not (Get-Process -Id $Item.pid -ErrorAction SilentlyContinue)) {
                $script:DaemonStopLog += [pscustomobject]@{
                    pid = [int]$Item.pid; name = [string]$Item.name; kind = [string]$Item.kind
                    mechanism = "shutdown_rpc"; detail = "drain + 退出确认"
                }
                return
            }
            Info "shutdown 受理后进程未在 20s 内退出，回退 Stop-Process（保留 10s → Force）"
            $detail = "shutdown_accepted_then_fallback"
        } else {
            # E1：allow_remote 拒绝 / 方法不存在等 → 回退既有路径并记录
            Info "daemon.shutdown 未受理（$($rpc.detail)），回退 Stop-Process（保留 10s → Force）"
            $detail = "shutdown_rejected: $($rpc.detail)"
        }
    }
    Stop-Process -Id $Item.pid -ErrorAction Stop
    try { Wait-Process -Id $Item.pid -Timeout 10 -ErrorAction Stop }
    catch {
        if (Get-Process -Id $Item.pid -ErrorAction SilentlyContinue) {
            Info "进程未及时退出，精确强制停止 PID $($Item.pid)"
            Stop-Process -Id $Item.pid -Force -ErrorAction Stop
            $mechanism = "force"
        }
    }
    $script:DaemonStopLog += [pscustomobject]@{
        pid = [int]$Item.pid; name = [string]$Item.name; kind = [string]$Item.kind
        mechanism = $mechanism; detail = $detail
    }
}

function Get-AllDaemons {
    # P2：全量枚举本机 cw-daemon 进程（不限 repo/runtime 路径匹配），
    # 覆盖所有启动入口（refresh 脚本 / autostart / IDE supervisor）拉起的实例，
    # 作为探针去重的完整视图。
    $items = @()
    foreach ($p in @(Get-CimInstance Win32_Process -Filter "Name='cw-daemon.exe'")) {
        if ([int]$p.ProcessId -eq $PID) { continue }
        $items += [pscustomobject]@{
            pid = [int]$p.ProcessId
            name = "cw-daemon.exe"
            executable = [string]$p.ExecutablePath
            command_line = [string]$p.CommandLine
            created_at = $p.CreationDate
            kind = "daemon"
        }
    }
    return @($items)
}

function Get-DaemonCreationDate([int]$Pid) {
    $p = Get-CimInstance Win32_Process -Filter "ProcessId=$Pid" -ErrorAction SilentlyContinue
    if ($null -eq $p) { return $null }
    return ([DateTime]$p.CreationDate)
}

function Ensure-DaemonSingleInstance {
    # P2：统一 daemon 启动入口 + 探针去重（与 autostart/supervisor 同一语义：
    # 先 ping 探活，已有可用实例则复用不新起；否则停止全部冗余后启动新实例）。
    # 返回 [pscustomobject]@{ action = "reuse"|"start"; pid = <int> }。
    param(
        [string]$EndpointValue,
        [string]$DaemonPath,
        [DateTime]$SwappedAt
    )
    $probe = Ping $EndpointValue $DaemonPath
    $reusePid = $null
    if ($probe.ok) {
        try {
            $probeJson = $probe.output | ConvertFrom-Json
            $candidatePid = [int]$probeJson.pid
            $candidateProc = Get-Process -Id $candidatePid -ErrorAction SilentlyContinue
            $created = Get-DaemonCreationDate $candidatePid
            if ($null -ne $candidateProc -and $null -ne $created -and $created -ge $SwappedAt) {
                $exeMatches = [string]((Get-CimInstance Win32_Process -Filter "ProcessId=$candidatePid" -ErrorAction SilentlyContinue).ExecutablePath)
                if ($exeMatches -eq $DaemonPath) { $reusePid = $candidatePid }
            }
        } catch { $reusePid = $null }
    }
    if ($null -ne $reusePid) {
        Info "探针发现可用 daemon PID $reusePid（runtime/current 替换后启动），复用不新起；清理其余冗余实例"
        @(Get-AllDaemons | Where-Object { $_.pid -ne $reusePid }) | ForEach-Object { Stop-Owned $_ }
        return [pscustomobject]@{ action = "reuse"; pid = $reusePid }
    }
    Info "无可用 daemon 实例（或为旧版本），停止全部 cw-daemon 后启动新实例"
    @(Get-AllDaemons) | ForEach-Object { Stop-Owned $_ }
    # H6/CR10：daemon 迁移期默认 transport = http，但 Start-Process 只继承
    # 机器/用户级环境变量、不继承当前会话的 $env:（CW_DAEMON_TRANSPORT 等
    # 会话级设置传不进子进程）。daemon 在拿不到 transport 配置时 bind_http
    # 若失败仅 eprintln 后静默降级为 pipe-only，manifest 停留在旧 PID →
    # MCP/HTTP 客户端全部 E_HTTP_MANIFEST_STALE。
    # 直接用 daemon 的 --http-bind 命令行参数显式启用 HTTP loopback transport，
    # 不依赖环境变量继承；并保留 daemon stderr 以便排障。
    $daemonLog = Join-Path $EvidenceRoot "cw-daemon.stderr.log"
    Info "stderr 日志路径（供 daemon 自身/排障参考）：$daemonLog"
    return Start-DaemonDetached $DaemonPath $daemonLog
}

function Endpoint {
    # ADR-002 单轨：daemon 传输只保留 HTTPS+mTLS，v1 UDS/pipe 默认端点已删除。
    $override = [Environment]::GetEnvironmentVariable("CW_DAEMON_ENDPOINT")
    if (-not [string]::IsNullOrWhiteSpace($override)) { return $override.Trim() }
    return "https://127.0.0.1:6374"
}

function Ping([string]$EndpointValue, [string]$DaemonPath) {
    $oldEndpoint = $env:CW_DAEMON_ENDPOINT; $oldBinary = $env:CW_DAEMON_BIN
    $env:CW_DAEMON_ENDPOINT = $EndpointValue; $env:CW_DAEMON_BIN = $DaemonPath
    try {
        $output = @(& $PythonExe (Join-Path $RepoRoot "cw.py") daemon ping 2>&1)
        return [pscustomobject]@{ ok = ($LASTEXITCODE -eq 0); exit_code = $LASTEXITCODE; output = ($output -join "`n") }
    } finally {
        if ($null -eq $oldEndpoint) { Remove-Item Env:CW_DAEMON_ENDPOINT -ErrorAction SilentlyContinue }
        else { $env:CW_DAEMON_ENDPOINT = $oldEndpoint }
        if ($null -eq $oldBinary) { Remove-Item Env:CW_DAEMON_BIN -ErrorAction SilentlyContinue }
        else { $env:CW_DAEMON_BIN = $oldBinary }
    }
}

function Atomic-Json([string]$Path, [object]$Value) {
    $tmp = "$Path.$([guid]::NewGuid().ToString('N')).tmp"
    $Value | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $tmp -Encoding utf8
    Move-Item -LiteralPath $tmp -Destination $Path -Force
}

# HOTFIX（T-1796049599272-3ba58568 step#2）：维护通告文件原子写（fail-closed）。
# 刻意不改用 Atomic-Json：其 Set-Content/Move-Item 无 -ErrorAction Stop，在
# EAP=Continue 下写失败不会抛（E5 的 fail-closed 语义不成立）；且它是主
# evidence 写入路径（finally 中新增 throw 会吞掉原始错误）。本函数显式
# -ErrorAction Stop + 写后回读校验 task_id，写失败即抛 E5（调用方在部署
# 早期，未停 daemon、未构建——中止安全）。仅作可读通告，daemon 与客户端
# 本卡不读取它（读取与拒绝写请求属需求 15 后续卡）。
function Write-MaintenanceNotice {
    param([string]$NoticeTaskId, [string]$NoticeReason, [string]$NoticeStartedAt)
    $path = Join-Path $RuntimeRoot "maintenance.json"
    $tmp = "$path.$([guid]::NewGuid().ToString('N')).tmp"
    try {
        $payload = [ordered]@{
            schema = "cw.runtime_maintenance.v1"
            task_id = $NoticeTaskId
            reason = $NoticeReason
            started_at = $NoticeStartedAt
            planned_action = "停止健康 daemon（daemon.shutdown 优雅排空优先，失败回退 Stop-Process），替换 runtime/current 后重启新版本 daemon"
        }
        $payload | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $tmp -Encoding utf8 -ErrorAction Stop
        Move-Item -LiteralPath $tmp -Destination $path -Force -ErrorAction Stop
    } catch {
        Remove-Item -LiteralPath $tmp -ErrorAction SilentlyContinue
        throw ("E5_MAINTENANCE_NOTICE_FAILED: maintenance.json 原子写失败（同目录临时文件+rename），fail-closed 中止，未停 daemon、未构建: " + $_.Exception.Message)
    }
    try {
        $verify = Get-Content -LiteralPath $path -Raw | ConvertFrom-Json
        if ($verify.task_id -ne $NoticeTaskId) { throw "写后回读 task_id 不一致（疑似半写/并发覆盖）" }
    } catch {
        throw ("E5_MAINTENANCE_NOTICE_FAILED: maintenance.json 写后校验失败，fail-closed 中止: " + $_.Exception.Message)
    }
    Info "维护通告已写入: $path"
}

# HOTFIX（T-1796049599272-3ba58568 step#0）：Endpoint 探活 + pid 归属确认。
# 只有 Endpoint 上的健康 daemon 就是本条目 PID 时才走优雅停——否则 cw 侧
# daemon.shutdown 会打在 Endpoint 的另一实例上（冗余 B 在位、健康 A 在
# Endpoint 的错杀场景）。ping 失败/输出非 JSON/pid 不匹配一律返回 $false，
# 调用方维持既有 Stop-Owned 直接停路径（僵尸/冗余不要求优雅）。
function Test-DaemonEndpointAlive([pscustomobject]$Item) {
    try {
        $probe = Ping (Endpoint) ([string]$Item.executable)
        if (-not $probe.ok) { return $false }
        $probeJson = $probe.output | ConvertFrom-Json
        return ([int]$probeJson.pid -eq [int]$Item.pid)
    } catch { return $false }
}

# HOTFIX（T-1796049599272-3ba58568 step#0）：等价 RPC——直发 daemon.shutdown，
# 不经 `cw daemon stop`（其 CLI 在 shutdown 被拒时会内部 taskkill /F 硬停，
# 抢走脚本层"10s → -Force"的分级语义；E1 要求回退决策留在脚本层记录）。
# env 护栏沿用 Ping 的保存/恢复模式；PYTHONPATH 注入 RepoRoot 使 inline
# python 能解析 callwarden 包（python -c 无 cw.py 的路径引导）。
function Invoke-DaemonShutdownRpc([pscustomobject]$Item) {
    $py = @'
import json
from callwarden.server.daemon_client import HttpDaemonRpcClient
try:
    HttpDaemonRpcClient().call("daemon.shutdown", {})
    out = {"ok": True}
except Exception as e:
    out = {"ok": False, "error": type(e).__name__, "detail": str(e)[:300]}
print(json.dumps(out))
'@
    $oldEndpoint = $env:CW_DAEMON_ENDPOINT; $oldBinary = $env:CW_DAEMON_BIN
    $oldPythonPath = $env:PYTHONPATH
    $env:CW_DAEMON_ENDPOINT = Endpoint
    $env:CW_DAEMON_BIN = [string]$Item.executable
    if ([string]::IsNullOrWhiteSpace($oldPythonPath)) { $env:PYTHONPATH = $RepoRoot }
    else { $env:PYTHONPATH = "$RepoRoot$([IO.Path]::PathSeparator)$oldPythonPath" }
    # 修复（2026-12-01 真实部署实证）：PowerShell 5.1 把脚本内容作为 -c 参数传给
    # 原生 python 时会吞掉内层双引号——call("daemon.shutdown", {}) 实际到达解释器
    # 变成 call(daemon.shutdown, {}) → NameError，优雅停止恒走 E1 回退（真实部署
    # 证据 20261201-012257：shutdown_rejected: NameError）。改为写临时 .py 文件再
    # 执行，彻底规避引号转义；文件在 finally 删除。
    $pyFile = Join-Path ([IO.Path]::GetTempPath()) ("cw_daemon_shutdown_{0}.py" -f [guid]::NewGuid().ToString("N"))
    Set-Content -LiteralPath $pyFile -Value $py -Encoding utf8
    try {
        $output = @(& $PythonExe $pyFile 2>&1)
        $text = ($output -join "`n").Trim()
        try { return ($text | ConvertFrom-Json) }
        catch {
            return [pscustomobject]@{ ok = $false; error = "NonJsonOutput"; detail = $text.Substring(0, [Math]::Min(300, $text.Length)) }
        }
    } finally {
        Remove-Item -LiteralPath $pyFile -Force -ErrorAction SilentlyContinue
        if ($null -eq $oldEndpoint) { Remove-Item Env:CW_DAEMON_ENDPOINT -ErrorAction SilentlyContinue }
        else { $env:CW_DAEMON_ENDPOINT = $oldEndpoint }
        if ($null -eq $oldBinary) { Remove-Item Env:CW_DAEMON_BIN -ErrorAction SilentlyContinue }
        else { $env:CW_DAEMON_BIN = $oldBinary }
        if ($null -eq $oldPythonPath) { Remove-Item Env:PYTHONPATH -ErrorAction SilentlyContinue }
        else { $env:PYTHONPATH = $oldPythonPath }
    }
}

# D3 稳定性：daemon 必须以脱离调用方会话/作业对象的方式启动，否则部署脚本
# 所在的后台 shell 会话结束时，daemon 作为子进程被连坐回收（manifest 变 stale，
# stderr 停在 ready、无 shutdown 日志）。Start-Process 无法脱离 job object；
# 这里用 kernel32.CreateProcess + DETACHED_PROCESS|CREATE_NEW_PROCESS_GROUP|
# CREATE_BREAKAWAY_FROM_JOB 三个标志创建真正独立的进程。
# 若进程不在 job 中，CREATE_BREAKAWAY_FROM_JOB 会失败（ERROR_NOT_IN_JOB=801），
# 此时去掉该标志只保留 DETACHED|NEW_PROCESS_GROUP 重试。
# C5（daemon-liveness T-1795912295988-d2241a30）：
#   - $LogPath 真正接线：可继承句柄 + STARTF_USESTDHANDLES，daemon
#     stdout/stderr 重定向到 $LogPath（此前参数声明但从未使用，stderr 丢失）。
#   - winerror=5（job 无 BREAKAWAY_OK 权限，CreateProcess 带 breakaway 被拒）
#     不再直接 throw：改走 WMI 中介（WmiPrvSE 服务宿主代启，不在调用方 job
#     中）；中介失败显式抛错（主流程 catch 写入 evidence JSON），绝不静默降级。
# G-6（stage3-checkpoint-G6）：daemon 配置文件路径。
# 与 server/daemon_autostart.py::_daemon_config_json_path 保持一致：
#   显式 CW_DAEMON_CONFIG > <home_root>/.callwarden/daemon/daemon.json
#   home_root = CALLWARDEN_HOME > USERPROFILE > HOME
# （home_root 顺序与 daemon 侧 default_callwarden_dir() 相同，见
#   rust_ext/src/daemon/daemon_server_handlers.rs:33；验收 harness 也用
#   CALLWARDEN_HOME 隔离 run 根，硬编码 USERPROFILE 会让部署脚本读写生产配置。）
# daemon 首次启动若文件缺失会以默认配置自举（cw_daemon::load_or_init_daemon_config），
# 脚本只负责传稳定路径，使 graph_model.migration.switch 的写入在重启后真正生效。
# 主目录三变量全缺失时 fail-closed：拒绝以相对路径推导配置位置（否则会写到 CWD）。
# CG-D1O：Get-CallwardenHomeRoot 已上移到脚本顶部（$RuntimeRoot 依赖它），此处不再重复定义。
function Get-DaemonConfigPath {
    $override = [Environment]::GetEnvironmentVariable("CW_DAEMON_CONFIG")
    if (-not [string]::IsNullOrWhiteSpace($override)) { return $override.Trim() }
    $homeRoot = Get-CallwardenHomeRoot
    if ([string]::IsNullOrWhiteSpace($homeRoot)) {
        throw "无法确定用户主目录：CALLWARDEN_HOME/USERPROFILE/HOME 均缺失，拒绝以相对路径推导 daemon 配置路径"
    }
    $base = Join-Path $homeRoot ".callwarden\daemon"
    return (Join-Path $base "daemon.json")
}

function Start-DaemonDetached([string]$BinPath, [string]$LogPath, [string]$ConfigPath) {
    if ([string]::IsNullOrWhiteSpace($ConfigPath)) { $ConfigPath = Get-DaemonConfigPath }
    $signature = @'
using System;
using System.Runtime.InteropServices;
public static class CwDaemonSpawn {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct STARTUPINFO {
        public int cb; public string lpReserved, lpDesktop, lpTitle;
        public int dwX, dwY, dwXSize, dwYSize, dwXCountChars, dwYCountChars, dwFillAttribute, dwFlags;
        public short wShowWindow, cbReserved2; public IntPtr lpReserved2, hStdInput, hStdOutput, hStdError;
    }
    [StructLayout(LayoutKind.Sequential)]
    public struct PROCESS_INFORMATION {
        public IntPtr hProcess, hThread; public int dwProcessId, dwThreadId;
    }
    [StructLayout(LayoutKind.Sequential)]
    public struct SECURITY_ATTRIBUTES {
        public int nLength; public IntPtr lpSecurityDescriptor; public bool bInheritHandle;
    }
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern bool CreateProcess(string app, string cmdline, IntPtr psa, IntPtr tsa,
        bool inherit, uint flags, IntPtr env, string cwd, ref STARTUPINFO si, out PROCESS_INFORMATION pi);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern IntPtr CreateFile(string name, uint access, uint share, ref SECURITY_ATTRIBUTES sa,
        uint creation, uint flags, IntPtr template);
    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool CloseHandle(IntPtr h);
}
'@
    if (-not ("CwDaemonSpawn" -as [type])) { Add-Type -TypeDefinition $signature }
    $cmdLine = "`"$BinPath`" --http-bind 127.0.0.1:6374 --config `"$ConfigPath`""
    # C5：$LogPath 接线——可继承 append 句柄 + STARTF_USESTDHANDLES；打不开
    # 日志不阻断启动（退回无重定向，与旧行为一致）。
    $logHandle = [IntPtr]::Zero
    if (-not [string]::IsNullOrWhiteSpace($LogPath)) {
        $sa = New-Object CwDaemonSpawn+SECURITY_ATTRIBUTES
        $sa.nLength = [System.Runtime.InteropServices.Marshal]::SizeOf($sa)
        $sa.bInheritHandle = $true
        $FILE_APPEND_DATA = [uint32]0x0004
        $FILE_SHARE_READ_WRITE = [uint32]0x0003
        $OPEN_ALWAYS = [uint32]4
        $FILE_ATTRIBUTE_NORMAL = [uint32]0x80
        $logHandle = [CwDaemonSpawn]::CreateFile($LogPath, $FILE_APPEND_DATA,
            $FILE_SHARE_READ_WRITE, [ref]$sa, $OPEN_ALWAYS, $FILE_ATTRIBUTE_NORMAL,
            [IntPtr]::Zero)
    }
    $si = New-Object CwDaemonSpawn+STARTUPINFO
    $si.cb = [System.Runtime.InteropServices.Marshal]::SizeOf($si)
    if ($logHandle -ne [IntPtr]::Zero) {
        $si.dwFlags = $si.dwFlags -bor 0x100  # STARTF_USESTDHANDLES
        $si.hStdInput = [IntPtr]::Zero
        $si.hStdOutput = $logHandle
        $si.hStdError = $logHandle
    }
    $pi = New-Object CwDaemonSpawn+PROCESS_INFORMATION
    # DETACHED_PROCESS(0x8) | CREATE_NEW_PROCESS_GROUP(0x200) | CREATE_BREAKAWAY_FROM_JOB(0x1000000)
    $flagsBreakaway = [uint32](0x00000008 -bor 0x00000200 -bor 0x01000000)
    $flagsNoJob = [uint32](0x00000008 -bor 0x00000200)
    $inheritHandles = ($logHandle -ne [IntPtr]::Zero)
    $ok = [CwDaemonSpawn]::CreateProcess($BinPath, $cmdLine, [IntPtr]::Zero, [IntPtr]::Zero,
        $inheritHandles, $flagsBreakaway, [IntPtr]::Zero, $DaemonCwd, [ref]$si, [ref]$pi)
    if (-not $ok) {
        $err = [System.Runtime.InteropServices.Marshal]::GetLastWin32Error()
        if ($err -eq 801) {  # ERROR_NOT_IN_JOB：调用方不在 job 中，去掉 breakaway 重试
            Info "CreateProcess breakaway 返回 ERROR_NOT_IN_JOB，改用 DETACHED|NEW_PROCESS_GROUP 重试"
            $ok = [CwDaemonSpawn]::CreateProcess($BinPath, $cmdLine, [IntPtr]::Zero, [IntPtr]::Zero,
                $inheritHandles, $flagsNoJob, [IntPtr]::Zero, $DaemonCwd, [ref]$si, [ref]$pi)
            if (-not $ok) { throw "CreateProcess 重试失败 Win32Error=$([System.Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
        } elseif ($err -eq 5) {
            # C5：job 拒绝 breakaway（无 BREAKAWAY_OK 权限）→ WMI 中介代启，
            # 不再直接 throw 吞掉部署。失败仍显式抛错（主流程写 evidence JSON）。
            Info "CreateProcess breakaway 返回 ERROR_ACCESS_DENIED(5)：job 拒绝 breakaway，改走 WMI 中介"
            $brokerResult = Start-DaemonViaWmiBroker -BinPath $BinPath -CmdLine $cmdLine -LogPath $LogPath
            if ($logHandle -ne [IntPtr]::Zero) { [void][CwDaemonSpawn]::CloseHandle($logHandle) }
            return $brokerResult
        } else {
            if ($logHandle -ne [IntPtr]::Zero) { [void][CwDaemonSpawn]::CloseHandle($logHandle) }
            throw "CreateProcess 失败 Win32Error=$err"
        }
    }
    if ($logHandle -ne [IntPtr]::Zero) { [void][CwDaemonSpawn]::CloseHandle($logHandle) }
    $pidNew = $pi.dwProcessId
    Info "daemon 以 detached 方式启动 PID=$pidNew（breakaway from job，脱离调用方会话）"
    return [pscustomobject]@{ action = "start"; pid = $pidNew; detached = $true }
}

# C5：WMI 中介启动（job 拒绝 breakaway 时的根治路径，与 C2 同款机制）。
# 进程由 WmiPrvSE 服务宿主创建，不在调用方 job object 中，与调用方会话
# 生命周期彻底解耦。WMI 无法直接传 stdout 句柄 → cmd.exe /c 包装重定向到
# $LogPath；daemon pid 经「cmd 包装进程的子进程」查询定位。
function Start-DaemonViaWmiBroker([string]$BinPath, [string]$CmdLine, [string]$LogPath) {
    $startup = ([wmiclass]'Win32_ProcessStartup').CreateInstance()
    # env 直传：WMI 子进程不继承本会话 env，全量传递保持与
    # CreateProcess(env=NULL) 的继承语义一致（脚本前置已 Resolve-DuplicateEnvKeys）
    $envPairs = @([System.Environment]::GetEnvironmentVariables().GetEnumerator() | ForEach-Object {
        if ("$($_.Value)" -notmatch '[\r\n]') { "$($_.Key)=$($_.Value)" }
    })
    if ($envPairs.Count -gt 0) { $startup.EnvironmentVariables = [string[]]$envPairs }
    # 修复（2026-12-01 真实部署实证）：原实现用 shell 包装并在内部追加
    # ">>log 2>&1"，形成「exe 路径引号 + 外壳引号」的多层嵌套；真实部署时
    # daemon 未被派生、也无任何启动日志（evidence 20261201-013951：只拿到包装
    # 进程 pid=26052，无子进程、无日志 → ping 恒 E_HTTP_MANIFEST_STALE）。
    # 改为直接由 WMI 启动二进制本体：无 shell、无引号嵌套，$CmdLine 只有 exe
    # 路径这一层引号。代价：daemon 的 stdout/stderr 不再落盘（WMI 无法传句柄），
    # 诊断改由 Endpoint RPC 与 manifest 承担；$LogPath 保留签名但不参与启动。
    $r = ([wmiclass]'Win32_Process').Create($CmdLine, $DaemonCwd, $startup)
    if ($r.ReturnValue -ne 0) {
        throw "WMI 中介 Win32_Process.Create 失败 ReturnValue=$($r.ReturnValue)（fail-closed，不降级连坐）"
    }
    # 直接派生（无 shell）时，WMI 返回的进程就是 daemon 本体：先确认一次，
    # 命中即可结束定位，避免把 pid_source 误标为包装进程。
    $imageEarly = Split-Path $BinPath -Leaf
    Start-Sleep -Milliseconds 300
    $self = Get-CimInstance -ClassName Win32_Process -Filter "ProcessId=$($r.ProcessId)" -ErrorAction SilentlyContinue
    if ($null -ne $self -and $self.Name -ieq $imageEarly) {
        Info "daemon 由 WMI 直接派生 PID=$($r.ProcessId)（无 shell 包装）"
        return [pscustomobject]@{ action = "start"; pid = [int]$r.ProcessId; detached = $true; via = "wmi-broker"; pid_source = "wmi_direct" }
    }
    $daemonPid = 0
    $pidSource = "unresolved"
    $image = Split-Path $BinPath -Leaf
    $launchStartedAt = (Get-Date).AddSeconds(-3)
    $expectedFull = [IO.Path]::GetFullPath($BinPath)
    # 修复（2026-12-01 真实部署实证）：cmd.exe /c 包装层数不定，仅查「包装进程
    # 直接子进程」在 2s 窗口内经常定位不到真实 daemon（证据 20261201-012257：
    # 返回已退出的 cmd 包装 pid=37604，后续 Get-Process 查不到 → 误判
    # "daemon 已退出" 触发回滚，而实际新 daemon 已就绪并通过 ping）。
    # 改为双策略 + 更长窗口：① 直接子进程；② 按「镜像名 + 本次构建路径 +
    # 启动时间晚于本次创建」定位（覆盖多套一层 shell 的情况）。
    for ($i = 0; $i -lt 30; $i++) {
        Start-Sleep -Milliseconds 200
        $child = Get-CimInstance -ClassName Win32_Process -Filter "ParentProcessId=$($r.ProcessId)" |
            Where-Object { $_.Name -ieq $image } | Select-Object -First 1
        if ($child) { $daemonPid = [int]$child.ProcessId; $pidSource = "direct_child"; break }
        $match = Get-CimInstance -ClassName Win32_Process -Filter "Name='$image'" |
            Where-Object {
                $_.ProcessId -ne $r.ProcessId -and
                -not [string]::IsNullOrWhiteSpace([string]$_.ExecutablePath) -and
                ([IO.Path]::GetFullPath([string]$_.ExecutablePath) -ieq $expectedFull) -and
                ([DateTime]$_.CreationDate) -ge $launchStartedAt
            } | Select-Object -First 1
        if ($match) { $daemonPid = [int]$match.ProcessId; $pidSource = "path_match"; break }
    }
    if ($daemonPid -eq 0) {
        # daemon 子进程未定位到（可能启动即退）：回落 WMI 返回的 pid 并显式注明。
        # 主流程不以该 pid 作最终判据（Endpoint ping 的 pid 为权威）。
        $daemonPid = [int]$r.ProcessId
        $pidSource = "launcher_wrapper"
        Info "警告：未定位到 daemon 进程，回落 WMI 返回 pid=$daemonPid（可能为包装进程）"
    }
    Info "daemon 经 WMI 中介启动 PID=$daemonPid（WmiPrvSE 代启，不在调用方 job 中；pid_source=$pidSource）"
    return [pscustomobject]@{ action = "start"; pid = $daemonPid; detached = $true; via = "wmi-broker"; pid_source = $pidSource }
}


# CG-R1-S：构建输入与 git_head 一致性门禁。
# 事故背景（T-1796393867020-50704040）：本脚本从 $RepoRoot 工作树构建，而 evidence 只记录
# git_head 提交号；工作树里有 432 项他人未提交改动时，实际编译输入是「HEAD + 全部 drift」，
# 结果把 ADR-S3 在途的任务库切库改动编进生产，触发权威切换并被迫回滚。
#
# 分类规则（刻意的宽严之别）：
#   - 已跟踪改动（M/A/D/R/C、已暂存、冲突）：**一律阻断**。这些是真正的代码/配置漂移，
#     正是事故形态。
#   - 未跟踪文件：只有落在构建输入目录内才阻断；其余仅告警。任务流会常态产生
#     evidence/tmp-*.json 之类未跟踪文件，一律阻断会让部署在实践中无法进行，反而催生
#     绕过门禁的坏习惯。
#   - -AllowDirtyWorkTree + -DirtyWorkTreeReason：显式豁免，原因与样例清单写入 evidence，
#     使「这次为什么带着脏输入部署」可审计。
$script:BuildInputPrefixes = @(
    "rust_ext/src/", "rust_ext/benches/", "rust_ext/build.rs", "rust_ext/Cargo.toml",
    "cli/", "server/", "db/", "parsers/", "analyzers/", "cicd/", "callwarden/",
    "callwarden_core.pyd", "config.py", "cw.py"
)

function Get-WorkTreeDirtyStatus {
    # core.quotepath=false：中文/特殊字符路径不被 git 转义成 "\346\226\207"，
    # 否则前缀归属判定会失效。
    $lines = @(& git -C $RepoRoot -c core.quotepath=false status --porcelain=v1 2>&1)
    if ($LASTEXITCODE -ne 0) {
        throw "无法读取工作树状态（git status exit=$LASTEXITCODE）：$($lines -join '; ')"
    }
    $tracked = @(); $untrackedInBuild = @(); $untrackedOther = @()
    foreach ($raw in $lines) {
        $line = [string]$raw
        if ([string]::IsNullOrWhiteSpace($line) -or $line.Length -lt 4) { continue }
        $xy = $line.Substring(0, 2)
        $path = $line.Substring(3).Trim()
        # 重命名/复制行形如 "R  old -> new"，按目标路径判定归属
        if ($path -match '->') { $path = ($path -split '->')[-1].Trim() }
        $path = $path.Trim('"').Replace('\', '/')
        if ($xy -eq '??') {
            $isBuildInput = $false
            foreach ($p in $script:BuildInputPrefixes) {
                if ($path.StartsWith($p, [StringComparison]::OrdinalIgnoreCase)) { $isBuildInput = $true; break }
            }
            if ($isBuildInput) { $untrackedInBuild += $path } else { $untrackedOther += $path }
        } else {
            $tracked += ("{0} {1}" -f $xy, $path)
        }
    }
    return [pscustomobject]@{
        tracked                  = @($tracked)
        untracked_in_build_input = @($untrackedInBuild)
        untracked_other          = @($untrackedOther)
        blocking_count           = (@($tracked).Count + @($untrackedInBuild).Count)
    }
}

$head = (& git -C $RepoRoot rev-parse HEAD).Trim()
$version = "{0}-{1}-{2}" -f (Get-Date -Format "yyyyMMdd-HHmmss"), $head.Substring(0, 12), ([guid]::NewGuid().ToString("N").Substring(0, 8))
$buildDir = Join-Path $TargetDir $(if ($Configuration -eq "release") { "release" } else { $Configuration })
$buildLog = Join-Path $EvidenceRoot "$version-build.log"
$evidencePath = Join-Path $EvidenceRoot "$version.json"
$oldCurrent = $null
$oldDaemonPath = $null
$coreDeployed = @()
$result = [ordered]@{
    schema = "cw.runtime_refresh.v1"
    task_id = $TaskId; status = "failed"; started_at = [DateTime]::UtcNow.ToString("o")
    finished_at = $null; git_head = $head; configuration = $Configuration
    target_dir = $TargetDir; runtime_version = $version; repository = $RepoRoot
    endpoint = $null; binaries = @(); processes_before = @(); processes_after = @()
    task_db = $null
    python = $null; pyo3_python = $null; daemon_runtime = $null; core_runtime = @(); authority_cli = $null
    smoke = @(); rollback = $false; error = $null
    daemon_stops = @()
    maintenance = $null
    worktree = $null
}
New-Item -ItemType Directory -Force -Path $VersionRoot, $EvidenceRoot | Out-Null

try {
    # CG-R1-S：脏工作树门禁放在**最前**——比维护通告、构建、停进程都早。理由：很久以前
    # 的维护预检只回答「能否打断共享 daemon」，不回答「要部署的是什么代码」；而脏输入的
    # 部署本身就不该开始（事故 T-1796393867020-50704040 即在维护授权后一路推进到切换）。
    $worktree = Get-WorkTreeDirtyStatus
    $result.worktree = [ordered]@{
        git_head                 = $head
        tracked_modified         = @($worktree.tracked)
        untracked_in_build_input = @($worktree.untracked_in_build_input)
        untracked_other_count    = @($worktree.untracked_other).Count
        untracked_other_sample   = @($worktree.untracked_other | Select-Object -First 10)
        blocking_count           = $worktree.blocking_count
        waiver_reason            = $(if ($AllowDirtyWorkTree) { $DirtyWorkTreeReason } else { $null })
        build_input_prefixes     = @($script:BuildInputPrefixes)
    }
    if ($worktree.blocking_count -gt 0 -and -not $AllowDirtyWorkTree) {
        $sample = (@($worktree.tracked) + @($worktree.untracked_in_build_input)) | Select-Object -First 10
        throw ("DIRTY_WORKTREE: 工作树存在 $($worktree.blocking_count) 项会进入构建输入的改动，" +
            "本次部署会把未提交内容（而非 git_head $($head.Substring(0, 12))）编译进生产：" +
            "已跟踪改动 $(@($worktree.tracked).Count) 项 / 构建输入目录内未跟踪 $(@($worktree.untracked_in_build_input).Count) 项。" +
            "样例: " + ($sample -join '; ') +
            "。请先提交或清理工作树，或以 -AllowDirtyWorkTree -DirtyWorkTreeReason '<原因>' 显式豁免。" +
            "本次未构建、未替换、未停止任何进程。")
    }
    if ($worktree.blocking_count -gt 0) {
        Info "脏工作树已显式豁免（reason=$DirtyWorkTreeReason）：$($worktree.blocking_count) 项会进入构建输入"
    }
    if (@($worktree.untracked_other).Count -gt 0) {
        Info "另有 $(@($worktree.untracked_other).Count) 项未跟踪文件不在构建输入目录，不阻断（仅告警）"
    }

    # HOTFIX（T-1796049599272-3ba58568 step#1）：任何构建/替换之前的显式维护
    # 授权预检（fail-closed）。健康判定复用 step#0 的 Test-DaemonEndpointAlive
    # （Endpoint 探活 + pid 归属确认）：进程在但探活不通 = 僵尸/冗余（E3），
    # 不要求授权，交由后续既有 Stop-Owned 路径清理；无运行中 daemon（首次
    # 部署/已停机）同样无需授权。未授权即拒绝：不构建、不替换、不停进程。
    $result.maintenance = [ordered]@{
        authorized = [bool]$MaintenanceWindow
        reason = [string]$MaintenanceReason
        task_id = $TaskId
        started_at = $maintenanceStartedAt
        ended_at = $null
    }
    $healthyDaemons = @(Get-AllDaemons | Where-Object { Test-DaemonEndpointAlive $_ })
    if ($healthyDaemons.Count -gt 0 -and -not $MaintenanceWindow) {
        throw ("MAINTENANCE_WINDOW_REQUIRED: 检测到健康共享 daemon（PID " +
            (@($healthyDaemons | ForEach-Object { $_.pid }) -join ',') +
            "），部署将中断其上所有 worker 的在途 RPC/lease 续约，需用户授权维护窗口：" +
            "传 -MaintenanceWindow -MaintenanceReason '<原因>' 后重试。本次未构建、未替换、未停止任何进程。")
    }
    if ($healthyDaemons.Count -gt 0) {
        Info "维护窗口已授权（reason=$MaintenanceReason），继续部署"
    } else {
        Info "无健康运行中 daemon（首次部署/已停机/仅僵尸冗余），无需维护授权"
    }
    # HOTFIX（T-1796049599272-3ba58568 step#2）：授权后、停 daemon 前写维护
    # 通告（~/.callwarden/runtime/maintenance.json，E5 写失败 fail-closed 中止）。
    # 放在预检通过后立即写：构建可能持续数分钟，通告在停 daemon 前的整段
    # 窗口可被其他 worker 读到。写失败即 throw → 部署早期中止（未停 daemon）。
    # authorized 而当前无健康 daemon（首启竞态）也写：本运行的维护窗口事实成立。
    if ($MaintenanceWindow) {
        Write-MaintenanceNotice -NoticeTaskId $TaskId -NoticeReason $MaintenanceReason -NoticeStartedAt $maintenanceStartedAt
        $script:MaintenanceNoticeWritten = $true
    }
    if (-not (Test-Path -LiteralPath $RustManifest -PathType Leaf)) { throw "找不到 Rust manifest: $RustManifest" }
    Resolve-DuplicateEnvKeys
    $pythonRuntime = Require-WindowsPython314
    $env:PYTHON = $PythonExe
    $env:PYO3_PYTHON = $PythonExe
    $result.python = $pythonRuntime
    $result.pyo3_python = $env:PYO3_PYTHON
    $before = Owned-Processes; $result.processes_before = $before
    $oldDaemonItems = @($before | Where-Object kind -eq "daemon" | Select-Object -First 1)
    if ($oldDaemonItems.Count -gt 0) {
        $oldDaemonPath = [string]$oldDaemonItems[0].executable
    }
    Info "先构建新 runtime，不停止现有 MCP/daemon"
    Set-MsvcBuildEnv
    $cargoArgs = @("build", "--manifest-path", $RustManifest, "--target-dir", $TargetDir,
        "--lib", "--bin", "cw-daemon", "--bin", "cw")
    if ($Configuration -eq "release") { $cargoArgs += "--release" }
    elseif ($Configuration -ne "debug") { $cargoArgs += @("--profile", $Configuration) }
    $buildOutput = @(& cargo @cargoArgs 2>&1); $buildCode = $LASTEXITCODE
    $buildOutput | Set-Content -LiteralPath $buildLog -Encoding utf8
    if ($buildCode -ne 0) { throw "cargo build 失败，exit=$buildCode；详见 $buildLog" }

    # Q9（2026-09-17）：第二套 Rust agent（rust_ext/src/bin/cw_agent.rs）已移除——
    # 生产 cw-agent 是 Python（callwarden.cli.agent:main + PyInstaller），rust_ext
    # 那套直连 UDS/Named Pipe 的并行实现从未被任何部署链引用。
    # 任务 19.3（2026-12-06）：Rust cw-client（src/bin/cw_client.rs）已按 ADR-002
    # 退役删除；生产 cw-client 是 Python PyInstaller 产物，Rust 版从未进入部署产物。
    $names = @("cw-daemon.exe", "cw.exe")
    $built = @()
    foreach ($name in $names) {
        $source = Join-Path $buildDir $name
        if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { throw "构建成功但缺少产物: $source" }
        $built += [pscustomobject]@{ name = $name; source = $source; sha256 = Digest $source }
    }

    $coreSource = Join-Path $buildDir "callwarden_core.dll"
    if (-not (Test-Path -LiteralPath $coreSource -PathType Leaf)) {
        throw "构建成功但缺少 PyO3 extension: $coreSource"
    }
    $coreRuntime = Resolve-CoreRuntimeTargets
    $coreBackupRoot = Join-Path $VersionRoot "$version.core-backup"
    # -RestartMcp 的 MCP 停止必须发生在 Deploy-CoreExtensions **之前**：Windows 下
    # 正在运行的 cw.py server / compat_worker 进程以 DLL 方式映射 callwarden_core.pyd，
    # 若先替换再停止会因共享冲突抛"无法删除要被替换的文件"（T-1787203926824-9f873bfc）。
    # 默认（未传 -RestartMcp）保持"不停止现有 MCP"的设计意图，由
    # Replace-FileWithRetry 重试并给出明确占用提示。
    if ($RestartMcp) { $before | Where-Object kind -eq "mcp" | ForEach-Object { Stop-Owned $_ } }
    $coreDeployed = Deploy-CoreExtensions $coreSource $coreRuntime.targets $coreBackupRoot
    $result.core_runtime = $coreDeployed
    $result.authority_cli = Verify-AuthorityCli $coreRuntime.cw_exe $TaskId

    $endpointValue = Endpoint; $result.endpoint = $endpointValue
    # P2：daemon 停止不再在此处无条件执行；统一在 runtime/current 替换后
    # 由 Ensure-DaemonSingleInstance 做"探针去重 + 启动"（存在新实例则复用）。

    $stage = Join-Path $VersionRoot "$version.staging"
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $stage | Out-Null
    foreach ($item in $built) { Copy-Item -LiteralPath $item.source -Destination (Join-Path $stage $item.name) }
    if (Test-Path -LiteralPath $CurrentRoot) {
        $oldCurrent = Join-Path $RuntimeRoot "previous-$([DateTime]::Now.ToString('yyyyMMdd-HHmmss'))"
        Move-Item -LiteralPath $CurrentRoot -Destination $oldCurrent
    }
    Move-Item -LiteralPath $stage -Destination $CurrentRoot
    $currentSwappedAt = Get-Date
    $daemonPath = Join-Path $CurrentRoot "cw-daemon.exe"
    $expectedDaemonHash = [string](($built | Where-Object name -eq "cw-daemon.exe" | Select-Object -First 1).sha256)
    $installedDaemonHash = Digest $daemonPath
    if ([string]::IsNullOrWhiteSpace($expectedDaemonHash) -or $installedDaemonHash -ne $expectedDaemonHash) {
        throw "runtime/current/cw-daemon.exe hash 与本次构建产物不一致；拒绝启动"
    }
    $pythonDependency = Inspect-PythonRuntimeDependency $daemonPath "cw-daemon.exe"
    if (-not $NoPersistDaemonPath) {
        [Environment]::SetEnvironmentVariable("CW_DAEMON_BIN", $daemonPath, "User")
        $env:CW_DAEMON_BIN = $daemonPath
    }
    $env:CW_DAEMON_ENDPOINT = $endpointValue
    # CG-D1F（T-1796407182190-7e6aa5bc）：任务库权威必须与 daemon 解析链同口径。
    # 解析优先级：显式 CW_DAEMON_TASK_DB > --config 声明的 task_db_path > 权威默认
    # ~/.callwarden/callwarden.db（见 daemon/config.rs resolve_authority_task_db_path
    # 与 server/daemon_autostart.py）。旧实现无条件写死 callwarden.db：在 daemon.json
    # 已按 ADR-S3 阶段 2 显式切到 governance.db 的环境里，env 会永久压过配置，
    # 部署后 daemon 读到错误任务库，在途任务卡全部不可读（CG-D1 部署核验实证）。
    # 复核整改（V-ebe97320df7d98de1ee73390）：必须用 Get-DaemonConfigPath 读取，与
    # daemon 实际 `--config` 同源——CW_DAEMON_CONFIG 覆盖时不能仍读默认 daemon.json。
    if ([string]::IsNullOrWhiteSpace($env:CW_DAEMON_TASK_DB)) {
        $declaredTaskDb = $null
        $daemonConfigPath = Get-DaemonConfigPath
        if (Test-Path -LiteralPath $daemonConfigPath -PathType Leaf) {
            try {
                $daemonConfigJson = Get-Content -LiteralPath $daemonConfigPath -Raw -Encoding UTF8 | ConvertFrom-Json
                $declaredValue = [string]$daemonConfigJson.task_db_path
                if (-not [string]::IsNullOrWhiteSpace($declaredValue)) {
                    $declaredTaskDb = $declaredValue.Trim()
                }
            } catch {
                $declaredTaskDb = $null
            }
        }
        if ([string]::IsNullOrWhiteSpace($declaredTaskDb)) {
            $declaredTaskDb = Join-Path $CallwardenHomeRoot ".callwarden\callwarden.db"
        }
        $env:CW_DAEMON_TASK_DB = $declaredTaskDb
    }
    $result.task_db = $env:CW_DAEMON_TASK_DB
    $daemonStart = Ensure-DaemonSingleInstance $endpointValue $daemonPath $currentSwappedAt
    $result.daemon_start_action = $daemonStart.action
    $result.daemon_start_pid = $daemonStart.pid

    # 修复（2026-12-01）：启动失败要快速给出确定的根因，而不是在 ping 循环里
    # 空转 120s 后被 manifest 陈旧错误误导。新起实例时先确认进程真的出现
    # （按 runtime/current 路径匹配，覆盖 WMI 中介派生、父进程非脚本的情形）。
    if ($daemonStart.action -eq "start") {
        $expectedFullPath = [IO.Path]::GetFullPath($daemonPath)
        $appeared = $false
        for ($i = 0; $i -lt 100; $i++) {
            Start-Sleep -Milliseconds 200
            $live = @(Get-AllDaemons | Where-Object {
                -not [string]::IsNullOrWhiteSpace([string]$_.executable) -and
                ([IO.Path]::GetFullPath([string]$_.executable) -ieq $expectedFullPath)
            })
            if ($live.Count -gt 0) { $appeared = $true; break }
        }
        if (-not $appeared) {
            throw ("daemon 启动失败：20s 内未出现 $daemonPath 进程" +
                "（launcher_pid=$($daemonStart.pid)，via=$($daemonStart.via)）；" +
                "请检查 WMI 中介是否派生进程、6374 端口是否被占用")
        }
        # 存活确认：进程出现后 2s 仍在，排除"起来即退"（典型：旧实例未释放
        # 6374 监听 → bind 失败退出，manifest 不更新 → ping 恒 stale）。
        $alivePid = $null
        foreach ($item in @(Get-AllDaemons | Where-Object {
                    -not [string]::IsNullOrWhiteSpace([string]$_.executable) -and
                    ([IO.Path]::GetFullPath([string]$_.executable) -ieq $expectedFullPath) })) {
            $alivePid = [int]$item.pid; break
        }
        Start-Sleep -Seconds 2
        if ($null -eq $alivePid -or $null -eq (Get-Process -Id $alivePid -ErrorAction SilentlyContinue)) {
            throw ("daemon 启动后立即退出（pid=$alivePid）：疑 6374 端口仍被旧实例占用或" +
                "单实例锁未释放；本次不宣称 runtime 已切换")
        }
    }

    $ready = $false; $lastPing = $null
    # P0-L 部署修复：daemon 启动期 recover_all_workspaces_with_snapshot 对大型
    # workspace（如 C:\git_work\callwarden 全仓库）执行 durable snapshot 重建，
    # 15s ping 窗口不足导致误判失败并回滚。放宽到 120s（240×500ms）。
    for ($i = 0; $i -lt 240; $i++) {
        Start-Sleep -Milliseconds 500; $lastPing = Ping $endpointValue $daemonPath
        if ($lastPing.ok) { $ready = $true; break }
    }
    if (-not $ready) { throw "daemon 未通过 ping：$($lastPing.output)" }
    # 修复（2026-12-01 真实部署实证）：启动器返回的 pid 可能是已退出的 cmd 包装
    # 进程（WMI 中介路径），而 daemon 本体已就绪并通过 ping。判据改为：
    # ① 启动器 pid 可用则用之；② 否则以 Endpoint ping 的 pid 为权威；
    # ③ 再否则按 runtime/current 路径在全部 daemon 中定位。三者都不成立才
    # fail-closed（真·daemon 未起或起来就跑的是旧路径）。
    $expectedPath = [IO.Path]::GetFullPath($daemonPath)
    $livePid = [int]$daemonStart.pid
    $runningDaemon = Get-Process -Id $livePid -ErrorAction SilentlyContinue
    if ($null -eq $runningDaemon -or [string]::IsNullOrWhiteSpace($runningDaemon.Path)) {
        $runningDaemon = $null
        try {
            $pingJson = $lastPing.output | ConvertFrom-Json
            if ($null -ne $pingJson.pid) {
                $livePid = [int]$pingJson.pid
                $runningDaemon = Get-Process -Id $livePid -ErrorAction SilentlyContinue
                Info "启动器 pid 不可用，改用 Endpoint daemon pid=$livePid 作判据"
            }
        } catch { $runningDaemon = $null }
    }
    if ($null -eq $runningDaemon -or [string]::IsNullOrWhiteSpace($runningDaemon.Path)) {
        $candidate = @(Get-AllDaemons | Where-Object {
            -not [string]::IsNullOrWhiteSpace([string]$_.executable) -and
            ([IO.Path]::GetFullPath([string]$_.executable) -ieq $expectedPath)
        } | Sort-Object created_at -Descending | Select-Object -First 1)
        if ($candidate.Count -gt 0) {
            $livePid = [int]$candidate[0].pid
            $runningDaemon = Get-Process -Id $livePid -ErrorAction SilentlyContinue
            if ($null -ne $runningDaemon) { Info "按 runtime/current 路径定位 daemon pid=$livePid" }
        }
    }
    if ($null -eq $runningDaemon -or [string]::IsNullOrWhiteSpace($runningDaemon.Path)) {
        throw "daemon 已退出或无法读取 executable path；拒绝宣称 runtime 已切换（launcher_pid=$($daemonStart.pid)）"
    }
    $result.daemon_pid_resolved = $runningDaemon.Id
    $runningPath = [IO.Path]::GetFullPath($runningDaemon.Path)
    if (-not $runningPath.Equals($expectedPath, [StringComparison]::OrdinalIgnoreCase)) {
        throw "运行 daemon 路径不等于 runtime/current：$runningPath"
    }
    $runningHash = Digest $runningPath
    if ($runningHash -ne $expectedDaemonHash) {
        throw "运行 daemon hash 与本次构建产物不一致；拒绝部署"
    }
    $result.daemon_runtime = [pscustomobject]@{
        pid = $runningDaemon.Id; executable = $runningPath; sha256 = $runningHash
        expected_sha256 = $expectedDaemonHash; python_dependency_mode = $pythonDependency.mode
        python_dependencies = $pythonDependency.dependencies
        ping_exit_code = $lastPing.exit_code; ping_output = $lastPing.output
    }

    $result.binaries = @($built | ForEach-Object {
        $installed = Join-Path $CurrentRoot $_.name
        [pscustomobject]@{ name = $_.name; path = $installed; sha256 = Digest $installed }
    })
    if ($RunSmokeTests) {
        $commands = @(
            @($PythonExe, (Join-Path $RepoRoot "cw.py"), "--version"),
            @($PythonExe, (Join-Path $RepoRoot "cw.py"), "daemon", "ping")
        )
        foreach ($command in $commands) {
            $text = @(& $command[0] $command[1..($command.Count - 1)] 2>&1); $code = $LASTEXITCODE
            $result.smoke += [pscustomobject]@{ command = ($command -join " "); exit_code = $code; output = ($text -join "`n") }
            if ($code -ne 0) { throw "smoke test 失败: $($command -join ' ')" }
        }
    }
    $result.processes_after = @(Owned-Processes); $result.status = "passed"
    Info "runtime 切换成功；daemon 已就绪，MCP 由 IDE supervisor 重连"
}
catch {
    $result.error = $_.Exception.Message
    if ($coreDeployed.Count -gt 0) {
        Restore-CoreExtensions $coreDeployed
        $result.core_runtime_rollback = $true
    }
    if ($oldCurrent -and (Test-Path -LiteralPath $oldCurrent)) {
        $result.rollback = $true
        @(Get-AllDaemons) | ForEach-Object { Stop-Owned $_ }
        if (Test-Path -LiteralPath $CurrentRoot) { Remove-Item -LiteralPath $CurrentRoot -Recurse -Force }
        Move-Item -LiteralPath $oldCurrent -Destination $CurrentRoot
        $oldDaemon = Join-Path $CurrentRoot "cw-daemon.exe"
        [Environment]::SetEnvironmentVariable("CW_DAEMON_BIN", $oldDaemon, "User")
        Start-DaemonDetached $oldDaemon $null | Out-Null
    } elseif ($oldDaemonPath -and (Test-Path -LiteralPath $oldDaemonPath -PathType Leaf)) {
        $result.rollback = $true
        $existingDaemon = @(Get-AllDaemons)
        if ($existingDaemon.Count -eq 0) {
            Info "安装失败，重新启动停止前的 daemon: $oldDaemonPath"
            [Environment]::SetEnvironmentVariable("CW_DAEMON_BIN", $oldDaemonPath, "User")
            Start-DaemonDetached $oldDaemonPath $null | Out-Null
        } else {
            Info "安装失败，保留已有 daemon，避免回滚重复启动；PID=$($existingDaemon.pid -join ',')"
        }
    }
    Write-Error "[runtime-refresh] $($_.Exception.Message)"
    throw
}
finally {
    $result.finished_at = [DateTime]::UtcNow.ToString("o")
    # HOTFIX（T-1796049599272-3ba58568 step#1）：evidence 维护记录收口（E6——
    # 无论成功/失败/拒绝，维护窗口记录都有 ended_at；maintenance.json 文件
    # 侧收口见 step#2）。
    if ($null -ne $result.maintenance) { $result.maintenance.ended_at = [DateTime]::UtcNow.ToString("o") }
    # HOTFIX（T-1796049599272-3ba58568 step#2）：维护通告文件收口（E6——成功/
    # 失败/回滚都走到 finally）：先标记 ended_at 再删除；删除失败保留标记版
    # （卡片允许"删除或标记 ended_at"）。finally 内不抛错，避免吞掉原始结果。
    if ($script:MaintenanceNoticeWritten) {
        $noticePath = Join-Path $RuntimeRoot "maintenance.json"
        try {
            if (Test-Path -LiteralPath $noticePath -PathType Leaf) {
                $notice = Get-Content -LiteralPath $noticePath -Raw | ConvertFrom-Json
                $notice | Add-Member -NotePropertyName ended_at -NotePropertyValue ([DateTime]::UtcNow.ToString("o")) -Force
                $notice | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $noticePath -Encoding utf8 -ErrorAction Stop
            }
            Remove-Item -LiteralPath $noticePath -Force -ErrorAction Stop
            Info "维护通告已删除（维护窗口结束）"
        } catch {
            Info "维护通告收口异常（已标记 ended_at 的版本可能保留，可手工删除）: $($_.Exception.Message)"
        }
    }
    # HOTFIX（T-1796049599272-3ba58568 step#0）：本脚本次运行所有被停进程的
    # mechanism 台账（含回滚路径，E4 同走 Stop-Owned 自动入账）。
    $result.daemon_stops = @($script:DaemonStopLog)
    Atomic-Json $evidencePath $result
    Info "证据已写入: $evidencePath"
}

@(Get-ChildItem -LiteralPath $VersionRoot -Directory -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -notlike "*.staging" } | Sort-Object LastWriteTime -Descending |
    Select-Object -Skip $KeepVersions) | ForEach-Object {
        # 防御：被清理项可能已被并发/前次回滚删空，避免对不存在目标触发 safe-delete fail-closed。
        if (Test-Path -LiteralPath $_.FullName) {
            Remove-Item -LiteralPath $_.FullName -Recurse -Force
        }
    }
Write-Host "Runtime refresh completed: $version" -ForegroundColor Green
