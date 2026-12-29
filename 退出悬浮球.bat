@echo off
rem Stop the Codex quota ball: graceful close first, force as fallback.
taskkill /IM codex-quota-ball.exe >nul 2>&1
timeout /t 1 /nobreak >nul
taskkill /IM codex-quota-ball.exe /F >nul 2>&1
