@echo off
cd /d "%~dp0"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0stop_quota_debug.ps1"
start "Codex Quota Ball" pythonw.exe "%~dp0quota_ball.py"
