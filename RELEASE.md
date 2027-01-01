# Selio — release and updates

Binary releases target x86-64 Linux (built on Debian 13) and x86-64 Windows (MSVC). Each has a readonly variant and a password-edit variant. Both support password search, copy, Check now, manual confirmed Pull and optional daily Pull, as well as all non-password features. The readonly variant excludes password addition, editing, deletion, generation and Push. Install the package for the correct platform and variant. The target machine needs the usual OS runtime libraries, a supported font and Pass/Gopass with working keys for password features. Rust and Cargo are unnecessary for binary installation. Git and a configured SSH client are needed for password repository synchronization.

## Optional Just shortcuts

With Just 1.40.0 or newer installed on both builders (see BUILD.md), the existing release procedure below can be shortened. Increment Cargo.toml and Cargo.lock together and test the changes before committing. Do not reuse a version that has already been published.

On Linux, after reviewing the version change:

```sh
just commit "Prepare Selio vVERSION"
just promote
just release
```

`just promote` requires a clean working tree, updates develop and main using fast-forward only, merges develop into main by fast-forward, and pushes main. `just release` requires a clean tree, switches to main, pulls fast-forward only, and calls the existing native packaging/upload script. No release is published by this task.

On Windows, from the Selio repository (once this justfile is available locally):

```powershell
just release
```

After both platform uploads succeed, run from either builder:

```sh
just publish
```

Publication calls the already installed server helper over SSH as before. The helper is installed separately using the commands in section 4. No automatic source version bump, local installation, tag creation on a client or server publication is performed by `just release`. Return to develop on your development machines with `git switch develop`. Test the updated installed application via Set / Update.

## 1. Prepare the version in Git

Change the version in Cargo.toml and the corresponding selio entry in Cargo.lock together. Commit the tested changes on develop, update main by fast-forward and push main. Both native builders must use the exact same clean commit on origin/main. The server creates the release tag, so no client-side tagging is needed.

## 2. Linux builder

On Legion:

```sh
cd ~/tools/selio
git switch main
git pull --ff-only
sh release/package-linux.sh --upload
```

This runs both test suites, builds both variants and transfers only their packages over SCP. Without --upload the existing local packaging mode remains available.

## 3. Windows builder

On Windows (PowerShell):

```powershell
Set-Location "$HOME\selio"
git switch main
if ($LASTEXITCODE -ne 0) { throw 'Git switch failed' }
git pull --ff-only
if ($LASTEXITCODE -ne 0) { throw 'Git pull failed' }
powershell -NoProfile -ExecutionPolicy Bypass -File .\release\package-windows.ps1 -Upload
if ($LASTEXITCODE -ne 0) { throw 'Packaging failed' }
```

Both builders keep the local archives in dist/vVERSION and use target/package separately from development builds. Each uploads a complete platform pair into a private directory on mygit, which is then atomically exposed under `~/selio/releases/.build-vVERSION-COMMIT/linux` or `windows`. Incomplete transfers remain hidden. Neither builder changes the public release. The SSH alias mygit is required for the builders only. Already staged platform pairs are not overwritten; inspect and remove only the corresponding unpublished pair if a deliberate rebuild is needed.

## 4. Finalize and publish on mygit

Install the Selio-specific helper once (repeat when its source changes), from Legion:

```sh
ssh mygit 'mkdir -p ~/.bin'
scp release/publish.sh mygit:.bin/publish-selio
ssh mygit 'chmod 755 ~/.bin/publish-selio'
```

Then run one command on debserver as mygit (or invoke it through SSH):

```sh
~/.bin/publish-selio
```

It reads the version and commit from the bare repository's main, requires both platform pairs from that exact commit, verifies all four archive metadata records, generates SHA256SUMS and latest.toml, creates the annotated tag in the bare repository if absent, atomically prepares the release source and invokes the existing `~/.bin/publish-release selio`. The latter remains responsible for publishing the HTTP copy and catalog. No changes to the common distribution service are required. The server needs bash-compatible POSIX sh, Git with a configured tagging identity, GNU coreutils, flock, tar, unzip and the existing publisher.

A failed publication can be retried using the same command; an existing version is reused only when its manifest and package checksums exactly match. Once publication succeeds the temporary upload directory for the release is removed. Do not overwrite an existing release; increment the version for changes. The server-side tag becomes visible on clients after `git fetch --tags`.

Before publishing, check both package variants locally as appropriate. Package generation does not replace the installed application. To test upgrading to 0.3.2 after publication, keep or install a compatible earlier published version with Set / Update on a test installation.

Automated shell fixture test (no networking or Rust compilation): `sh tests/publish-selio.sh`. Native build, packaging and actual Windows PowerShell/SCP behavior must be tested on the corresponding machines.

## 5. Manual install or update without building

Download over SSH from the trusted mygit server. Verify its SSH host key on first connection. Checksums detect damaged or inconsistent transfers. They are authenticated here by the trusted SSH connection and server account; they are not independent digital signatures. Always close Selio before installing. Select the readonly filename to omit password management and Push while retaining password updates via Pull.

### Linux, full variant

```sh
version=0.3.2
mkdir -p "$HOME/selio-download/v$version" && cd "$HOME/selio-download/v$version"
name=selio-linux-x86_64-password-edit.tar.gz
scp "mygit:selio/releases/v$version/$name" "mygit:selio/releases/v$version/SHA256SUMS" . &&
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
$version = '0.3.2'
New-Item -ItemType Directory -Force "$HOME\selio-download\v$version" | Out-Null
Set-Location "$HOME\selio-download\v$version"
$name = 'selio-windows-x86_64-password-edit.zip'
scp "mygit:selio/releases/v$version/$name" "mygit:selio/releases/v$version/SHA256SUMS" .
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

No server changes are needed: the client uses `/selio/latest.toml`, the version directory named by the manifest, its SHA256SUMS and the corresponding package. Keep published releases immutable and increment the numeric Cargo package version before packaging a new release. Publish on the existing server using `publish-release selio` after the existing release preparation. The update client will not install the same or any older version. Use a compatible earlier installed version containing Set / Update to test an upgrade after publishing.

Manual acceptance tests (on both Linux and Windows, both variants):
- Open Set / Update when the installed version is the latest published version: expect no newer version. Disconnect from the server and verify the error is displayed in the GUI; regular Selio functions still work.
- Check from a development executable; it may check for updates, but must refuse to replace the user installation.
- Use a separate compatible test distribution, or the next real release (never overwrite a published version). Build a newer package with matching RELEASE.txt. Configure `update_source` for the test distribution if needed. Verify the available version and selected variant; cancel at the offer, during download, and after verification. None of these actions may replace the installed executable.
- Deliberately alter a test archive after writing SHA256SUMS, or set a wrong RELEASE.txt variant in a test package and recompute its checksum. Installation must not be offered.
- Restore the correct test package, download and confirm installation. On Linux reopen from ~/.local/bin/selio; on Windows wait for the helper's result dialog and verify Alt+P. Check that the selected feature variant and settings are unchanged.
- Windows: attempt installation with another installed picker or clipboard-owner process active. Expect refusal and the old installation to remain usable; close the picker or let the clipboard owner expire and retry. If installation fails, follow the helper message (which retains backups if rollback cannot be completed).

HTTP and its SHA-256 list do not authenticate the publisher. Use only a trusted source; the update dialog explicitly marks unsigned releases. GitHub Releases integration and independent signatures are separate future tasks.


### Update result verification (after 0.3.0)

The installed updater must already contain the result/restart code for an end-to-end test. Install the tested development updater on both platforms before publishing a newer numbered release. On final confirmation verify that installation shows a busy state and cannot be cancelled, and that the newly launched picker reports the expected version in green. On Windows verify Alt+P and test an intentionally blocked installation with another installed picker open; the old executable must report failure or the helper must show its fallback message. If the restart does not succeed, reopen Selio manually and check the installed version. Published v0.3.0 remains immutable. The old v0.3.0 updater does not automatically reopen the application.


## 7. 0.3.2 release acceptance

Confirm the version has not already been published. On Linux and Windows,
run `just test` before promoting. Use a disposable Git-backed Pass/Gopass
store, never real passwords, to verify:

- First launch with the daily pull enabled and no password-check.toml
  immediately lists local entries and recreates the check state after a
  successful SSH connection. A second launch on the same day does not
  repeat the transfer. With authentication unavailable, automatic work
  must not show a prompt; manual Check now may prompt.
- Create/edit a test entry, confirm local counts update without contacting
  the server, and check that native Gopass automatic sync/push remain off.
- In the full build use Sync / Ctrl+P, then Escape: no upload. Repeat and
  confirm with Enter: verify one exact existing commit reaches the remote
  and counts are zero. Test both agent authentication and a prompted SSH
  credential where possible. With divergent or dirty local history the
  upload must be refused; never force push. Verify manual Pull previews
  incoming changes before approval, Esc cancels, and a changed tip requires
  a fresh preview. Verify manual Pull merges
  independent divergent changes, preserves both original commits and leaves
  the server unchanged. Verify conflicts are refused or aborted, while daily
  Pull remains fast-forward only. The readonly build must not expose upload
  or entry editing but must support the same safe explicit Pull.
- Check files, recent/download/network tabs, multi-selection and both
  platform-specific file chooser delivery paths; test Applications,
  Running apps and the configured global shortcuts.
- Run `sh tests/publish-selio.sh` on Linux. Only after both builders pass,
  upload packages from the same main commit and publish using sections 1–4.
