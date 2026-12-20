# Register Simage Windows Explorer Context Menu & Image File Associations (Current User, no Admin needed)
param(
    [string]$ExePath = ""
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($ExePath)) {
    $candidates = @(
        (Join-Path $PSScriptRoot "simage.exe"),
        (Join-Path $PSScriptRoot "..\target\release\simage.exe"),
        (Join-Path $PSScriptRoot "..\target\debug\simage.exe")
    )
    foreach ($c in $candidates) {
        if (Test-Path $c) {
            $ExePath = (Resolve-Path $c).Path
            break
        }
    }
}

if (-not (Test-Path $ExePath)) {
    Write-Error "simage.exe not found. Please build release first or pass -ExePath."
    exit 1
}

Write-Host "Registering Simage from: $ExePath" -ForegroundColor Cyan
& $ExePath --register
Write-Host "Done! Right-click any image or folder -> 'Open with Simage', or choose Simage in Windows Default Apps." -ForegroundColor Green
