# 覆盖率核验脚本（只读，不写数据库）
$root = "c:\git_work\callwarden"
$dirs = @(".agents\tasks", ".claude\artifacts\designs", ".claude\artifacts\plans", ".design", ".qoder\plans", ".specs\backlog-46-report-rc-semantics", ".trae\documents", ".trae\specs", ".trae-cn", ".workbuddy")
$actual = @()
foreach ($d in $dirs) {
    $actual += Get-ChildItem (Join-Path $root $d) -Recurse -Filter *.md -File | ForEach-Object { $_.FullName.Substring($root.Length + 1).Replace('\', '/') }
}
$actual = $actual | Sort-Object -Unique
Write-Output "实际 md 文件数: $($actual.Count)"

$covered = @()
Get-ChildItem "$root\deliverables\feature-inventory\stage1" -Filter *.md | Where-Object { $_.Name -ne '_batches.md' } | ForEach-Object {
    $content = Get-Content $_.FullName -Raw
    if ($content -match '(?s)## 已处理文件(.*?)(\r?\n## |\z)') {
        $section = $Matches[1]
        $lines = [regex]::Matches($section, '(?m)^-\s+(.+?)\s*$')
        foreach ($m in $lines) {
            $p = $m.Groups[1].Value.Trim()
            # 去掉中文/英文括号注释
            $p = $p -replace '[（(].*$', ''
            $p = $p.Trim().Replace('\', '/').TrimEnd('/')
            if ($p -like '*.md') { $covered += $p }
        }
    }
}
$covered = $covered | Sort-Object -Unique
Write-Output "stage1 覆盖文件数: $($covered.Count)"

$missing = $actual | Where-Object { $covered -notcontains $_ }
Write-Output "缺失文件数: $($missing.Count)"
$missing | ForEach-Object { Write-Output "MISSING: $_" }

$extra = $covered | Where-Object { $actual -notcontains $_ }
Write-Output "多余记录数: $($extra.Count)"
$extra | ForEach-Object { Write-Output "EXTRA: $_" }

# 按批次统计
Write-Output "`n--- 各批次已处理文件数 ---"
Get-ChildItem "$root\deliverables\feature-inventory\stage1" -Filter *.md | Where-Object { $_.Name -ne '_batches.md' } | Sort-Object Name | ForEach-Object {
    $content = Get-Content $_.FullName -Raw
    $n = 0
    if ($content -match '(?s)## 已处理文件(.*?)(\r?\n## |\z)') {
        $n = ([regex]::Matches($Matches[1], '(?m)^-\s+.+?\.md\s*$')).Count
    }
    Write-Output ("{0}: {1}" -f $_.Name, $n)
}
