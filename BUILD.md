# Build and test

Install stable Rust with Cargo. From the repository root:

```sh
cargo test
cargo build --release
```

The initial crate is a dependency-free search library, not an executable launcher. These commands have not been verified in the preparation environment because Rust/Cargo is unavailable there. Commit the generated Cargo.lock after the first successful build. Pin the verified toolchain before establishing CI.

Future CI: native Linux and Windows builds, formatting, Clippy, tests, security audits and Android build/device validation. Never use a real password store for mutation tests.

Local development does not require GitHub. Test the read-only CLI with `cargo run -- pass list` and `cargo run -- pass search QUERY`. Copy only after verifying the selected identifier. Pass handles clipboard expiry; Selio does not read the decrypted value.

Desktop GUI prototype uses eframe 0.31.1 with the OpenGL renderer and X11/Wayland support. Cargo downloads dependencies on the first build. Run `selio` for the menu or `selio pass` for the password picker. A graphical GPG pinentry may be needed when launching without a terminal. Android compatibility is not yet validated.

Experimental software GUI: `cargo build --release --no-default-features --features gui-soft --target-dir target/soft`. The default eframe build remains unchanged. Set SELIO_FONT to a local TrueType font if automatic lookup fails. No font files are bundled. Android, DPI, IME and accessibility are not validated.
