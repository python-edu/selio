$ErrorActionPreference = 'Stop'
$destination = Join-Path $env:LOCALAPPDATA 'Programs\Selio'
$launcher = Join-Path $destination 'selio-launcher.exe'
Get-Process selio-launcher -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $launcher } | Stop-Process
foreach ($item in @(@{Folder='Programs'; Name='Selio.lnk'}, @{Folder='Startup'; Name='Selio Hotkey.lnk'})) {
    $path = Join-Path ([Environment]::GetFolderPath($item.Folder)) $item.Name
    if (Test-Path $path) { Remove-Item $path }
}
foreach ($name in @('selio.exe', 'selio-launcher.exe')) {
    $path = Join-Path $destination $name
    if (Test-Path $path) { Remove-Item $path }
}
Write-Host 'Selio removed. Configuration and password store preserved.'
