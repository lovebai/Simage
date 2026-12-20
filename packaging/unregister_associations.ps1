# Unregister Simage Windows Explorer Context Menu & File Associations (Current User)
$ErrorActionPreference = "SilentlyContinue"

$keys = @(
    "HKCU:\Software\Classes\Simage.Image",
    "HKCU:\Software\Classes\Applications\simage.exe",
    "HKCU:\Software\Classes\SystemFileAssociations\image\shell\Simage",
    "HKCU:\Software\Classes\Directory\shell\Simage",
    "HKCU:\Software\Simage"
)

foreach ($k in $keys) {
    if (Test-Path $k) {
        Remove-Item -Path $k -Recurse -Force
    }
}

Remove-ItemProperty -Path "HKCU:\Software\RegisteredApplications" -Name "Simage" -Force
Write-Host "Simage Windows context menu & file associations removed." -ForegroundColor Green
