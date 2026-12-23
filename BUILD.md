# Build and test

Install stable Rust with Cargo. From the repository root:

```sh
cargo test
cargo build --release
```

The desktop executable uses winit, softbuffer and fontdue. The search core remains independent of GUI libraries. Commit the generated Cargo.lock after the first successful build. Pin the verified toolchain before establishing CI.

Future CI: native Linux and Windows builds, formatting, Clippy, tests, security audits and Android build/device validation. Never use a real password store for mutation tests.

Local development does not require GitHub. Test the read-only CLI with `cargo run -- pass list` and `cargo run -- pass search QUERY`. Copy only after verifying the selected identifier. Selio handles clipboard expiry; decrypted values pass through memory and private pipes.

The desktop GUI uses software rendering with X11/Wayland support. Run `selio` for the menu or `selio pass` for the password picker. Set SELIO_FONT to a local TrueType font if automatic lookup fails. No fonts are bundled. Android, Windows, DPI, IME and accessibility are not validated. A graphical GPG pinentry may be needed.

For local Linux development, link the release binary once:

```sh
mkdir -p ~/.local/bin
ln -sfn ~/selio/target/release/selio ~/.local/bin/selio
```

Subsequent `cargo build --release` builds update the linked executable.

Run `selio files [DIRECTORY]` to search a directory (home by default). Hidden entries and symlinks are skipped. Opening is enabled after discovery finishes.

### Windows user installation

Close Selio, run `cargo build --release`, then run
`powershell -NoProfile -ExecutionPolicy Bypass -File .\install.ps1`.
The installer copies both executables into `%LOCALAPPDATA%\Programs\Selio`,
creates a Start menu shortcut and starts a per-user hotkey listener (also at login).
Alt+P opens the password picker. A registration conflict is reported in a dialog.
Run `powershell -NoProfile -ExecutionPolicy Bypass -File .\uninstall.ps1`
with Selio closed to remove the executables and shortcuts without deleting settings or passwords.
