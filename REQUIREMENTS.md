# Selio — Requirements

A fast, lightweight, cross-platform launcher and universal picker.

## Priorities

1. Reliability, security and stability.
2. Speed and low resource consumption.
3. Simple, intuitive operation and configuration.
4. Consistent appearance and behaviour across supported platforms.
5. Minimal, readable, modular code and dependencies.
6. Extensibility without recompilation.

## Platforms and scope

Linux and Windows are primary desktop platforms. Android is a primary mobile platform with reduced functionality. macOS is out of scope.

| Feature | Desktop | Android |
|---|---|---|
| Password search, read, copy | Required | Required |
| Password add, edit, delete | Required | Prohibited |
| Password synchronization | Read/write | Pull only |
| File and directory search, open, copy path | Required | Optional |
| Application launcher | Required | Optional |
| Interactive configuration | Required | Required |

Volume, Wi-Fi, Bluetooth, clipboard history and window switching are deferred.

## Interaction

- Desktop invocation from terminal, application menu, global shortcut or another program.
- Same graphical interface regardless of invocation; no duplicate visible windows.
- Searchable main menu and mode-specific search. Global search must not automatically enumerate sensitive sources or scan entire disks.
- Direct mode invocation; keyboard-first desktop operation, mouse support and touch-friendly Android operation.
- Close after successful actions where appropriate; Escape cancels. No mandatory desktop background process except where platform capabilities require it.
- Minimal interface, visible selection and highlighted matches; no unnecessary animation.

- Selio is primarily a graphical application, including when launched from a terminal. Report operational errors in the GUI; log startup failures when a window cannot be shown. Do not print errors to the terminal. Explicit CLI data output remains supported. Logs must not contain secrets or password entry names.

## Search

Whitespace-separated terms use AND matching across the full candidate path, in any order. Rank by the weakest matching term: exact match, prefix, word-boundary substring, inside-word substring. Highlight all matching fragments. Natural numeric sorting; deterministic ties. Configurable case sensitivity and optional fuzzy matching. Responsive, cancellable file search in configured roots, with exclusions. Never follow directory symlink cycles. Reuse all previous matches when a query narrows, including matches outside the visible result limit; include newly discovered entries and fall back to a full search when necessary. Idle search workers must sleep. Linux virtual system directories are excluded independently of user exclusions.

## Configuration

One schema and one TOML configuration per installation: built-in defaults, generated commented configuration for manual editing, and interactive selection of supported values. Interactive edits preserve unrelated settings and comments. Validate changes, apply immediately where possible, support per-setting and full reset. Report settings requiring restart.

## Passwords

- Preserve the existing Pass layout: each field is a separate encrypted single-line entry, e.g. `sklep_abc/password.gpg`, `user.gpg`, `email.gpg`, `url.gpg`.
- Search groups and individual entries; copy individual values without exposing other fields.
- Support Pass and Gopass through independent adapters. Do not require migration or re-encryption for initial testing.
- Two family users have individual GPG keys and passphrases; shared entries encrypted for both recipients. Both desktop users may add, edit and delete. Android uses server-enforced read-only Git credentials and has no mutation actions.
- Use existing private Git server; handle conflicts without silent overwrites. Never commit plaintext.
- Delegate cryptography to established implementations. No secrets in arguments, logs, search history, configuration or persistent clipboard history. Selio owns clipboard handling; document OS clipboard limitations.
- Support secure temporary unlocking and automatic locking. Biometric or hardware-backed unlocking where supported and verified. Never store a master passphrase in TOML.
- Initial tests use read-only operations; mutation tests use a disposable store only.

## Integration

Modes are discoverable from the main menu. Integrations define a source, interface and action. Support list, menu, action, input, toggle and slider progressively. Use argument arrays, not implicit shell execution. Support external scripts in any language, stdin/stdout picker and predictable exit codes. Python is optional; no embedded interpreter. Detect unavailable integrations and explain prerequisites.

## Distribution and maintenance

Stable Rust, minimal dependencies, committed lockfile, pinned toolchain once verified. Automated Linux/Windows builds and tests; Android build and device tests when implemented. Native installation/uninstallation and menu/terminal integration. Security audits and controlled dependency updates. No telemetry. Network access only for requested integrations or synchronization.

- On Linux, launch known terminal editors in a terminal emulator, including for extensionless text files and TeX sources. Settings must offer a confirmed restore of all configuration defaults.

- Directory exclusions are disabled by default, including after factory reset. Prefer the user-selected terminal for terminal editors. Escape cancels an active password-copy process without stopping the shared GPG agent.

## Clipboard

- Use one native clipboard module for paths, text and passwords, without xclip, xsel or wl-copy.
- Support X11 and Wayland; report unsupported clipboard access in the GUI or log.
- Password providers decrypt only. Transfer secrets through private pipes, never command arguments or files.
- Clear copied passwords after 45 seconds if still present; never intentionally clear a different clipboard value.
- Keep clipboard ownership after the picker closes; release obsolete owners and cancel pending operations.
