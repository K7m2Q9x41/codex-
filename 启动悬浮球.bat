@echo off
rem Launch the Codex quota ball with status checks.
rem NOTE: uses findstr (not find) and ping (not timeout) to avoid
rem name clashes with GNU tools present in some PATH setups.
setlocal
title Codex Quota Ball - Launcher
cd /d "%~dp0"

if not exist "codex-quota-ball.exe" (
    echo ==============================================
    echo   codex-quota-ball.exe NOT FOUND here.
    echo   Run "打包悬浮球.bat" first to build it.
    echo ==============================================
    echo.
    pause
    exit /b 1
)

tasklist /FI "IMAGENAME eq codex-quota-ball.exe" 2>nul | findstr /I "codex-quota-ball" >nul
if not errorlevel 1 (
    echo Codex Quota Ball is ALREADY RUNNING.
    echo Nothing to do. Press any key to close.
    pause >nul
    exit /b 0
)

start "" "%~dp0codex-quota-ball.exe"

rem Give it a moment, then confirm it is alive.
ping -n 2 127.0.0.1 >nul
tasklist /FI "IMAGENAME eq codex-quota-ball.exe" 2>nul | findstr /I "codex-quota-ball" >nul
if errorlevel 1 (
    echo ==============================================
    echo   [X] FAILED to start. Check the exe or config.
    echo ==============================================
    echo.
    pause
    exit /b 1
)

echo [OK] Codex Quota Ball started. You can close this window.
ping -n 3 127.0.0.1 >nul
endlocal
