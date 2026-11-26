# Start / stop / restart the Glance dev shell for local verification.
#
#   .\scripts\dev.ps1 stop
#   .\scripts\dev.ps1 start -Top -Material blur -LogLevel debug
#   .\scripts\dev.ps1 restart -Material acrylic
#   .\scripts\dev.ps1 status
#
# `-Top` pins the widgets on top instead of at the bottom of the z-order, which
# is the only way to screenshot them while a full-screen window covers the
# desktop.

param(
    [ValidateSet("start", "stop", "restart", "status")]
    [string]$Action = "status",
    [switch]$Top,
    [string]$Material = "",
    [string]$LogLevel = "glance_lib=debug,info",
    [int]$TimeoutSeconds = 180
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$logPointer = Join-Path $env:TEMP "glance-dev.current"
$diagPath = Join-Path $env:LOCALAPPDATA "Glance\diag.json"

function Get-CurrentLog {
    if (Test-Path $logPointer) {
        $path = (Get-Content $logPointer -Raw).Trim()
        if ($path -and (Test-Path $path)) { return $path }
    }
    return (Join-Path $env:TEMP "glance-dev.log")
}

function Stop-Glance {
    $listeners = Get-NetTCPConnection -LocalPort 1420 -State Listen -ErrorAction SilentlyContinue
    foreach ($listener in $listeners) {
        Stop-Process -Id $listener.OwningProcess -Force -ErrorAction SilentlyContinue
    }
    Get-Process glance -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue

    $deadline = (Get-Date).AddSeconds(25)
    while ((Get-Date) -lt $deadline) {
        $busy = Get-NetTCPConnection -LocalPort 1420 -State Listen -ErrorAction SilentlyContinue
        $alive = Get-Process glance -ErrorAction SilentlyContinue
        if (-not $busy -and -not $alive) { break }
        Start-Sleep -Milliseconds 300
    }
    # The previous `cmd /c pnpm ... > log` wrapper holds the log handle for a
    # moment after its children die; a fresh log file per run avoids the clash.
    Start-Sleep -Milliseconds 800
    Write-Output "stopped"
}

function Show-Status {
    $procs = Get-Process glance -ErrorAction SilentlyContinue
    $busy = Get-NetTCPConnection -LocalPort 1420 -State Listen -ErrorAction SilentlyContinue
    Write-Output ("glance: {0}   vite:1420 {1}" -f `
        $(if ($procs) { ($procs | ForEach-Object { $_.Id }) -join "," } else { "down" }), `
        $(if ($busy) { "listening" } else { "down" }))

    if (Test-Path $diagPath) {
        $age = [math]::Round(((Get-Date) - (Get-Item $diagPath).LastWriteTime).TotalSeconds, 1)
        $json = Get-Content $diagPath -Raw -Encoding UTF8 | ConvertFrom-Json
        Write-Output ("diag age: {0}s   mode={1}   material={2}   onTop={3}" -f `
            $age, $json.mode, $json.material.actual, $json.debugOnTop)
        foreach ($window in ($json.windows | Sort-Object { [int]$_.facts.zIndex })) {
            Write-Output ("  {0,-22} z={1,3}/{2} topmost={3,-5} noActivate={4,-5} visible={5}" -f `
                $window.label, $window.facts.zIndex, $window.facts.zTotal, `
                $window.facts.topmost, $window.facts.noActivate, $window.facts.visible)
        }
    } else {
        Write-Output "diag: not written (is GLANCE_DIAG set?)"
    }
}

function Start-Glance {
    Stop-Glance | Out-Null
    Remove-Item $diagPath -ErrorAction SilentlyContinue

    $logPath = Join-Path $env:TEMP ("glance-dev-" + (Get-Date -Format "yyyyMMdd-HHmmss") + ".log")
    Set-Content -Path $logPointer -Value $logPath -Encoding UTF8
    Remove-Item $logPath -ErrorAction SilentlyContinue

    $env:GLANCE_DIAG = "1"
    $env:GLANCE_LOG = $LogLevel
    if ($Top) { $env:GLANCE_ON_TOP = "1" } else { Remove-Item Env:GLANCE_ON_TOP -ErrorAction SilentlyContinue }
    if ($Material) { $env:GLANCE_MATERIAL = $Material } else { Remove-Item Env:GLANCE_MATERIAL -ErrorAction SilentlyContinue }

    Start-Process -FilePath "cmd.exe" `
        -ArgumentList '/c', "pnpm tauri dev > `"$logPath`" 2>&1" `
        -WorkingDirectory $root -WindowStyle Hidden | Out-Null

    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
        if ((Test-Path $diagPath) -and ((Get-Date) - (Get-Item $diagPath).LastWriteTime).TotalSeconds -lt 6) {
            Write-Output "ready"
            return
        }
        $log = if (Test-Path $logPath) { Get-Content $logPath -Raw -Encoding UTF8 } else { "" }
        if ($log -match "error(\[|:)") {
            Write-Output "FAILED - see $logPath"
            Get-Content $logPath -Tail 12 -Encoding UTF8
            return
        }
    }
    Write-Output "TIMEOUT after ${TimeoutSeconds}s - see $logPath"
    Get-Content $logPath -Tail 12 -Encoding UTF8
}
switch ($Action) {
    "stop" { Stop-Glance }
    "start" { Start-Glance }
    "restart" { Start-Glance }
    "status" { Show-Status }
}
