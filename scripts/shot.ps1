# Screenshots a demo screen in headless Edge: scripts\shot.ps1 -Screen start [-Theme light|dark]
param(
    [Parameter(Mandatory)][string]$Screen,
    [ValidateSet("light", "dark")][string]$Theme = "light",
    [int]$Width = 1000,
    [int]$Height = 720
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$edge = "C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
$port = 1420

function Test-Listening {
    [bool](Get-NetTCPConnection -State Listen -LocalPort $port -ErrorAction SilentlyContinue)
}

$vite = $null
# Its own profile, so an Edge that is already open is neither used nor changed.
$userData = Join-Path ([IO.Path]::GetTempPath()) "filesync-shot-$([guid]::NewGuid())"
try {
    if (-not (Test-Listening)) {
        $vite = Start-Process -FilePath "cmd.exe" -ArgumentList "/c", "npx vite --port $port" `
            -WorkingDirectory $root -WindowStyle Hidden -PassThru
        $deadline = (Get-Date).AddSeconds(60)
        while (-not (Test-Listening)) {
            if ((Get-Date) -gt $deadline) { throw "vite did not start on port $port" }
            Start-Sleep -Milliseconds 300
        }
    }
    $shots = Join-Path $root "shots"
    New-Item -ItemType Directory -Force $shots | Out-Null
    $out = Join-Path $shots "$Screen-$Theme.png"
    Remove-Item $out -ErrorAction SilentlyContinue
    & $edge --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1 --virtual-time-budget=4000 `
        --force-prefers-reduced-motion --no-first-run "--user-data-dir=$userData" `
        "--window-size=$Width,$Height" "--screenshot=$out" `
        "http://localhost:$port/?demo=$Screen&theme=$Theme" | Out-Null
    $deadline = (Get-Date).AddSeconds(15)
    while (-not (Test-Path $out)) {
        if ((Get-Date) -gt $deadline) { throw "Edge wrote no screenshot" }
        Start-Sleep -Milliseconds 200
    }
    Write-Host "Wrote $out"
}
finally {
    # Only the tree this script started; a server that was already up stays.
    if ($vite) { & taskkill.exe /PID $vite.Id /T /F | Out-Null }
    # Edge's processes can hold the profile for a moment after the shot.
    for ($i = 0; (Test-Path $userData) -and $i -lt 25; $i++) {
        Remove-Item $userData -Recurse -Force -ErrorAction SilentlyContinue
        if (Test-Path $userData) { Start-Sleep -Milliseconds 200 }
    }
    if (Test-Path $userData) { Write-Warning "Couldn't delete $userData" }
}
