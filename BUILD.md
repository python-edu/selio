# Build and test

Install stable Rust with Cargo. From the repository root:

```sh
cargo test
cargo build --release
```

The initial crate is a dependency-free search library, not an executable launcher. These commands have not been verified in the preparation environment because Rust/Cargo is unavailable there. Commit the generated Cargo.lock after the first successful build. Pin the verified toolchain before establishing CI.

Future CI: native Linux and Windows builds, formatting, Clippy, tests, security audits and Android build/device validation. Never use a real password store for mutation tests.
