#Requires -Version 5.1
<#
.SYNOPSIS
ReadBook Ultra Windows release 构建脚本（生成可执行文件与 NSIS 安装包，兼容 Windows 10/11）。

.DESCRIPTION
自动导入 Visual Studio 2022 C++ x64 开发环境（vcvars64.bat），校验 pdfium.dll 是否存在，
然后调用 Tauri CLI 构建 release 二进制与 NSIS 安装程序。

.PARAMETER TargetDir
Cargo target 目录；默认取环境变量 CARGO_TARGET_DIR，若未设置则使用仓库内 src-tauri/target。
若构建环境对工作区内的 target 子进程应用了低完整性沙箱限制，建议将 TargetDir 指向 C 盘用户目录。

.PARAMETER NoBundle
只构建 release 可执行文件（cargo build --release），不生成 NSIS 安装包。

.PARAMETER SkipMsvcSetup
调用者已处于 vcvars64 等 MSVC 开发环境时跳过环境导入。
#>
[CmdletBinding()]
param(
    [string]$TargetDir = '',
    [switch]$NoBundle,
    [switch]$SkipMsvcSetup
)

$ErrorActionPreference = 'Stop'
if (Test-Path -LiteralPath 'Variable:\PSNativeCommandUseErrorActionPreference') { $PSNativeCommandUseErrorActionPreference = $false }
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path

if (-not $SkipMsvcSetup) {
    $vcvarsCandidates = @(
        (Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat'),
        (Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat'),
        (Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\2022\Professional\VC\Auxiliary\Build\vcvars64.bat'),
        (Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\2022\Enterprise\VC\Auxiliary\Build\vcvars64.bat')
    ) | Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) }
    if ($vcvarsCandidates.Count -eq 0) {
        throw '未找到 Visual Studio 2022 vcvars64.bat，请安装 VS 2022 Build Tools 的 C++ 工作负载（或使用 -SkipMsvcSetup 在已配置的开发者终端运行）。'
    }
    $vcvars = $vcvarsCandidates[0]
    Write-Host "[build_windows] 导入 MSVC 环境: $vcvars" -ForegroundColor Cyan
    $envLines = cmd.exe /c ('call "' + $vcvars + '" >nul 2>&1 && set')
    foreach ($line in $envLines) {
        $idx = $line.IndexOf('=')
        if ($idx -gt 0) {
            $k = $line.Substring(0, $idx)
            $v = $line.Substring($idx + 1)
            Set-Item -Path ("Env:\" + $k) -Value $v
        }
    }
}

Push-Location -LiteralPath $Root
try {
    $pdfiumDll = Join-Path $Root 'src-tauri\resources\pdfium.dll'
    if (-not (Test-Path -LiteralPath $pdfiumDll -PathType Leaf)) {
        Write-Host '[build_windows] 未找到 src-tauri/resources/pdfium.dll，正在运行 scripts/fetch_pdfium.py 下载并校验……' -ForegroundColor Yellow
        python (Join-Path $Root 'scripts\fetch_pdfium.py')
        if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $pdfiumDll -PathType Leaf)) {
            throw 'pdfium.dll 获取失败，请检查网络或手动放置到 src-tauri/resources/pdfium.dll。'
        }
    }

    if ([string]::IsNullOrWhiteSpace($TargetDir)) {
        if (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) { $TargetDir = $env:CARGO_TARGET_DIR }
        else { $TargetDir = Join-Path $Root 'src-tauri\target' }
    }
    $env:CARGO_TARGET_DIR = $TargetDir

    if ($NoBundle) {
        Write-Host "[build_windows] cargo build --release (CARGO_TARGET_DIR=$TargetDir)" -ForegroundColor Cyan
        cargo build --release --manifest-path (Join-Path $Root 'src-tauri\Cargo.toml')
        if ($LASTEXITCODE -ne 0) { throw "cargo build --release 失败，退出码 $LASTEXITCODE" }
    } else {
        $tauriJs = Join-Path $Root 'node_modules\@tauri-apps\cli\tauri.js'
        if (-not (Test-Path -LiteralPath $tauriJs -PathType Leaf)) {
            Write-Host '[build_windows] 未找到本地 Tauri CLI，正在执行 npm install……' -ForegroundColor Yellow
            npm install --no-audit --no-fund
            if ($LASTEXITCODE -ne 0 -and -not (Test-Path -LiteralPath $tauriJs -PathType Leaf)) {
                npm install --no-save --no-audit --no-fund '@tauri-apps/cli-win32-x64-msvc@2.10.1'
            }
        }
        Write-Host "[build_windows] tauri build (NSIS bundle, CARGO_TARGET_DIR=$TargetDir)" -ForegroundColor Cyan
        node $tauriJs build
        if ($LASTEXITCODE -ne 0) { throw "tauri build 失败，退出码 $LASTEXITCODE" }
    }

    $exePath = Join-Path $TargetDir 'release\readbook-ultra.exe'
    Write-Host "[build_windows] 可执行文件: $exePath" -ForegroundColor Green
    $nsisDir = Join-Path $TargetDir 'release\bundle\nsis'
    if (Test-Path -LiteralPath $nsisDir -PathType Container) {
        Get-ChildItem -LiteralPath $nsisDir -Filter '*.exe' | ForEach-Object {
            Write-Host ("[build_windows] NSIS 安装包: " + $_.FullName) -ForegroundColor Green
        }
    }
    exit 0
} finally {
    Pop-Location
}
