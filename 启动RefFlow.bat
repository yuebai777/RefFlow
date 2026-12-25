@echo off
chcp 65001 >nul
rem ============================================
rem  RefFlow v2.0 一键启动脚本（仅使用当前工作区）
rem  启动顺序：Rust + GPUI Release 版 -> Rust + GPUI Debug 版
rem ============================================
title RefFlow - 一键启动
cd /d "%~dp0"

set "APP_EXE="
set "LAUNCH_MODE="

rem 1. 优先启动 Rust + GPUI Release 版
if exist "%~dp0target\release\refflow.exe" (
    set "APP_EXE=%~dp0target\release\refflow.exe"
    set "LAUNCH_MODE=Rust + GPUI Release 版"
)

rem 2. 其次启动 Rust + GPUI Debug 版
if not defined APP_EXE if exist "%~dp0target\debug\refflow.exe" (
    set "APP_EXE=%~dp0target\debug\refflow.exe"
    set "LAUNCH_MODE=Rust + GPUI Debug 版"
)

rem 3. 工作区内没有可运行文件
if not defined APP_EXE (
    echo [错误] 当前工作区内没有找到 RefFlow 的可执行文件。
    echo.
    echo 请在项目根目录运行以下命令构建 Rust + GPUI 版本：
    echo   cargo build --release
    echo.
    echo 构建完成后重新运行本脚本，或直接运行：
    echo   cargo run --release
    pause
    exit /b 1
)

start "" "%APP_EXE%"
echo 正在启动 RefFlow（%LAUNCH_MODE%）...
timeout /t 1 >nul
exit /b 0
