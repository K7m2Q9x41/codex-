@echo off
cd /d "%~dp0"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0stop_quota_debug.ps1"
start "Codex Quota Ball Qt" "%~dp0.qt-venv\Scripts\pythonw.exe" "%~dp0qt_quota_ball.py"
