# Build and test

Install stable Rust with Cargo. From the repository root:

```sh
cargo test
cargo build --release
```

The desktop executable uses winit, softbuffer and fontdue. The search core remains independent of GUI libraries. Commit the generated Cargo.lock after the first successful build. Pin the verified toolchain before establishing CI.

Future CI: native Linux and Windows builds, formatting, Clippy, tests, security audits and Android build/device validation. Never use a real password store for mutation tests.

Local development does not require GitHub. Test the read-only CLI with `cargo run -- pass list` and `cargo run -- pass search QUERY`. Copy only after verifying the selected identifier. Selio handles clipboard expiry; decrypted values pass through memory and private pipes.

The desktop GUI uses software rendering with X11/Wayland support. Run `selio` for the menu or `selio pass` for the password picker. Set SELIO_FONT to a local TrueType font if automatic lookup fails. No fonts are bundled. Verify the editor separately on both desktops: paste a native executable path with spaces using Ctrl+V, complete directory and file names using Tab (including ambiguous prefixes), and save a quoted path with arguments. Verify opening a text file with the configured editor. Android, IME and accessibility remain unverified. A graphical GPG pinentry may be needed.

For local development, test with `./target/release/selio` (Windows: `.\target\release\selio.exe`). Keep the installed executable separate from development builds.

Run `selio files [DIRECTORY]` to search a directory. On Windows, Files starts in the working directory as on Linux. Click the drive icon at the right of the scope header or press Ctrl+D to open the drive list. Verify the icon in nested directories, during file scanning, at different DPI scales and with long scope paths. Verify switching between C: and another local drive or mapped network drive (e.g. W:), typing a drive letter to filter, Escape restoring the prior query, and GUI errors for an inaccessible assigned drive. Check that opening and copying paths work on the selected drive. On Linux, verify that Files still starts in the working directory and Alt+Up still navigates to the parent.

## User installation (v0.2.0)

For source installation, use the commands below. Ready-built packages and publication instructions are in RELEASE.md. Install stable Rust, Cargo and the platform build prerequisites first. Close Selio before installing or uninstalling. The scripts build the selected variant with the committed lockfile; no administrator rights are needed. Pulling source or running a development build does not replace the installed version. To use tested changes from the current branch immediately, close the picker and rerun the source installer below on each machine (choose the same feature variant). On Windows the installer also restarts the installed hotkey listener. No new release or tag is required for a local development installation. Re-run the installer to update or switch variants. Configuration and password stores are preserved. No automatic updates yet.

### Linux

```sh
sh install.sh --password-edit  # or sh install.sh for read-only passwords
```

Installs a separate executable in `~/.local/bin/selio` (replacing the old development symlink if present) and a desktop menu entry. Ensure `~/.local/bin` is on the desktop session and shell PATH. For Alt+P, configure your desktop/window manager as described in README.md. Run `sh uninstall.sh` to remove the installed executable and menu entry. Development builds no longer replace the installed executable; use `./target/release/selio` to test them.

### Windows

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\install.ps1 -PasswordEdit
```

Omit `-PasswordEdit` for read-only passwords. The installer copies both executables into `%LOCALAPPDATA%\Programs\Selio`, creates a Start menu shortcut and starts a per-user hotkey listener (also at login). Alt+P opens the password picker. A registration conflict is reported in a dialog. Run `powershell -NoProfile -ExecutionPolicy Bypass -File .\uninstall.ps1` with Selio closed to uninstall.

### Release checklist

On both systems run `cargo test --locked`, `cargo test --locked --features password-edit` and install each variant in turn. Verify menu, password search/copy, file search, shortcuts, editing/generator in a disposable store, GUI scaling, reinstall and uninstall. Verify configuration and password store preservation. Run `sh tests/install-linux.sh` for the isolated binary installer smoke test. Follow RELEASE.md to package, verify, tag and publish.

## Optional password management

Build with `cargo build --release --features password-edit` to enable the separate Manage passwords menu. The default build retains search and copy only. Management reads and saves one selected field under `group/subject/field`. The root TOML array `password_fields` supplies the suggested names and order. Other path depths remain available in ordinary search.

Run `cargo test` and `cargo test --features password-edit`. For manual checks use isolated disposable Pass and Gopass stores with test keys. Verify the selected backend and store first, especially when using auto.

1. Check that the default build still searches and copies, without Manage passwords.
2. Cancel a new path and reject an empty save. Check that neither creates files.
3. Save a dummy password with Unicode, leading and trailing spaces and punctuation. Toggle the eye while typing and pasting. Reopen and verify the exact value independently with the provider.
4. Cancel the overwrite prompt, then cancel editing. Verify the original. Repeat and confirm a change. Try a failed decryption and a concurrent change before saving.
5. Round-trip multiline notes with Ctrl+S and check line endings. Check ordinary fields with Enter. Verify errors in the window and absence of test values in logs and process arguments.
