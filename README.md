# Selio

Experimental Rust launcher and picker for Linux, Windows and Android.

Initial focus: existing Pass/Gopass password stores and file search. No macOS support planned for the first release.

This repository is a project bootstrap, not a working launcher yet.

See REQUIREMENTS.md, ARCHITECTURE.md, BUILD.md and PROJECT_STATUS.md.

### Password manager

Choose `Set` → `Password manager` → `auto`, `pass`, or `gopass`.
The selection is saved as `password_manager` in `config.toml` and applies
when opening Passwords again, including the existing `selio pass` CLI.
Auto prefers Gopass when installed. Gopass lists its configured stores;
Selio copies decrypted values through its native clipboard module.
