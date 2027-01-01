# Changelog

## 0.3.2

- Verify local password commits after edits in the full build; reject unsafe
  pending changes and recover only the exact encrypted entry when the provider
  fails to commit it. No implicit remote upload.
- Preview and confirm manual Pull in the existing Sync view, then show
  the download result.
- Extend explicit Pull to merge clean divergent password histories without
  rewriting commits or overwriting differing edits. Daily Pull remains
  fast-forward only; conflicts stop the download without automatic Push.

- Clarify SSH authentication prompts and add an eye/F2 visibility toggle,
  remasking on focus loss; respect the configured OpenSSH executable.
- Show Windows Start Menu applications before slow packaged discovery finishes;
  preserve search and selected application as results arrive.

- Add a compact file picker with multi-selection, recent files, downloads
  sorted newest first and network shares; show modification dates.
- Add opt-in Linux XDG FileChooser portal integration and Windows Alt+O
  file clipboard picker; do not replace the Windows system dialog.
- Improve application names, Windows Terminal discovery, running-window
  workspace columns and ID/name search.
- Unify navigation, contextual shortcuts, footer typography and password
  management tabs; retain a read-only build.
- Add Git-backed password repository audit, manager settings, persistent
  last-check state and once-daily nonblocking fast-forward pull.
- Add explicit, SSH-authenticated manual Push for the full build, preserving
  normal Git history and refusing divergence or a changed confirmation target.
- Recreate missing/invalid check state; prevent concurrent Selio writes
  during transfers and refresh local comparison counts after edits.
- Improve local password-list latency and remove redundant status labels.
- Require contiguous search terms in Passwords (GUI and CLI), clear the
  filter before leaving with Escape, and select rows without copying on click.
- Show net counts of changed, new and deleted password entries and other
  repository files before manual Push; require explicit Yes / No confirmation
  and revalidate the central commit before sending.
- Linux XDG integration requires a portal-aware client; native Wayland
  window enumeration and other platforms remain limitations.


- Register Alt+F for Files on Windows alongside Alt+P, keeping each shortcut independent of the other's registration outcome. Document the optional Linux binding.
- Verify SHA-256 on Windows through a temporary PowerShell script using the streaming .NET cryptography API, independent of Get-FileHash module discovery. Expose external command diagnostics in tests only.

- Add optional cross-platform Just developer tasks for patching, testing, local installation, Git and release orchestration without changing the existing installers or publisher.

## 0.3.1

- Draw a thin dark gray frame around every Linux picker/dialog; document the Selio-specific i3 rule to remove the external frame. Windows decoration is unchanged.

- Widen the picker and its minimum width by 20% without changing height or GUI scale.
- Show a non-cancellable installation state and restart Selio into a version-verified update result; report failures and retain the Windows rollback path. Document the optional Selio-specific i3 border rule.

## 0.3.0

- Simplify release preparation: the two native builders upload complete package pairs directly to mygit, and the server finalizes the matching main commit, creates the release tag and invokes the existing HTTP publisher.

- Add on-demand Set / Update for installed x86-64 Linux and Windows builds, using the existing HTTP distribution and SHA-256 manifest. Preserve feature variant, configuration and shortcuts; confirm installation separately after download. Digital release signatures are deferred.

- Harden Windows compatibility: case-insensitive directory exclusions, release ordinary clipboard owners, retry temporary clipboard contention for secret expiry, hide password copy subprocess consoles and reject installation while the installed picker is active.

- Add confirmed non-recursive deletion of one selected Passwords entry via Ctrl+Delete or the footer action in password-edit builds. Preserve the query and refresh from the same manager.

- Simplify footers across the picker: count data results only, show meaningful input actions and highlight exclusion status.

- Enable directory exclusions by default, retaining explicit disabled settings and existing directory lists.

- Preserve the Files search query when selecting a new location. Show the enabled state of directory exclusions in their menu and list.

- Use the same drag-release handling in all text editors and avoid the unused pointer variant in readonly builds.

- Consolidate all editable inputs into a shared Unicode-aware text editor with cursor navigation, mouse and keyboard selection, clipboard shortcuts, insertion/deletion and scrolling. Keep Files path-copy fallback, generator validation and notes editing; protect copied managed values through the expiring clipboard owner.

- Enable Ctrl+V in all picker search and settings inputs, not only manual editor configuration.

- Share the location picker and Ctrl+D between Linux and Windows; list Linux root, home and mounted storage.

- Cycle through matching editor paths with Tab / Shift+Tab and descend into directories; refine the Windows drive icon with a smaller, anti-aliased outline without a filled background.

- Support Ctrl+V and Tab path completion in Set / Editor / Enter manually, including native Windows executable paths with spaces and backslashes.

- Windows: preserve the default Files start scope and allow switching drives via the header drive icon or Ctrl+D, including mapped network drives. Report root scan errors reliably in the GUI.

## 0.2.0

- Add native binary packages for both feature variants, SSH publication with checksums and a release manifest, and document the verified i3 shortcut.

- Add local Linux user installation and uninstallation; allow selecting the password-edit feature in both desktop installers. Preserve configuration and password stores.

- Add platform-specific GUI scale with TOML override; improve generator Exclude spacing and shortcut colors.

- Clarify generator controls with graphical checkboxes and keyboard hints; accept character-space key events.

- Add optional Ctrl+G password generator with OS randomness, configurable character sets, Unicode Include/Exclude and two-row controls. Generation does not save.

- Add optional field editing, masked password input, clipboard paste, multiline notes and confirmed overwrites through Pass/Gopass. Recheck the target before saving.

- Order password management fields by existence and TOML order; dim missing fields without status suffixes.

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

- Default generator to alphanumeric only, show brackets before special characters, expand character previews and center the green shortcut hint. Preserve main menu order and tint Set muted red.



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

## Optional password management

Build with `cargo build --release --features password-edit` to enable the separate Manage passwords menu. The default build retains search and copy only. Management reads and saves one selected field under `group/subject/field`. The root TOML array `password_fields` supplies the suggested names and order. Other path depths remain available in ordinary search.
