# Build both x86-64 Windows packages from a clean commit.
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
    $commit = git rev-parse HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Cannot determine commit.' }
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
} finally {
    if ($stage -and (Test-Path -LiteralPath $stage)) { Remove-Item -LiteralPath $stage -Recurse -Force }
    Pop-Location
}
