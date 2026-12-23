$ErrorActionPreference = 'Stop'
$destination = Join-Path $env:LOCALAPPDATA 'Programs\Selio'
$launcher = Join-Path $destination 'selio-launcher.exe'
$source = Join-Path $PSScriptRoot 'target\release'
foreach ($name in @('selio.exe', 'selio-launcher.exe')) {
    if (-not (Test-Path (Join-Path $source $name))) { throw "Run cargo build --release first: missing $name" }
}
Get-Process selio-launcher -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $launcher } | Stop-Process
New-Item -ItemType Directory -Force $destination | Out-Null
foreach ($name in @('selio.exe', 'selio-launcher.exe')) {
    Copy-Item (Join-Path $source $name) $destination -Force
}
$shell = New-Object -ComObject WScript.Shell
foreach ($item in @(@{Folder='Programs'; Name='Selio.lnk'; Args=''}, @{Folder='Startup'; Name='Selio Hotkey.lnk'; Args='--hotkey'})) {
    $folder = [Environment]::GetFolderPath($item.Folder)
    $shortcut = $shell.CreateShortcut((Join-Path $folder $item.Name))
    $shortcut.TargetPath = $launcher
    $shortcut.Arguments = $item.Args
    $shortcut.WorkingDirectory = $HOME
    $shortcut.Save()
}
Start-Process -FilePath $launcher -ArgumentList '--hotkey' -WorkingDirectory $HOME
Write-Host 'Selio installed. Alt+P opens passwords. Check for any shortcut registration error.'
