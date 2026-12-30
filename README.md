# Selio

Rust launcher and picker for Linux and Windows. Android is planned.

Version 0.3.1. See BUILD.md for per-user installation, optional password editing and installation.

Initial focus: existing Pass/Gopass password stores and file search. No macOS support planned for the first release.

The desktop launcher supports Linux and Windows. Android is planned.

See REQUIREMENTS.md, ARCHITECTURE.md, BUILD.md and PROJECT_STATUS.md.

The main menu preserves the order Passwords, Files, Manage passwords (when enabled), Set, even when filtered. Set uses a muted red label.

### Developer workflow

Optional `just` tasks provide the same commands on Linux and Windows for patches, tests, installation and publication. See [BUILD.md](BUILD.md#developer-shortcuts-optional) and [RELEASE.md](RELEASE.md#optional-just-shortcuts). End users do not need Just.

### Installation and global shortcuts

See [RELEASE.md](RELEASE.md) for installing prebuilt binaries over SSH and [BUILD.md](BUILD.md) for building from source.

On Debian 13 with i3/X11, add this line to the active i3 configuration (typically `~/.config/i3/config`):

```text
bindsym Mod1+p exec --no-startup-id ~/.local/bin/selio
```

Check for an existing binding, then run `i3 -C -c ~/.config/i3/config && i3-msg reload`. This opens the Selio main menu, as verified on Legion. Append `pass` to open the password picker directly. The installer leaves i3 configuration untouched; remove the binding manually if no longer needed. Selio draws its own subtle 1-pixel dark gray border on Linux. To remove the duplicate window-manager border in i3, replace any previous Selio border rule with `for_window [class="^selio$"] border none`, placed after generic border rules, and validate/reload the config. Windows uses its normal OS border. On Windows the installed launcher registers Alt+P for the password picker and Alt+F for Files automatically. Alt+F can conflict with application File menus; a registration conflict does not disable the other shortcut. Files opens in the listener working directory (the user's home directory for the installed listener). On Linux configure shortcuts through the desktop environment or window manager; for i3, if Alt+F is unused:

```text
bindsym Mod1+f exec --no-startup-id ~/.local/bin/selio files
```

Check the existing binding (including fullscreen), then validate and reload i3 as above. The installer never edits the window-manager configuration.

### Editor configuration

All editable text inputs (search, settings, password values, notes and generator fields) share cursor and selection controls:

- Left/Right and Home/End move the cursor; Shift with movement selects text. Click to position the cursor or drag to select.
- Ctrl+A selects all, Ctrl+C copies the selection, Ctrl+X cuts it and Ctrl+V inserts or replaces the selection. Backspace/Delete remove text before/after the cursor or remove the selection.
- Long inputs scroll to keep the cursor visible. Unicode grapheme clusters (including combining marks and emoji sequences) are edited without splitting them; text is not normalized.
- Up/Down still navigate search results. In multiline notes they move between lines; Ctrl+Home/End move to the start/end of the document.
- In Files, Ctrl+C with no text selection retains its original action: copy the selected result's full path and close. Ctrl+D continues to choose a location on both desktops.

Copies/cuts from password management values and generator inputs use the secret clipboard owner (45-second expiry if unchanged), including when a password is masked. Copying is explicit; clipboard history outside Selio remains outside its control.

Choose Set → Editor → Enter manually. Ctrl+V pastes a single-line command or a copied executable path (including Windows backslashes and spaces). Tab fills a matching path; for multiple matches, Tab and Shift+Tab cycle through them, even with no typed filename after a directory separator. Press Enter on a directory to open its completion list, or type the next separator and use Tab. A unique directory already includes its trailing separator, so Tab can immediately continue inside it. Complete the executable path before adding arguments. Use double quotes around paths followed by arguments. Enter saves an executable command; Escape cancels.

### Search modes

Files and Passwords (including `selio pass search QUERY`) use Rust Common Smart
search by default. It handles literal, multiple-term, fuzzy and typo-tolerant
queries, with matching highlights and context-specific ranking. File discovery,
password providers and security boundaries are unchanged.

To choose a different mode, add or edit this section at the end of `config.toml`
(keep other Selio root settings above it):

```toml
[search]
mode = "smart"
# case = "adaptive"
# limit = 1000
```

Other modes: `exact`, `prefix`, `substring`, `terms`, `fuzzy`, `regex`, `typo`.
The optional `case` values are `adaptive`, `insensitive`, `sensitive`, `smart`.
The shared settings also support `quality`, `sort`, `threads`, `strategy`,
`ignore_diacritics`, `typo_max_edits`, `path_depth_weight` and `profile`; see
Rust Common CONFIGURATION.md for their values. Omitting `[search]` or its mode
uses Smart. By default Files uses the Files profile (1000 visible results),
Passwords uses Selector (10,000 visible results); the footer reports the full
match count. The CLI writes all matching identifiers. Empty queries browse all
candidates in every mode. Re-enter Files or Passwords to reload settings.
An invalid setting or query is reported without using stale results.

Menu, settings, location selection and Manage passwords keep their existing
literal filters and ordering, so fuzzy matches cannot change field creation
or confirmation behavior.

### File search

Files starts in the working directory on both platforms. Click the drive icon in the top-right corner of Files (or press Ctrl+D) from any directory to list assigned drive letters (Windows), including mapped network drives, or root, home and mounted storage (Linux). Select a location with Enter or a click; the original file search query is applied to the new scope. Typing in the location list only filters locations. Escape restores the previous scope and query. Alt+Up navigates to the parent directory as before. Returning to Files within the same session restores the previous scope.

Directory exclusions are enabled by default, including after factory reset. Add exact directory names (not paths) in Set → Excluded directories. Set → Use exclusions → No explicitly disables filtering (saved as `use_exclusions = false`); Yes enables it again. Existing configurations without an active value use the new default, while an explicit false is preserved. Hidden directory filtering is independent. Enabled exclusions skip matching directory names and their entire subtrees at every scanned level (case-insensitive on Windows, case-sensitive on Linux). The exclusions menu and current list display whether filtering is enabled. Menu and input footers show actions or relevant status, not option counts; actual data lists show matching result counts. Re-enter Files to start a new scan with the changed configuration.

### Password manager

Choose `Set` → `Password manager` → `auto`, `pass`, or `gopass`.
The selection is saved as `password_manager` in `config.toml` and applies
when opening Passwords again, including the existing `selio pass` CLI.
Auto prefers Gopass when installed. Gopass lists its configured stores;
Selio copies decrypted values through its native clipboard module.

### Delete a password entry

In the `password-edit` build, select an existing entry in Passwords and press Ctrl+Delete (or click the footer hint). The confirmation shows the full identifier. Enter or the delete action removes only that entry; Esc or cancel leaves it unchanged. The search query is preserved and the list is refreshed from the same manager. Ordinary Delete still edits the search text. Deletion works for existing paths of any depth; ambiguous paths are refused. Pass/Gopass perform the deletion without decrypting the value, and earlier revisions may remain in Git. The read-only build has no deletion action.

### Manage passwords

Build with `cargo build --release --features password-edit`. Without this feature only search and copy are available for passwords. For Gopass editing, use a version supporting `show --noparsing --unsafe --nofuzzysearch`.

Choose a group, subject and field. Type a new name when there is no match.
Only saving creates an entry. Suggested fields can be changed at the TOML root.

```toml
password_fields = ["password", "user", "email", "url", "token", "notes"]
```

- The `password` field starts masked. Click the eye to toggle visibility. Ctrl+G opens the generator. Graphical checkboxes show enabled groups; click a group to toggle it. Tab / Shift+Tab move between controls, Space toggles a group, Enter replaces the editor value without saving, and Esc returns unchanged.
- Other fields display plain text and use the same text editing controls. Enter saves a single line. In `notes`, Enter adds a line and Ctrl+S saves.
- To overwrite, press Enter again at the prompt. Esc dismisses the prompt or cancels editing. Wait for a submitted save to finish.
- A failed read or unexpected multiline value blocks editing. Reopen management after an external change. Test writes only in a disposable store.

### Generator configuration

Only alphanumeric characters are enabled by default. Brackets precede special characters in the form. Existing explicit TOML settings still override defaults.

Optional root TOML keys (defaults):

```toml
generator_length = 20
generator_alphanumeric = true
generator_special = false
generator_brackets = false
generator_lowercase_chars = "abcdefghijklmnopqrstuvwxyz"
generator_uppercase_chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZ"
generator_digit_chars = "0123456789"
generator_special_chars = "!@#$%^&*-_=+;:,.?/|~`'\"\\"
generator_bracket_chars = "()[]{}<>"
generator_include = ""
generator_exclude = ""
```

Length counts Unicode scalar values (1–1024). Include adds characters to the pool; Exclude takes precedence. Each enabled character class must have an available character and enough length to represent it. Invalid settings are reported in the GUI. NUL and line breaks cannot be generated for a single-line password. Generator settings edited in the form are not persisted.

GUI scale defaults to 0.85 on Linux and 1.0 on Windows. Set `gui_scale = 1.0` in `config.toml` to override (range 0.5–2.0); restart Selio. Monitor DPI scaling still applies.

## Update

Open **Set / Update** in the installed application. Selio checks `http://software.lan/selio/latest.toml` on demand, selects the package for its own system and feature variant, and offers a download only if a newer numeric version exists. Enter downloads; a separate Enter after verification installs and restarts the picker. The restarted executable confirms its own version and shows the result in Set / Update. Installation cannot be cancelled after the final confirmation. Escape backs out or cancels an active download. On Windows close other installed Selio windows and allow any secret clipboard owner to expire before installation. If restarting fails, reopen Selio manually; the hotkey configuration and password store are retained.

The optional root TOML setting `update_source = "http://software.lan/selio"` points to a compatible distribution directory, without a trailing filename. This version uses unsigned HTTP metadata and SHA-256 only; use a trusted network/source. No background requests, no SSH or Rust toolchain required for binary updates. Requires curl (curl.exe on Windows), GNU tar and sha256sum on Linux, or Windows PowerShell 5.1 on Windows. Native GitHub Releases integration is not yet implemented.

## Source code and license

https://github.com/python-edu/selio

License: [MIT](LICENSE).

Shared Rust libraries:
https://github.com/python-edu/rust-common
