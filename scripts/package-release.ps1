<#
.SYNOPSIS
    Package RefFlow v2.0.0 for Windows x64 distribution.
.DESCRIPTION
    Builds (unless -SkipBuild is passed) the Rust release binary, stages the
    standalone exe and portable zip under release\, and compiles the Inno Setup
    6 installer when ISCC.exe is installed.
.PARAMETER SkipBuild
    Skip running `cargo build --release` and package the existing binary in
    target\release\refflow.exe.
#>
[CmdletBinding()]
param(
    [switch]$SkipBuild
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Version = '2.0.0'
$RepoRoot = Split-Path -Parent $PSScriptRoot
$SourceExe = Join-Path $RepoRoot 'target\release\refflow.exe'
$ReleaseDir = Join-Path $RepoRoot 'release'
$PortableDir = Join-Path $ReleaseDir 'portable'
$StandaloneExe = Join-Path $ReleaseDir 'RefFlow.exe'
$PortableExe = Join-Path $PortableDir 'RefFlow.exe'
$PortableGuide = Join-Path $PortableDir '使用说明.txt'
$PortableZip = Join-Path $ReleaseDir "RefFlow-v$Version-win-x64-portable.zip"
$IssFile = Join-Path $RepoRoot 'installer\RefFlow.iss'
$SetupExe = Join-Path $ReleaseDir "RefFlow-v$Version-win-x64-Setup.exe"

if (-not $SkipBuild) {
    Write-Host '[1/4] Building RefFlow (cargo build --release)...' -ForegroundColor Cyan
    Push-Location $RepoRoot
    try {
        & cargo build --release
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build --release failed with exit code $LASTEXITCODE"
        }
    }
    finally {
        Pop-Location
    }
}
else {
    Write-Host '[1/4] Skipping build (-SkipBuild specified).' -ForegroundColor Yellow
}

if (-not (Test-Path -LiteralPath $SourceExe)) {
    throw "Release binary not found at: $SourceExe (run without -SkipBuild first)"
}

Write-Host '[2/4] Staging standalone exe and portable directory...' -ForegroundColor Cyan
New-Item -ItemType Directory -Path $ReleaseDir -Force | Out-Null
if (Test-Path -LiteralPath $PortableDir) {
    Remove-Item -LiteralPath $PortableDir -Recurse -Force
}
New-Item -ItemType Directory -Path $PortableDir -Force | Out-Null

Copy-Item -LiteralPath $SourceExe -Destination $StandaloneExe -Force
Copy-Item -LiteralPath $SourceExe -Destination $PortableExe -Force

$GuideLines = @(
    "RefFlow v$Version (Rust + GPUI) 使用说明"
    '========================================='
    ''
    '【快速开始】'
    '1. 双击 RefFlow.exe 即可启动，无需安装、完全离线本地运行。'
    '2. 直接将参考图或包含子目录的文件夹拖入窗口即可导入（支持递归扫描）。'
    '   支持格式：jpg / jpeg / png / gif / webp / bmp / avif / svg / tif / tiff'
    '3. 配置时长、课堂模式或选择预设后，点击「开始练习」。'
    ''
    '【常用快捷键（练习中）】'
    '  Space      暂停 / 继续（阶段休息页：继续下一阶段）'
    '  ←          上一张（重置计时器并继续）'
    '  →          下一张（标记为已画；阶段休息页：继续下一阶段）'
    '  S          跳过当前图（不记为已画）'
    '  G          切换黑白（Value Study）滤镜'
    '  H          切换水平翻转'
    '  M          切换迷你悬浮窗模式'
    '  R          复位画面缩放与平移'
    '  [ / ]      当前倒计时减 15 秒 / 加 15 秒'
    '  Esc        关闭当前弹窗或灯箱预览'
    '  Enter      阶段休息页：继续下一阶段'
    ''
    '【主题切换】'
    '  点击主界面「主题 · …」按钮，可在深色 / 浅色 / 跟随系统之间循环切换。'
    ''
    '【数据备份与恢复（Backup v2）】'
    '  在「练习统计」弹窗内可导出 / 导入 JSON 备份文件（RefFlow-backup-*.json），'
    '  完全兼容原 Electron v1.2.0 版本的 Backup v2 备份格式，可迁移素材库路径、'
    '  预设、评分备注、打卡与练习记录。'
    ''
    '【数据存储路径】'
    '  配置与练习记录：%APPDATA%\RefFlow\'
    '  缩略图磁盘缓存：%LOCALAPPDATA%\RefFlow\thumbs\'
    ''
    '说明：本绿色版可随意移动文件夹；重装或更换电脑前，建议先导出 Backup v2 JSON 备份。'
)
$GuideText = ($GuideLines -join "`r`n") + "`r`n"
[System.IO.File]::WriteAllText($PortableGuide, $GuideText, [System.Text.UTF8Encoding]::new($true))

Write-Host '[3/4] Creating portable zip archive...' -ForegroundColor Cyan
if (Test-Path -LiteralPath $PortableZip) {
    Remove-Item -LiteralPath $PortableZip -Force
}
Compress-Archive -Path (Join-Path $PortableDir '*') -DestinationPath $PortableZip -Force

Write-Host '[4/4] Checking Inno Setup compiler (ISCC.exe)...' -ForegroundColor Cyan
$IsccPath = $null
$IsccCmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue
if ($IsccCmd) {
    $IsccPath = $IsccCmd.Source
}
else {
    $CandidatePaths = @(
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
        'C:\Program Files (x86)\Inno Setup 6\ISCC.exe',
        'C:\Program Files\Inno Setup 6\ISCC.exe'
    )
    foreach ($Candidate in $CandidatePaths) {
        if (Test-Path -LiteralPath $Candidate) {
            $IsccPath = $Candidate
            break
        }
    }
}

$InstallerBuilt = $false
if ($IsccPath) {
    Write-Host "Found ISCC.exe at: $IsccPath" -ForegroundColor Green
    & $IsccPath $IssFile
    if ($LASTEXITCODE -ne 0) {
        throw "ISCC.exe failed with exit code $LASTEXITCODE"
    }
    $InstallerBuilt = Test-Path -LiteralPath $SetupExe
}
else {
    Write-Host 'Inno Setup not found — skipping installer build. Install with: winget install JRSoftware.InnoSetup' -ForegroundColor Yellow
}

Write-Host ''
Write-Host "=== RefFlow v$Version Packaging Summary ===" -ForegroundColor Green
$Outputs = @($StandaloneExe, $PortableZip)
if ($InstallerBuilt) {
    $Outputs += $SetupExe
}
foreach ($Path in $Outputs) {
    if (Test-Path -LiteralPath $Path) {
        $Info = Get-Item -LiteralPath $Path
        $SizeMB = '{0:N2}' -f ($Info.Length / 1MB)
        Write-Host ("  {0}  ({1} MB)" -f $Info.FullName, $SizeMB)
    }
}
