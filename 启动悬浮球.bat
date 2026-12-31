@echo off
rem Launch the Codex quota ball (window closes instantly).
rem NOTE: double-clicking the exe directly also works and shows
rem NO console window at all (GUI subsystem since v2.1).
rem This bat is only a fallback launcher with a basic check.
rem Uses findstr (not find) to avoid GNU tool PATH clashes.
setlocal
cd /d "%~dp0"

if not exist "codex-quota-ball.exe" exit /b 1

tasklist /FI "IMAGENAME eq codex-quota-ball.exe" 2>nul | findstr /I "codex-quota-ball" >nul
if not errorlevel 1 exit /b 0

start "" "%~dp0codex-quota-ball.exe"
endlocal
exit /b 0
