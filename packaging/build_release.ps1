# Build optimized Simage release binary and package portable ZIP + Windows integration scripts
$ErrorActionPreference = "Stop"

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$version = "0.3.1"
$distDir = Join-Path $repoRoot "dist\Simage-v$version-win64"
$zipPath = Join-Path $repoRoot "dist\Simage-v$version-win64.zip"

Push-Location $repoRoot
try {
    Write-Host "[1/3] Building Simage v$version (release)..." -ForegroundColor Cyan
    cargo +stable-x86_64-pc-windows-gnu build --release
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    Write-Host "[2/3] Assembling portable package in $distDir..." -ForegroundColor Cyan
    if (Test-Path $distDir) { Remove-Item -Recurse -Force $distDir }
    New-Item -ItemType Directory -Path $distDir -Force | Out-Null

    Copy-Item (Join-Path $repoRoot "target\release\simage.exe") $distDir
    Copy-Item (Join-Path $repoRoot "README.md") $distDir
    Copy-Item (Join-Path $PSScriptRoot "register_associations.ps1") $distDir
    Copy-Item (Join-Path $PSScriptRoot "unregister_associations.ps1") $distDir

    Write-Host "[3/3] Creating ZIP archive: $zipPath..." -ForegroundColor Cyan
    if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
    Compress-Archive -Path "$distDir\*" -DestinationPath $zipPath

    Write-Host "Release package ready: $zipPath" -ForegroundColor Green
} finally {
    Pop-Location
}
