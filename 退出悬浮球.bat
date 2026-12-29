@echo off
rem Stop the Codex quota ball: graceful close first, force as fallback.
rem NOTE: ping (not timeout) to avoid GNU timeout name clashes in some PATHs.
taskkill /IM codex-quota-ball.exe >nul 2>&1
ping -n 2 127.0.0.1 >nul
taskkill /IM codex-quota-ball.exe /F >nul 2>&1
echo Codex Quota Ball stopped.
