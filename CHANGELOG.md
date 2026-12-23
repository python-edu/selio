# Changelog

## Unreleased

- Initial project specification and architecture.
- Initial search ranking prototype and unit tests (unverified).

## Unreleased

- Add read-only Pass CLI and filesystem listing test.
- Keep development local without hosted CI requirements.

- Add experimental desktop password picker and main menu; retain CLI commands.

- Add optional software-rendered GUI experiment without changing the default GUI.

- Add multi-term AND search and match highlighting.
- Select software rendering and remove eframe.
- Add shared natural numeric sorting for CLI and GUI.

- Add experimental asynchronous file discovery and file picker.

- Move file ranking off the GUI thread; use breadth-first discovery, bounded channels and incremental snapshots (up to 1000 ranked results).
- Allow opening results while scanning; support `SELIO_EDITOR` on Linux for common text extensions.
- Add Set / Editor, persistent TOML configuration and manual executable arguments; remove SELIO_EDITOR override.
