@echo off
cd /d "%~dp0"
if not exist "target\release\codex-quota-ball.exe" (
    cargo build --release
    if errorlevel 1 exit /b 1
)
start "" "target\release\codex-quota-ball.exe"
