@echo off
rem One-click release packaging for the Codex quota ball.
rem Usage: double-click this file, or run from a terminal.
setlocal enabledelayedexpansion
title Codex Quota Ball - Package Builder
cd /d "%~dp0"

echo ==============================================
echo   Codex Quota Ball - Build ^& Package
echo ==============================================
echo.
echo [1/4] Building release exe (cargo build --release)...
echo       First build may take a few minutes, please wait...
echo.
cargo build --release
if errorlevel 1 (
    echo.
    echo ==============================================
    echo   [X] BUILD FAILED! Check the errors above.
    echo ==============================================
    echo.
    pause
    exit /b 1
)
echo.
echo       [OK] Build succeeded.
echo.

echo [2/4] Stopping the running ball (file would be locked)...
taskkill /im codex-quota-ball.exe /f >nul 2>&1
ping -n 2 127.0.0.1 >nul
echo       [OK] Done.
echo.

echo [3/4] Copying exe to project root...
copy /y "target\release\codex-quota-ball.exe" "codex-quota-ball.exe" >nul
if errorlevel 1 (
    echo.
    echo ==============================================
    echo   [X] COPY FAILED!
    echo ==============================================
    echo.
    pause
    exit /b 1
)
for %%F in ("codex-quota-ball.exe") do set "SIZE=%%~zF"
set /a SIZEMB=SIZE/1048576
echo       [OK] Done. Size: about !SIZEMB! MB
echo.

echo [4/4] Package finished.
echo ==============================================
echo   [OK] PACKAGED SUCCESSFULLY
echo   Output: %~dp0codex-quota-ball.exe
echo ==============================================
echo.
echo Start the ball now? Press Y to start / N to skip.
choice /c YN /n >nul
if errorlevel 2 goto :done
start "" "%~dp0codex-quota-ball.exe"
echo.
echo       [OK] Ball started!

:done
echo.
echo Press any key to close this window...
pause >nul
endlocal
