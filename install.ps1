param([switch]$PasswordEdit, [switch]$Binary)
$ErrorActionPreference = 'Stop'
$destination = Join-Path $env:LOCALAPPDATA 'Programs\Selio'
$launcher = Join-Path $destination 'selio-launcher.exe'
if ($Binary) {
    if ($PasswordEdit) { throw 'Choose the desired binary package instead of -PasswordEdit.' }
    $source = $PSScriptRoot
} else {
    if (Test-Path -LiteralPath (Join-Path $PSScriptRoot '.git') -PathType Leaf) {
        throw 'Install from the primary checkout, not a linked worktree.'
    }
    # Always build the selected variant; do not install a stale feature build.
    Push-Location $PSScriptRoot
    try {
        $cargoArgs = @('build', '--locked', '--release', '--target-dir', 'target', '--no-default-features')
        if ($PasswordEdit) { $cargoArgs += @('--features', 'password-edit') }
        & cargo @cargoArgs
        if ($LASTEXITCODE -ne 0) { throw 'Selio build failed.' }
    } finally { Pop-Location }
    $source = Join-Path $PSScriptRoot 'target\release'
}
foreach ($name in @('selio.exe', 'selio-launcher.exe')) {
    if (-not (Test-Path (Join-Path $source $name))) { throw "Missing executable: $name" }
}
# An open picker or clipboard-owner process can lock the installed executable.
# Do not terminate an operation or disable the launcher before reporting this.
$installed = Join-Path $destination 'selio.exe'
if (Get-Process selio -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $installed }) {
    throw 'Close Selio, copy non-secret text to the clipboard or wait for password clipboard expiry, then retry installation.'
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
# The read-only executable makes this a no-op. Full builds initialize
# native Gopass defaults once, not on every installation.
& $installed --initialize-password-defaults
if ($LASTEXITCODE -ne 0) { Write-Warning 'Gopass defaults could not be verified; see Passwords / Settings / Manager.' }
Start-Process -FilePath $launcher -ArgumentList '--hotkey' -WorkingDirectory $HOME
Write-Host 'Selio installed. Alt+P opens passwords; Alt+F opens files; Alt+A opens applications; Alt+D opens running apps. Optional Alt+O copies files when Set / Global file chooser / Selio (clipboard) is enabled. Check for any shortcut registration error.'
