# Local helper, not a script extracted from the downloaded archive.
$ErrorActionPreference = 'Stop'
$stage = $env:SELIO_UPDATE_STAGE
$destination = Join-Path $env:LOCALAPPDATA 'Programs\Selio'
$installed = Join-Path $destination 'selio.exe'
$launcher = Join-Path $destination 'selio-launcher.exe'
$work = Join-Path $destination ('.update-' + [Guid]::NewGuid().ToString('N'))
$started = $false
$replaced = @()
$lock = $null
$keepBackup = $false
$message = 'Update failed. Close all Selio windows and wait for password clipboard expiry, then retry.'
try {
    $old = Get-Process -Id ([int]$env:SELIO_UPDATE_PID) -ErrorAction SilentlyContinue
    if ($old -and $old.Path -eq $installed -and -not $old.WaitForExit(30000)) { throw 'Selio did not exit.' }
    $lock = [IO.File]::Open((Join-Path $destination '.update.lock'), 'OpenOrCreate', 'ReadWrite', 'None')
    if (Get-Process selio -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $installed }) {
        throw 'Selio executable is still in use.'
    }
    New-Item -ItemType Directory -Path $work | Out-Null
    $names = @('selio.exe', 'selio-launcher.exe')
    foreach ($name in $names) {
        Copy-Item -LiteralPath (Join-Path $stage $name) -Destination (Join-Path $work $name)
    }
    # Stop only the launcher belonging to this installation.
    $listeners = @(Get-Process selio-launcher -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $launcher })
    $started = $true
    if ($listeners.Count) {
        $listeners | Stop-Process -ErrorAction Stop
        $listeners | Wait-Process -Timeout 15 -ErrorAction SilentlyContinue
    }
    foreach ($name in $names) {
        [IO.File]::Replace((Join-Path $work $name), (Join-Path $destination $name), (Join-Path $work ($name + '.old')))
        $replaced += $name
    }
    $message = 'Selio updated. Reopen Selio or press Alt+P.'
} catch {
    foreach ($name in $replaced) {
        try {
            [IO.File]::Replace((Join-Path $work ($name + '.old')), (Join-Path $destination $name), $null)
        } catch { $keepBackup = $true }
    }
    if ($keepBackup) { $message = "Update rollback incomplete. Backups: $work" }
} finally {
    if ($started) {
        try { Start-Process -FilePath $launcher -ArgumentList '--hotkey' -WorkingDirectory $HOME }
        catch { $message += ' Alt+P could not be restarted; sign out and back in.' }
    }
    if ($lock) { $lock.Dispose() }
    if (-not $keepBackup -and (Test-Path -LiteralPath $work)) { Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue }
    Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
}
Add-Type -AssemblyName System.Windows.Forms
[void][System.Windows.Forms.MessageBox]::Show($message, 'Selio Update')
