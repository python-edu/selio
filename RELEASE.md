# Selio v0.2.0 — release and manual updates

The first binary release targets x86-64 Linux (built on Debian 13) and x86-64 Windows (MSVC). Each has a readonly variant and a password-edit variant. Install the package for the correct platform and variant. The target machine needs the usual OS runtime libraries, a supported font and Pass/Gopass with working keys for password features. Rust, Cargo and Git are unnecessary for binary installation.

## 1. Commit the release tooling on Legion

After applying the release tooling patch:

```sh
cd ~/selio
sh tests/install-linux.sh
git diff --check
git add .gitignore ARCHITECTURE.md BUILD.md CHANGELOG.md PROJECT_STATUS.md README.md REQUIREMENTS.md RELEASE.md install.sh install.ps1 release tests/install-linux.sh
git diff --cached --check
git commit -m "Finalize Selio v0.2.0 binary distribution"
git push origin main
```

The already tested application commit is 9619806; this commit adds packaging and documentation. Both builders must use the same new clean commit.

## 2. Package natively on each platform

On Legion:

```sh
cd ~/selio
cargo test --locked && cargo test --locked --features password-edit &&
sh release/package-linux.sh
```

On Windows (PowerShell):

```powershell
Set-Location "$HOME\selio"
git pull --ff-only origin main
if ($LASTEXITCODE -ne 0) { throw 'Git pull failed' }
cargo test --locked
if ($LASTEXITCODE -ne 0) { throw 'Tests failed' }
cargo test --locked --features password-edit
if ($LASTEXITCODE -ne 0) { throw 'Feature tests failed' }
powershell -NoProfile -ExecutionPolicy Bypass -File .\release\package-windows.ps1
if ($LASTEXITCODE -ne 0) { throw 'Packaging failed' }
```

Both package scripts use a separate Cargo target directory under target/package and the locked dependency versions. The output under dist/v0.2.0 is ignored by Git. Packages contain only executables, installers, uninstallers and RELEASE.txt (version, commit, platform and variant). No user configuration, credentials or password store files are included.

Before publication, install from the local archives. For example, on Legion:

```sh
cd ~/selio/dist/v0.2.0
mkdir -p check-password-edit
tar -xzf selio-linux-x86_64-password-edit.tar.gz -C check-password-edit &&
sh check-password-edit/install.sh --binary
```

On Windows:

```powershell
Set-Location "$HOME\selio\dist\v0.2.0"
Expand-Archive selio-windows-x86_64-password-edit.zip -DestinationPath .\check-password-edit -Force
powershell -NoProfile -ExecutionPolicy Bypass -File .\check-password-edit\install.ps1 -Binary
```

Repeat with the readonly archive in a separate check-readonly directory. Close Selio before switching variants. Verify menu, Alt+P, search/copy, file search, preserved settings, uninstall/reinstall and the presence or absence of Manage passwords. Use a disposable store to check editing and generation. Restore your preferred variant at the end. Do not tag if these checks fail.

## 3. Gather the Windows archives via SSH

On Windows:

```powershell
Set-Location "$HOME\selio"
ssh mygit "mkdir -p ~/selio/releases/.upload-v0.2.0"
if ($LASTEXITCODE -ne 0) { throw 'SSH failed' }
scp .\dist\v0.2.0\selio-windows-x86_64-readonly.zip .\dist\v0.2.0\selio-windows-x86_64-password-edit.zip mygit:selio/releases/.upload-v0.2.0/
if ($LASTEXITCODE -ne 0) { throw 'Upload failed' }
```

On Legion (requires unzip and the existing OpenSSH client):

```sh
cd ~/selio
scp mygit:selio/releases/.upload-v0.2.0/selio-windows-x86_64-readonly.zip \
    mygit:selio/releases/.upload-v0.2.0/selio-windows-x86_64-password-edit.zip \
    dist/v0.2.0/
```

## 4. Tag and publish after verification

On Legion:

```sh
cd ~/selio
git status --short
git tag -a v0.2.0 -m "Selio v0.2.0" &&
git push origin v0.2.0 &&
sh release/publish.sh
```

The script verifies the four packages were built from the tagged commit, creates SHA256SUMS and latest.toml, uploads to a temporary directory on mygit, checks the transferred archives and publishes the version directory and latest pointer. It refuses to overwrite an existing version. If a transfer fails, inspect the remote .incoming directories before retrying. If the version directory exists but latest.toml was not updated, inspect and verify its SHA256SUMS before manually restoring the pointer from the version directory. Use a new version for subsequent releases.

After successful publication verify and start development:

```sh
ssh mygit 'cd ~/selio/releases/v0.2.0 && sha256sum -c SHA256SUMS && cat ../latest.toml' &&
git switch -c develop &&
git push -u origin develop
```

The server layout:

```text
~/selio/
  selio.git/
  releases/
    latest.toml
    v0.2.0/
      selio-linux-x86_64-readonly.tar.gz
      selio-linux-x86_64-password-edit.tar.gz
      selio-windows-x86_64-readonly.zip
      selio-windows-x86_64-password-edit.zip
      SHA256SUMS
      latest.toml
```

The temporary .upload-v0.2.0 directory can be removed after successful verification. Keep main and its release tags for stable versions, develop for work in progress. For later releases update Cargo.toml and Cargo.lock together and use the new version tag and directory.

## 5. Install or update without building

Download over SSH from the trusted mygit server. Verify its SSH host key on first connection. Checksums detect damaged or inconsistent transfers. They are authenticated here by the trusted SSH connection and server account; they are not independent digital signatures. Always close Selio before installing. Select the readonly filename to omit editing.

### Linux, full variant

```sh
mkdir -p ~/selio-download/v0.2.0 && cd ~/selio-download/v0.2.0
name=selio-linux-x86_64-password-edit.tar.gz
scp "mygit:selio/releases/v0.2.0/$name" mygit:selio/releases/v0.2.0/SHA256SUMS . &&
(grep -F "  $name" SHA256SUMS | sha256sum -c -)
```

Only after a successful checksum verification, in the same directory:

```sh
mkdir -p password-edit
tar -xzf "$name" -C password-edit &&
sh password-edit/install.sh --binary
```

The executable is installed at ~/.local/bin/selio. Configure Alt+P as described in README.md. For removal use `sh password-edit/uninstall.sh`. For the readonly variant, use the readonly archive and a separate extraction directory.

### Windows, full variant

```powershell
New-Item -ItemType Directory -Force "$HOME\selio-download\v0.2.0" | Out-Null
Set-Location "$HOME\selio-download\v0.2.0"
$name = 'selio-windows-x86_64-password-edit.zip'
scp "mygit:selio/releases/v0.2.0/$name" mygit:selio/releases/v0.2.0/SHA256SUMS .
if ($LASTEXITCODE -ne 0) { throw 'Download failed' }
$expected = @(Get-Content SHA256SUMS | Where-Object { $_ -match ('^[a-fA-F0-9]{64}  ' + [regex]::Escape($name) + '$') })
if ($expected.Count -ne 1 -or (Get-FileHash $name -Algorithm SHA256).Hash -ne ($expected[0] -split ' ')[0]) {
    throw 'Checksum mismatch'
}
Expand-Archive -Path $name -DestinationPath .\password-edit -Force
powershell -NoProfile -ExecutionPolicy Bypass -File .\password-edit\install.ps1 -Binary
```

For removal use the corresponding uninstall.ps1. Alt+P registration, Start menu and login startup integration are retained. The readonly archive is installed the same way after separate extraction. The -Binary switch uses the executables in the chosen package directly.

Neither installer changes the configuration or password stores. To check for future versions manually, use `ssh mygit 'cat ~/selio/releases/latest.toml'`. Download the indicated version and verify checksums. The new on-demand GUI updater is described below; independent release signatures remain deferred.

## 6. On-demand GUI updates

No server changes are needed: the client uses `/selio/latest.toml`, the version directory named by the manifest, its SHA256SUMS and the corresponding package. Keep published releases immutable and increment the numeric Cargo package version before packaging a new release. Publish on the existing server using `publish-release selio` after the existing release preparation. The update client will not install the same or any older version. The current development version remains 0.2.0; install this change from source on both computers first.

Manual acceptance tests (on both Linux and Windows, both variants):
- Open Set / Update with the current 0.2.0 publication: expect no newer version. Disconnect from the server and verify the error is displayed in the GUI; regular Selio functions still work.
- Check from a development executable; it may check for updates, but must refuse to replace the user installation.
- Use a separate compatible test distribution, or the next real release (never overwrite 0.2.0). Build a newer package with matching RELEASE.txt. Configure `update_source` for the test distribution if needed. Verify the available version and selected variant; cancel at the offer, during download, and after verification. None of these actions may replace the installed executable.
- Deliberately alter a test archive after writing SHA256SUMS, or set a wrong RELEASE.txt variant in a test package and recompute its checksum. Installation must not be offered.
- Restore the correct test package, download and confirm installation. On Linux reopen from ~/.local/bin/selio; on Windows wait for the helper's result dialog and verify Alt+P. Check that the selected feature variant and settings are unchanged.
- Windows: attempt installation with another installed picker or clipboard-owner process active. Expect refusal and the old installation to remain usable; close the picker or let the clipboard owner expire and retry. If installation fails, follow the helper message (which retains backups if rollback cannot be completed).

HTTP and its SHA-256 list do not authenticate the publisher. Use only a trusted source; the update dialog explicitly marks unsigned releases. GitHub Releases integration and independent signatures are separate future tasks.
