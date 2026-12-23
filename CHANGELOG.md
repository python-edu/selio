# Changelog

## Unreleased

- Scale GUI geometry, text and mouse input using monitor DPI; center the Windows window on its initial monitor.

- Hide dot-prefixed entries on Windows as well as entries with the Hidden attribute; avoid compiling the Linux terminal-editor helper in Windows release builds.

- Replace duplicate file metadata maps with row-indexed metadata.

- Consolidate background polling into one event-loop scheduling decision; derive password loading state from its worker.

- Replace numeric settings page identifiers with typed navigation and share page reset logic.

- Represent the active GUI page with a single enum instead of independent mode flags.

- Separate GUI settings, presentation and background polling from input routing.

- Reuse complete search matches for narrowing queries; sleep when idle.
- Separate text rendering, remove unused GUI experiment, protect Linux system directories and check executable permissions.
- Clarify graphical error reporting requirements.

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

- Recognize UTF-8 text files without extensions, improve picker margins, and launch GUI modes asynchronously (`--foreground` overrides this).

- File path copying uses arboard instead of external clipboard commands. On Linux a separate owner keeps the selection available after the picker closes.

### Unreleased

- Add Gopass support and persistent password manager selection in Set.
- Copy passwords on a background thread.
- Return an error exit code for invalid CLI commands.
- Skip non-UTF-8 Pass filenames rather than aborting enumeration.
- Display the resolved password manager when automatic selection is active.

- Show the desktop plain-text association in editor settings.
- Keep Restore all defaults last and color destructive restore actions orange.
- Load password identifiers in a background worker; discard results after leaving the picker.

- Unify native clipboard handling for paths and passwords; Linux runtime verification pending.

- Cancel background password listing on picker exit; terminate and reap the Gopass listing process.

- Windows: per-user installation, Start menu shortcut and Alt+P password picker listener.
