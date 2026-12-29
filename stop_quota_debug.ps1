$lockPaths = @(
    (Join-Path $env:APPDATA "Codex Quota Ball\codex-quota-ball.lock"),
    (Join-Path $env:LOCALAPPDATA "Codex Quota Ball\codex-quota-ball.lock")
)

foreach ($lockPath in $lockPaths) {
    if (-not (Test-Path -LiteralPath $lockPath)) { continue }
    $oldPid = Get-Content -LiteralPath $lockPath -TotalCount 1 -ErrorAction SilentlyContinue
    if ($oldPid -match '^\d+$') {
        $oldProcess = Get-Process -Id ([int]$oldPid) -ErrorAction SilentlyContinue
        if ($oldProcess -and $oldProcess.ProcessName -in @("python", "pythonw")) {
            Stop-Process -Id ([int]$oldPid) -Force -ErrorAction SilentlyContinue
        }
    }
    Remove-Item -LiteralPath $lockPath -Force -ErrorAction SilentlyContinue
}

$patterns = @("qt_quota_ball.py", "quota_ball.py")
try {
    $processes = @(Get-CimInstance Win32_Process -ErrorAction Stop |
        Where-Object { $_.Name -in @("python.exe", "pythonw.exe") -and $_.CommandLine })
} catch {
    $processes = @()
}

foreach ($process in $processes) {
    $matches = $false
    foreach ($pattern in $patterns) {
        if ($process.CommandLine -like "*$pattern*") {
            $matches = $true
        }
    }
    if ($matches -and $process.ProcessId -ne $PID) {
        Stop-Process -Id $process.ProcessId -Force -ErrorAction SilentlyContinue
    }
}
