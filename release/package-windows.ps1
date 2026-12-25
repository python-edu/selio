# Build both x86-64 Windows packages from a clean commit.
param([switch]$Upload)
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
$stage = $null
try {
    if (-not [Environment]::Is64BitOperatingSystem) { throw 'Build on 64-bit Windows.' }
    $status = git status --porcelain
    if ($LASTEXITCODE -ne 0 -or $status) { throw 'Commit changes before packaging.' }
    $match = @(Select-String -Path Cargo.toml -Pattern '^version = "([0-9][0-9.]*)"$')
    if ($match.Count -ne 1) { throw 'Cannot determine version.' }
    $version = $match[0].Matches[0].Groups[1].Value
    if ($version -notmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$') { throw 'Invalid version.' }
    $commit = git rev-parse HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Cannot determine commit.' }
    if ($Upload) {
        $remoteMain = @(git ls-remote --exit-code origin refs/heads/main)
        if ($LASTEXITCODE -ne 0 -or $remoteMain.Count -ne 1 -or ($remoteMain[0] -split '\s+')[0] -ne $commit) {
            throw 'HEAD must match origin main before uploading.'
        }
        cargo test --locked
        if ($LASTEXITCODE -ne 0) { throw 'Tests failed.' }
        cargo test --locked --features password-edit
        if ($LASTEXITCODE -ne 0) { throw 'Feature tests failed.' }
    }
    $out = Join-Path (Get-Location).Path "dist\v$version"
    New-Item -ItemType Directory -Force $out | Out-Null
    $stage = Join-Path $out ('.package-' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory $stage | Out-Null
    foreach ($variant in @('readonly', 'password-edit')) {
        $cargoArgs = @('build', '--locked', '--release', '--no-default-features', '--target-dir', 'target/package', '--target', 'x86_64-pc-windows-msvc')
        if ($variant -eq 'password-edit') { $cargoArgs += @('--features', 'password-edit') }
        & cargo @cargoArgs
        if ($LASTEXITCODE -ne 0) { throw 'Selio build failed.' }
        $source = 'target\package\x86_64-pc-windows-msvc\release'
        foreach ($name in @('selio.exe', 'selio-launcher.exe')) {
            Copy-Item (Join-Path $source $name) $stage -Force
        }
        Copy-Item install.ps1, uninstall.ps1 $stage -Force
        @("version=$version", "commit=$commit", 'platform=windows-x86_64', "variant=$variant") |
            Set-Content -Encoding ascii (Join-Path $stage 'RELEASE.txt')
        $archive = Join-Path $out "selio-windows-x86_64-$variant.zip"
        Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $archive -Force
        Write-Host $archive
    }
    if ($Upload) {
        $remote = ".build-v$version-$commit"
        $incoming = ssh mygit "set -eu; cd ~/selio/releases; mkdir -p '$remote'; mktemp -d '$remote/.windows.XXXXXX'"
        if ($LASTEXITCODE -ne 0 -or -not $incoming -or $incoming -notmatch ('^' + [regex]::Escape($remote) + '/\.windows\.[a-zA-Z0-9]+$')) {
            throw 'Could not reserve remote staging directory.'
        }
        scp (Join-Path "dist\v$version" 'selio-windows-x86_64-readonly.zip') (Join-Path "dist\v$version" 'selio-windows-x86_64-password-edit.zip') "mygit:selio/releases/$incoming/"
        if ($LASTEXITCODE -ne 0) { throw 'Upload failed.' }
        ssh mygit "set -eu; cd ~/selio/releases; test ! -e '$remote/windows'; mv -Tn '$incoming' '$remote/windows'; test ! -e '$incoming'"
        if ($LASTEXITCODE -ne 0) { throw 'Remote staging failed (possibly already uploaded).' }
        Write-Host "Windows packages ready on mygit: $remote/windows"
    }
} finally {
    if ($stage -and (Test-Path -LiteralPath $stage)) { Remove-Item -LiteralPath $stage -Recurse -Force }
    Pop-Location
}
