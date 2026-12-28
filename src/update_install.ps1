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
$status = 'failed'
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
    $status = 'ok'
    $message = 'Selio updated. Reopen Selio or press Alt+P / Alt+F.'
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
        catch {
            if ($status -eq 'ok') { $status = 'hotkey' }
            $message += ' The shortcut listener could not be restarted; sign out and back in.'
        }
    }
    if ($lock) { $lock.Dispose() }
    if (-not $keepBackup -and (Test-Path -LiteralPath $work)) { Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue }
    Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
}
# Restart the installed GUI without a console. It checks its own compiled version
# before displaying the green confirmation. On a successful rollback the old GUI
# reports failure instead. Do not execute a partly restored installation.
$version = $env:SELIO_UPDATE_VERSION
if (-not $keepBackup -and $version -match '^[0-9]+\.[0-9]+\.[0-9]+$') {
    try {
        $info = New-Object System.Diagnostics.ProcessStartInfo
        $info.FileName = $installed
        $info.Arguments = "--foreground --update-result $status $version"
        $info.WorkingDirectory = $HOME
        $info.UseShellExecute = $false
        $info.CreateNoWindow = $true
        [void][System.Diagnostics.Process]::Start($info)
        exit 0
    } catch { $message += ' Could not restart Selio automatically.' }
}
# Native fallback if the GUI cannot be restarted. Keep a privacy-safe diagnostic.
try {
    $logDir = Join-Path $env:APPDATA 'selio'
    New-Item -ItemType Directory -Force $logDir | Out-Null
    Add-Content -LiteralPath (Join-Path $logDir 'selio.log') -Value 'Update requires manual attention.'
} catch {}
Add-Type -AssemblyName System.Windows.Forms
[void][System.Windows.Forms.MessageBox]::Show($message, 'Selio Update')
