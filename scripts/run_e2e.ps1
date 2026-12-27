#Requires -Version 5.1
<#
.SYNOPSIS
ReadBook Ultra Windows E2E 一键构建与运行脚本（兼容 Windows PowerShell 5.1 与 PowerShell 7）。

.DESCRIPTION
生成演示样书、收集可选真实 AZW3/MOBI 样本、按需 cargo build --release，
以隔离的数据目录启动应用并注入 tests/e2e_suite.js，等待 report.json 完成并输出结果与截图路径。

.PARAMETER ExePath
指定要运行的 release 可执行文件路径；默认 src-tauri/target/release/readbook-ultra.exe。

.PARAMETER NoBuild
当可执行文件不存在时也不自动执行 cargo build。

.PARAMETER BuildOnly
只执行 cargo build --release 并退出，不生成样书、不启动 GUI。
#>
[CmdletBinding()]
param(
    [string]$ExePath = '',
    [switch]$NoBuild,
    [switch]$BuildOnly
)

$ErrorActionPreference = 'Stop'
# PS 7.3+ 默认会把非零原生命令退出码视为终止错误；这里统一用 $LASTEXITCODE 判断，支持回退逻辑
if (Test-Path -LiteralPath 'Variable:\PSNativeCommandUseErrorActionPreference') { $PSNativeCommandUseErrorActionPreference = $false }
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path

function Get-CargoExe {
    $cmd = Get-Command cargo -ErrorAction SilentlyContinue
    if ($cmd -and $cmd.Source) { return $cmd.Source }
    $fallback = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
    if (Test-Path -LiteralPath $fallback -PathType Leaf) { return $fallback }
    return 'cargo'
}

function Invoke-ReleaseBuild {
    $cargoExe = Get-CargoExe
    Write-Host "[run_e2e] 执行 release 构建: $cargoExe build --release --manifest-path src-tauri/Cargo.toml" -ForegroundColor Cyan
    # 不用 2>&1 合并输出，避免 PS 5.1 把 native stderr 包装成 ErrorRecord 干扰判断
    try {
        & $cargoExe build --release --manifest-path src-tauri/Cargo.toml
        $code = $LASTEXITCODE
    } catch {
        $code = 1
    }
    if ($code -ne 0) {
        Write-Host "[run_e2e] cargo build 失败，退出码: $code" -ForegroundColor Red
        return $false
    }
    return $true
}

Push-Location -LiteralPath $Root
try {
    Set-Location -LiteralPath $Root

    $targetBase = if (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) { $env:CARGO_TARGET_DIR } else { Join-Path $Root 'src-tauri\target' }
    $defaultExe = Join-Path $targetBase 'release\readbook-ultra.exe'
    if ([string]::IsNullOrWhiteSpace($ExePath)) { $ExePath = $defaultExe }

    if ($BuildOnly) {
        $ok = Invoke-ReleaseBuild
        if (-not $ok) { exit 1 }
        Write-Host "[run_e2e] BuildOnly 构建完成: $ExePath" -ForegroundColor Green
        exit 0
    }

    if (-not (Test-Path -LiteralPath $ExePath -PathType Leaf) -and -not $NoBuild) {
        $ok = Invoke-ReleaseBuild
        if (-not $ok) { exit 1 }
    }
    if (-not (Test-Path -LiteralPath $ExePath -PathType Leaf)) {
        Write-Host "[run_e2e] 未找到可执行文件: $ExePath（可去掉 -NoBuild 自动构建）" -ForegroundColor Red
        exit 1
    }
    $ExePath = (Resolve-Path -LiteralPath $ExePath).Path

    # 1. 生成演示样书（优先 python，失败或不存在时回退 py -3）
    $SamplesDir = Join-Path $env:TEMP 'rb-ultra-samples'
    $samplesOk = $false
    $pyCmd = Get-Command python -ErrorAction SilentlyContinue
    if ($pyCmd) {
        Write-Host "[run_e2e] 生成样本书籍: python scripts/make_demo_samples.py $SamplesDir" -ForegroundColor Cyan
        try {
            & python 'scripts/make_demo_samples.py' $SamplesDir
            if ($LASTEXITCODE -eq 0) { $samplesOk = $true }
        } catch {}
    }
    if (-not $samplesOk) {
        $pyLauncher = Get-Command py -ErrorAction SilentlyContinue
        if ($pyLauncher) {
            Write-Host "[run_e2e] python 不可用或失败，回退: py -3 scripts/make_demo_samples.py $SamplesDir" -ForegroundColor Yellow
            try {
                & py -3 'scripts/make_demo_samples.py' $SamplesDir
                if ($LASTEXITCODE -eq 0) { $samplesOk = $true }
            } catch {}
        }
    }
    if (-not $samplesOk) {
        Write-Host '[run_e2e] 生成样本书籍失败：未找到可用的 Python（python 或 py -3）' -ForegroundColor Red
        exit 1
    }

    # 2. 查找可选的真实 AZW3 / MOBI 样本（每类最多 1 个，单个 < 200MB）
    $booksDir = $env:RB_TEST_BOOKS_DIR
    if ([string]::IsNullOrWhiteSpace($booksDir)) { $booksDir = "$HOME\Documents\Books" }
    $foundList = @()
    if (-not [string]::IsNullOrWhiteSpace($booksDir) -and (Test-Path -LiteralPath $booksDir -PathType Container)) {
        $azw3Path = $null
        $mobiPath = $null
        $maxBytes = 200MB
        $candidates = Get-ChildItem -LiteralPath $booksDir -Recurse -File -ErrorAction SilentlyContinue | Sort-Object FullName
        foreach ($f in $candidates) {
            $ext = $f.Extension.ToLowerInvariant()
            if ($ext -ne '.azw3' -and $ext -ne '.mobi') { continue }
            if ($f.Length -ge $maxBytes) { continue }
            if ($ext -eq '.azw3' -and [string]::IsNullOrEmpty($azw3Path)) { $azw3Path = $f.FullName }
            elseif ($ext -eq '.mobi' -and [string]::IsNullOrEmpty($mobiPath)) { $mobiPath = $f.FullName }
            if ($azw3Path -and $mobiPath) { break }
        }
        if ($azw3Path) { $foundList += $azw3Path }
        if ($mobiPath) { $foundList += $mobiPath }
    }
    # PS 5.1 管道会把数组展开为单个元素，必须用 -InputObject 保证输出 JSON 数组
    $arr = [string[]]$foundList
    if ($arr.Count -eq 0) {
        $extraJson = '[]'
    } else {
        $extraJson = ConvertTo-Json -InputObject $arr -Compress
    }
    Write-Host "[run_e2e] 额外真实样本 (RB_E2E_EXTRA_PATHS): $extraJson" -ForegroundColor DarkCyan

    # 3. 独立的输出目录与数据目录（避免污染用户书库和上次测试结果）
    $suffix = [guid]::NewGuid().ToString('N')
    $OutDir = Join-Path $env:TEMP ('rb-e2e-out-' + $suffix)
    $DataDir = Join-Path $env:TEMP ('rb-e2e-data-' + $suffix)
    New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
    New-Item -ItemType Directory -Force -Path $DataDir | Out-Null

    $reportPath = Join-Path $OutDir 'report.json'
    $shotsDir = Join-Path $OutDir 'shots'
    $stdoutPath = Join-Path $OutDir 'stdout.log'
    $stderrPath = Join-Path $OutDir 'stderr.log'
    $frontendLogPath = Join-Path $DataDir 'cache\frontend.log'

    $env:RB_E2E = '1'
    $env:RB_E2E_DIR = $OutDir
    $env:RB_DATA_DIR = $DataDir
    $env:RB_E2E_SCRIPT = (Resolve-Path 'tests\e2e_suite.js').Path
    $env:RB_E2E_SAMPLES_DIR = $SamplesDir
    $env:RB_E2E_EXTRA_PATHS = $extraJson

    Write-Host "[run_e2e] 启动应用: $ExePath" -ForegroundColor Cyan
    Write-Host "[run_e2e] 输出目录: $OutDir" -ForegroundColor Cyan
    Write-Host "[run_e2e] 数据目录: $DataDir" -ForegroundColor Cyan

    $proc = $null
    $report = $null
    $completed = $false

    function Show-LogTail {
        param([string]$Path, [string]$Title, [int]$Lines = 80)
        Write-Host ''
        if (Test-Path -LiteralPath $Path -PathType Leaf) {
            Write-Host ("----- {0} ({1}) 最后 {2} 行 -----" -f $Title, $Path, $Lines) -ForegroundColor Yellow
            Get-Content -LiteralPath $Path -Tail $Lines -Encoding UTF8 -ErrorAction SilentlyContinue
        } else {
            Write-Host ("----- {0} 不存在: {1} -----" -f $Title, $Path) -ForegroundColor DarkGray
        }
    }

    try {
        # stdout / stderr 必须是不同文件路径，否则 Start-Process 会报错
        $proc = Start-Process -FilePath $ExePath -WorkingDirectory $Root -PassThru `
            -RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath

        $deadline = (Get-Date).AddSeconds(480)
        $exitedAt = $null
        while ((Get-Date) -lt $deadline) {
            if (Test-Path -LiteralPath $reportPath -PathType Leaf) {
                try {
                    $j = Get-Content -LiteralPath $reportPath -Raw -Encoding UTF8 | ConvertFrom-Json -ErrorAction Stop
                    if ($null -ne $j -and $j.done -eq $true) {
                        $report = $j
                        $completed = $true
                        break
                    }
                } catch {
                    # report.json 正在写入尚未完整，继续轮询
                }
            }
            $proc.Refresh()
            if ($proc.HasExited) {
                if ($null -eq $exitedAt) {
                    $exitedAt = Get-Date
                    Write-Host ("[run_e2e] 应用进程已提前退出 (ExitCode={0})，最多再等待 5 秒报告收尾…" -f $proc.ExitCode) -ForegroundColor Yellow
                } elseif (((Get-Date) - $exitedAt).TotalSeconds -ge 5) {
                    break
                }
            }
            Start-Sleep -Milliseconds 1000
        }
    } finally {
        if ($null -ne $proc) {
            try {
                $proc.Refresh()
                if (-not $proc.HasExited) {
                    Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
                }
            } catch {}
            try { $proc.WaitForExit(5000) | Out-Null } catch {}
        }
    }

    if ($completed -and $null -ne $report) {
        foreach ($c in @($report.cases)) {
            $tag = 'FAIL'
            if ($c.pass -eq $true) { $tag = 'PASS' }
            $extra = ''
            if ($c.error) {
                $extra = [string]$c.error
                $extra = ($extra -replace '\r?\n', ' ').Trim()
                if ($extra.Length -gt 240) { $extra = $extra.Substring(0, 240) + '…' }
            } elseif ($c.detail -and $c.detail.skipped) {
                $extra = '[跳过] ' + [string]$c.detail.skipped
            }
            $line = '{0} {1} {2}ms' -f $tag, $c.name, $c.ms
            if ($extra) { $line = $line + '  ' + $extra }
            if ($tag -eq 'PASS') {
                Write-Host $line -ForegroundColor Green
            } else {
                Write-Host $line -ForegroundColor Red
            }
        }
        $s = $report.summary
        Write-Host ("SUMMARY: total={0} passed={1} failed={2}" -f $s.total, $s.passed, $s.failed) -ForegroundColor Cyan
    } else {
        Write-Host '[run_e2e] E2E 未在规定时间内完成（超时或进程异常退出）' -ForegroundColor Red
        if (Test-Path -LiteralPath $reportPath -PathType Leaf) {
            Write-Host ("部分 report.json 内容预览: " + (Get-Content -LiteralPath $reportPath -Raw -Encoding UTF8 -ErrorAction SilentlyContinue)) -ForegroundColor DarkYellow
        }
    }

    $summaryOk = $false
    if ($completed -and $null -ne $report -and $report.done -eq $true -and $null -ne $report.summary) {
        if ([int]$report.summary.failed -eq 0 -and [int]$report.summary.passed -gt 0) { $summaryOk = $true }
    }

    Write-Host ''
    Write-Host ("Report: {0}" -f $reportPath)
    Write-Host ("Shots Dir: {0}" -f $shotsDir)
    if (Test-Path -LiteralPath $shotsDir -PathType Container) {
        Get-ChildItem -LiteralPath $shotsDir -Filter '*.png' -File -ErrorAction SilentlyContinue |
            Sort-Object Name | ForEach-Object { Write-Host $_.FullName }
    }

    if (-not $summaryOk) {
        Show-LogTail -Path $frontendLogPath -Title 'frontend.log' -Lines 80
        Show-LogTail -Path $stdoutPath -Title 'stdout.log' -Lines 80
        Show-LogTail -Path $stderrPath -Title 'stderr.log' -Lines 80
        exit 1
    }

    exit 0
} finally {
    Pop-Location
}