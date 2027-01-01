# Selio

Rust launcher and picker for Linux and Windows. Android is planned.

Version 0.3.2. See BUILD.md for per-user installation, optional password editing and installation.

Initial focus: existing Pass/Gopass password stores and file search. No macOS support planned for the first release.

The desktop launcher supports Linux and Windows. Android is planned.

See REQUIREMENTS.md, ARCHITECTURE.md, BUILD.md and PROJECT_STATUS.md.

The main menu preserves the order Passwords, Files, Applications, Running apps, Set, even when filtered. Set uses a muted red label. Run `selio` without arguments to access all modes. Direct graphical invocation (`selio files [DIRECTORY]`, `selio pass`, `selio apps` or `selio windows`, including their configured global shortcuts) stays in that mode: Esc quits from its root picker, but first cancels temporary views (the location list, help, a confirmation or a pending copy). Ctrl+Q quits from any view where it is safe to do so. The footer shows Ctrl+Q only when Esc does not already quit, including marked file selections, nested screens and help. During a password write/deletion, a configuration write or update installation, quitting is temporarily disabled. During an update check/download, Ctrl+Q cancels the worker and quits after cleanup. When started from the main menu, Esc retains its usual back/cancel behavior.

### Developer workflow

Optional `just` tasks provide the same commands on Linux and Windows for patches, tests, installation and publication. See [BUILD.md](BUILD.md#developer-shortcuts-optional) and [RELEASE.md](RELEASE.md#optional-just-shortcuts). End users do not need Just.

### Installation and global shortcuts

On Linux the installer registers Selio as an XDG desktop application using
the full installed executable path. Application menus (including Rofi
`drun`) can start Selio even when the desktop session's PATH lacks
`~/.local/bin`. Command-name launchers (Rofi `run`) use their own PATH.
The installer does not change window-manager or shell configuration.

See [RELEASE.md](RELEASE.md) for installing prebuilt binaries over SSH and [BUILD.md](BUILD.md) for building from source.

On Debian 13 with i3/X11, add this line to the active i3 configuration (typically `~/.config/i3/config`):

```text
bindsym Mod1+p exec --no-startup-id ~/.local/bin/selio
```

Check for an existing binding, then run `i3 -C -c ~/.config/i3/config && i3-msg reload`. This opens the Selio main menu, as verified on Legion. Append `pass` to open the password picker directly. The installer manages only Mod+A and Mod+D in an active i3 session; password/file bindings and window rules remain yours. Selio draws its own subtle 1-pixel dark gray border on Linux. To remove the duplicate window-manager border in i3, replace any previous Selio border rule with `for_window [class="^selio$"] border none`, placed after generic border rules, and validate/reload the config. Windows uses its normal OS border. On Windows the installed launcher registers Alt+P for Passwords, Alt+F for Files, Alt+A for Applications and Alt+D for Running apps automatically. The optional Alt+O clipboard picker is enabled in Set / Global file chooser. Global Alt shortcuts can conflict with application or OS shortcuts; a registration conflict does not disable other shortcuts. Files opens in the listener working directory (the user's home directory for the installed listener). On Linux configure shortcuts through the desktop environment or window manager; for i3, if Alt+F is unused:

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

### Context-specific shortcuts

Ctrl+D chooses a location in Files and opens a separate delete confirmation in
Passwords (password-edit builds only). F1 shows the active context, including
dialogs and editors; use Up/Down to scroll and F1 or Esc to close help.
Shared text-editing keys, navigation, quit and confirmation keys are fixed.

Optional overrides in config.toml (restart Selio after editing):

```toml
[shortcuts.files]
locations = "Ctrl+D"
parent = "Alt+Up"
open_system = "Alt+Enter"
copy_path = "Ctrl+C"

[shortcuts.passwords]
delete = "Ctrl+D"
edit = "Ctrl+E"
new = "Ctrl+N"

[shortcuts.password_editor]
generate = "Ctrl+G"

[shortcuts.notes]
save = "Ctrl+S"
```

Omit any default assignment. Use Ctrl or Alt with a single ASCII letter,
Enter, Up, Down, Left, Right or Delete. Ctrl+A/C/X/V/Q and the OS launcher
keys Alt+F/P (and on Windows Alt+A/D/O) are reserved (Ctrl+C is permitted only for Files copy_path,
after text-selection copying). The same key may be used in different
contexts; duplicates within one context, unknown settings or invalid keys
cause the entire shortcut map to use defaults with a warning in F1.
Restore all defaults resets the map. System-wide hotkeys are not changed.

Copies/cuts from password management values and generator inputs use the secret clipboard owner (45-second expiry if unchanged), including when a password is masked. Copying is explicit; clipboard history outside Selio remains outside its control.

Choose Set → Editor → Enter manually. Ctrl+V pastes a single-line command or a copied executable path (including Windows backslashes and spaces). Tab fills a matching path; for multiple matches, Tab and Shift+Tab cycle through them, even with no typed filename after a directory separator. Press Enter on a directory to open its completion list, or type the next separator and use Tab. A unique directory already includes its trailing separator, so Tab can immediately continue inside it. Complete the executable path before adding arguments. Use double quotes around paths followed by arguments. Enter saves an executable command; Escape cancels.

### Applications

Open Applications from the main menu or run `selio apps` to open it directly.
Search by the displayed application name (Smart by default); Enter or a click
launches the selected installed entry. Selio closes after the system accepts
the launch. Escape returns to the main menu or closes a directly invoked
picker; F1 describes the current context. An already requested launch is
not cancelled by quitting the picker. If the launcher reports an error, the
picker remains open.

Linux discovers XDG desktop entries, including standard Flatpak and Snap
export directories. User entries take precedence over system entries with
the same desktop-file ID; hidden, restricted or unavailable entries are not
listed. Prefer the standard (unlocalized) application name; familiar aliases use common English names. GIO (`gio launch`, Debian package
`libglib2.0-bin`) launches the exact desktop file; a missing GIO helper is
reported, not replaced with a shell. This does not depend on Rofi, i3, X11
or Wayland specifically. On a minimal installation GIO must be present
to launch Applications (other modes do not require it).

Windows discovers user and common Start Menu Programs `.lnk` files
and invokes the exact shortcut via the Windows shell. The local shortcuts and
enabled Terminal execution alias become searchable and usable as soon as
they are enumerated; slower packaged-app discovery continues in the worker.
The footer shows when further results are arriving. In addition, the
Windows packaged-app catalogue combines Get-StartApps and the Shell
AppsFolder enumeration using registered AppUserModelIDs. Terminal additionally
uses its installed package manifest and enabled per-user wt.exe execution alias
if needed. Activation uses the documented AUMID activation interface, with
shell/Terminal alias fallbacks. If a catalogue is unavailable the other sources
and shortcut list still work; arbitrary PATH commands are not enumerated.
Windows labels are limited to 32 graphemes (plus ellipsis/duplicate suffix);
the original normalized application name remains searchable. Known setup
actions such as adding VPN network adapters and uninstall links are not apps. The search is not an exact replica of Windows Search.

### Running apps

Open Running apps from the main menu or run `selio windows` (the existing
command is retained). In Applications or Running apps, Tab or a click on the
other header label switches modes, preserving the query. Applications displays
concise names rather than launcher IDs; duplicate names get short numeric
suffixes. The active label
is orange and underlined, with a divider between the tabs.
Enter launches an installed app or activates the selected existing window.
Escape closes a direct invocation or returns to the main menu. F1 shows
the current actions. Running apps displays three columns: ID (stable one-based position for the
current snapshot), Workspace and Application (short app name, not document
or browser tab title when the platform exposes an application identity).
A numeric-only query selects the exact ID; other queries use the configured
search mode on application names only, never on workspace labels. Enter
activates the selected window. Filtering does not renumber the rows. The
window list is refreshed when entering the mode;
if activation fails (including an already closed window), Selio remains open.

Linux X11 uses the EWMH client list and activation protocol, including i3
and other compatible window managers. Windows uses native top-level
window enumeration, process names and foreground activation, which the OS may refuse.
On X11 the Workspace column shows the EWMH desktop name or a one-based
desktop index; `All` means sticky and `—` is unavailable. On Windows the
public virtual desktop manager provides membership and GUIDs, not the
Task View names/numbers; show `Current` or locally assigned `Other N`
groups for identifiable windows on another desktop, and `—` when unknown.
Windows may refuse cross-desktop activation; the picker remains open.
Native Wayland window switching is not implemented; Selio reports that
capability as unavailable rather than showing a misleading Xwayland-only
list. No window titles are logged or stored.

### Global application shortcuts

On an active i3 session the installer (with Python 3 and i3 IPC available)
configures Mod+A for Applications and Mod+D for Running apps. It replaces
only simple Rofi drun/window bindings on those keys, including active
included configuration files, or adds unused bindings after checking the
configuration. Existing unrelated bindings cause setup to be skipped.
The installer backs up modified files, validates the configuration,
reloads i3, and rolls back if validation/reload fails. Uninstall restores
the exact managed bindings where possible, not unrelated settings. Other
desktop environments are unchanged. Existing password and file shortcuts
are not altered. Windows registers Alt+A and Alt+D through the existing
per-user listener, along with Alt+P and Alt+F.

### Search modes

Files, Applications and Windows use Rust Common Smart search by default.
Passwords (including `selio pass search QUERY`) always uses Terms: every
space-separated search term must match a contiguous part of the identifier.
For example, `test trz` matches `testy/trzeci/user`, not unrelated identifiers
containing scattered letters. The global search mode does not override this
password policy; other shared search settings still apply.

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
uses Smart outside Passwords. By default Files uses the Files profile (1000 visible results),
Passwords uses Selector (10,000 visible results); the footer reports the full
match count. The CLI writes all matching identifiers. Empty queries browse all
candidates in every mode. Re-enter Files or Passwords to reload settings.
An invalid setting or query is reported without using stale results.

Menu, settings, location selection and Manage passwords keep their existing
literal filters and ordering, so fuzzy matches cannot change field creation
or confirmation behavior.

### File search

Files starts in the working directory on both platforms. Use Tab, Shift+Tab or the header tabs **Files | Recent | Downloads | Network** to switch sources. Recent and Downloads use the same native sources as the file picker described below. Search text stays active between tabs; Files remembers its last directory. Ordinary Files opens the selected file immediately, without marking files or returning paths. Outside Network, click the current path below the tab bar (or press Ctrl+D) to list assigned drive letters (Windows), including mapped network drives, or root, home and mounted storage (Linux). Select a location with Enter or a click; the original file search query is applied to the new scope. Typing in the location list only filters locations. Escape in the location list restores the previous scope and query in either invocation mode. Escape in Files itself returns to the main menu or quits if Files was launched directly. Alt+Up navigates to the parent directory as before. Returning to Files from the main menu within the same session restores the previous tab, scope and query.

Enter opens a text file with the configured editor; Alt+Enter uses the system association instead. If opening fails, Selio distinguishes an unavailable selected path, a missing configured editor and a failure to start an editor/terminal or system opener. A missing editor does not silently change the configuration. Verify Set / Editor or use Alt+Enter.

Directory exclusions are enabled by default, including after factory reset. Add exact directory names (not paths) in Set → Excluded directories. Set → Use exclusions → No explicitly disables filtering (saved as `use_exclusions = false`); Yes enables it again. Existing configurations without an active value use the new default, while an explicit false is preserved. Hidden directory filtering is independent. Enabled exclusions skip matching directory names and their entire subtrees at every scanned level (case-insensitive on Windows, case-sensitive on Linux). The exclusions menu and current list display whether filtering is enabled. Menu and input footers show actions or relevant status, not option counts; actual data lists show matching result counts. Re-enter Files to start a new scan with the changed configuration.

### Password manager

Choose `Set` → `Password manager` → `auto`, `pass`, or `gopass`.
The selection is saved as `password_manager` in `config.toml` and applies
when opening Passwords again, including the existing `selio pass` CLI.
Auto prefers Gopass when installed. Gopass lists its configured stores;
Selio copies decrypted values through its native clipboard module.

### Delete a password entry

In the `password-edit` build, select an existing entry in Passwords and press Ctrl+D (or click the footer hint). The confirmation shows the full identifier. Enter or the delete action removes only that entry; Esc or cancel leaves it unchanged. The search query is preserved and the list is refreshed from the same manager. Ordinary Delete still edits the search text. Deletion works for existing paths of any depth; ambiguous paths are refused. Pass/Gopass perform the deletion without decrypting the value, and earlier revisions may remain in Git. The read-only build has no deletion action.

### Manage passwords

Build with `cargo build --release --features password-edit`. Without this feature, passwords can still be searched and copied, checked against the server and updated by manual confirmed Pull or optional daily Pull. Adding, editing, deleting, password generation and Push are unavailable; Manage passwords remains visible but disabled in the Passwords header. Other Selio functions are unchanged.

In Passwords a single click selects an entry; Enter copies it and closes the picker. Esc clears a nonempty search first, then closes the direct picker (or returns to the main menu). Ctrl+Q quits directly. Use Tab, Shift+Tab or click the header to switch between Passwords and Manage passwords. Returning restores the previous search and selected identifier. Ctrl+E directly edits the selected independent group/subject/field entry; Esc cancels and returns to the list. Ctrl+N opens management at Groups to add a new entry through the existing name/field workflow. Existing identifiers at other depths remain search/copy only (or individually deletable in the full build). Manage passwords is accessed from Passwords, not from a duplicate main menu row. The compact 12.5 logical-pixel footer is used throughout Selio, including the generator, update dialog and file picker; ordinary 16 logical-pixel list/input text stays unchanged. Password shortcuts are grouped including delete. Field editors show Enter: save (Ctrl+S for notes), Esc: cancel and the separate overwrite confirmation. For Gopass editing, use a version supporting `show --noparsing --unsafe --nofuzzysearch`.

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


### File picker

`selio pick [DIRECTORY]` opens the same Smart file search in caller-owned
selection mode. It is synchronous, does not open files, and returns only
confirmed paths via NUL-delimited stdout (native path bytes on Unix, UTF-8
on Windows). An empty stream means cancellation; errors use a nonzero
exit status. Use `selio pick --single [DIRECTORY]` for a caller requiring
one file. Ordinary Files shares these tabs and the source navigation, but
Enter opens the active file instead of returning selected paths.

Select by click, Ctrl+click/Ctrl+Space, or extend and shrink a range with
Shift+Up/Down or Shift+click. Space toggles the active file when the list
has focus (initially, after Up/Down, or after clicking a row). Typing or
clicking Search returns to text editing, so spaces remain usable in queries. Full-row selection colour, with an underline
for the active row, avoids checkboxes. Arrow keys move the active row;
filtering and changing scope preserve explicitly selected paths.
Enter confirms files or enters the current directory; Ctrl+Enter or the
Open button confirms the existing file selection from any row. Escape
first backs out of temporary views, then clears marked files without
changing the query or scope; with no marked files it cancels the picker.
Ctrl+D changes location, never deletes a file. Confirmed files
are revalidated; no file is automatically opened or copied.

Switch **Files | Recent | Downloads | Network** with Tab, Shift+Tab or by clicking
a tab in either mode. A shared query persists as sources change; in pick
mode marked files persist too. Files
remembers its last root. Downloads searches the native download directory
recursively, newest entries first when Search is empty (modification time
where available, creation time otherwise; unknown dates last). The Downloads and Network
lists have a separate Modified column in local time (YYYY-MM-DD HH:MM). An
asterisk marks a creation-time fallback and a dash marks an unknown date. A
nonempty query uses the configured file matching and ranking. Linux reads
XDG_DOWNLOAD_DIR from user-dirs.dirs (only an
existing conventional Downloads directory may be used if unconfigured);
Windows uses FOLDERID_Downloads. If disabled/unavailable, it reports an
error instead of silently scanning the home directory. Recent reads the
native recent-file history, newest first when the search is empty (GTK
XBEL on Linux; existing Recent-folder shortcuts on Windows). The list
contains existing files only, not folders or web URLs, capped at 2000
before the configured search result limit. History availability depends
on applications and OS settings; Selio does not create, clear or upload
history. Entering a directory from Downloads or choosing a different
location outside Network switches to Files. Esc in Locations returns to the prior tab.

System light/dark palette and the optional XDG FileChooser backend are
future stages. Existing system file choosers and global shortcuts are
unchanged.


### Global file chooser (Debian i3 pilot)

The default remains the system file chooser. After the one-time registration
described in BUILD.md, select **Set / Global file chooser / Selio** or run
`selio set global_file_chooser selio`. Choose **System default** or run
`selio set global_file_chooser system` to restore the previous configuration.
This applies to XDG FileChooser portal clients only. Simple open-file requests
use Pick, starting in the user's home directory rather than the calling
application's remembered upload folder. Explicit CLI Pick/Files directories
are unchanged. Save, directory selection and unsupported filters/options
use GTK. Direct toolkit dialogs are unaffected. The current pilot does not
attach Selio to the caller's parent window or reproduce custom dialog titles.
Windows and other Linux desktops keep their existing chooser.


### Network storage

The Network tab in Files and Pick discovers already-mounted CIFS/SMB3
shares on Linux, remote drive letters on Windows, and SMBFS mounts on
macOS. It does not scan the LAN, mount new shares, request credentials,
or enumerate folders exported by a local Samba server. Unmapped UNC
locations and GVFS-only shares are not included in this initial version.
One share opens automatically; choose among several through the path
header or the current Locations shortcut (Ctrl+D by default). Re-enter
Network to refresh the mount list. No share is silently substituted by
home or a local disk. Inside Network, directories and Alt+Up remain
within the selected share, with the root leading back to the share list.
Network uses the same newest-first empty-query and Modified date rules
as Downloads; queries use configured search ranking. Discovery and
recursive scanning run off the UI thread; opening or validating a file
on an unavailable server is still subject to OS network timeouts.


### Windows clipboard picker

Windows has no XDG-style system chooser override in Selio. The existing
system dialogs remain in place. To enable the optional shortcut, choose
**Set / Global file chooser / Selio (clipboard)** on Windows. The running
installed listener registers Alt+O within about one second; it unregisters
the shortcut when the setting is returned to System default. Alt+O is not
registered by default. Configuration: `global_file_chooser = "clipboard"`
(on Linux use `"selio"` for its different portal integration).

From the target application, press Alt+O, use Files / Recent / Downloads /
Network and the normal Pick selection keys, then confirm with Enter or
Copy. The selection replaces the clipboard with Windows file-list data
(CF_HDROP, copy effect) and quoted absolute paths as Unicode text.
Use Ctrl+V in an application that accepts pasted files. Otherwise open
the target application's ordinary Open dialog, focus its File name field,
paste the paths and confirm there. Applications may restrict formats,
multi-selection, path lengths, or clipboard pasting; Selio never sends
keys or uploads, moves, or opens the files on your behalf. Esc before
confirmation leaves the previous clipboard untouched. Clipboard behavior
and history/sync are controlled by Windows.

If the shortcut conflicts or the listener is not running, use
`selio.exe pick-clipboard` directly from the installed executable location.
This explicit invocation is available even with the system chooser
selected. The original `selio pick` stdout protocol is unchanged.


### Password repository status and configuration

Passwords has five tabs: Passwords, Manage passwords (disabled in the
read-only build), Sync, Repository and Settings. Use Tab / Shift+Tab or
click the headers. Sync shows download/upload counts; Enter checks and previews
incoming changes, then a separate Enter confirms the download. In the full build, Ctrl+P prepares an upload and shows
the net counts of changed, new and deleted encrypted entries plus any other
changed repository files, compared with the last verified central commit.
Renames count as a deletion and an addition; repeated edits count once.
Enter (Yes) confirms; Escape (No) cancels. A fresh server fetch must still
match the confirmed comparison before an upload can start. If the server
has changed, review the new status and confirm again. SSH uses the existing
agent/key or prompts when necessary. Selio uses Git's configured OpenSSH
executable (GIT_SSH_COMMAND, core.sshCommand, GIT_SSH, or ssh in that order)
instead of replacing it with another client. For custom SSH options use
the user's SSH config; shell commands/wrappers and arguments in these Git
settings are not supported. Native Windows askpass depends on the installed
OpenSSH version. Only already committed changes on the
configured branch are sent. The read-only build cannot upload.

Repository Overview shows the selected password manager, local store, entry
count, commits to download/upload and the last successful comparison date.
Failed checks preserve that date and show a warning; unknown counts are not
zero. Uncommitted local changes are shown only when present. Details separates
local password repository identity, branch and access from the remote URL
(with credentials removed), branch and last remote commit author/date. Commit
time is displayed in system-local time. Check now fetches the configured
branch without applying it to password files.

Settings has Selio and Manager sub-tabs. Selio selects the password manager
and enables/disables automatic pull. The old password_auto_check setting is
retained as the enable flag; the previous configurable interval is ignored.
Manager options follow the selected provider. Full installation initializes
native Gopass autosync/autopush to false once and verifies the settings.
Gopass operations use --nosync; local commits remain enabled. In the full
build, each changed entry in the main Git-backed store must have a verified
local commit. Selio checks Git identity and the clean working tree before
writing; if the provider leaves only the intended encrypted entry pending,
Selio commits that exact file. A provider commit is not duplicated. Unrelated
pending files, conflicts or an unverifiable commit are reported, not silently
committed. No automatic push occurs. Plain non-Git stores are not initialized
by Selio. The read-only
build does not edit native Gopass settings. Existing Git remote and branch
configuration are read, not edited by Selio.

At the first GUI startup each local calendar day, a short-lived detached
helper attempts to download updates from the main password store, even when
Passwords is not opened. No service or periodic timer is installed. It can
finish after the picker closes. A process lock serializes Selio transfer jobs;
the attempted day is persisted before network access in password-check.toml
(next to config.toml). This file is disposable; a missing or invalid record
causes one fresh automatic attempt on the next launch, even on the same day.
Automatic pull must be enabled. An authentication or connection failure
does not prompt automatically; use Check now or Pull. No password files or
Git history depend on this TOML.
The same TOML stores a single last successful comparison (local and remote
commit IDs, ahead/behind counts, timestamp and verified server endpoint).
A later failed or interrupted attempt records its error without erasing
that comparison. On reopening, values are recomputed against the last
known remote commit and shown as plain numbers, with the last successful
check date; if that object is missing, a warning identifies historical counts. A successful comparison replaces
the snapshot. Older failed snapshots without a remote commit need one
successful Check now or Pull (automatic or manual). No password, credential or history is
stored.
The local password list loads immediately, without waiting for the startup
job. After a transfer finishes, an open password list refreshes in the
background, retaining the search and selected entry if still present.
Editing and the other password tabs wait for the startup transfer to finish
to avoid changing the store during a download. Later launches on the same
day skip the helper entirely when no transfer is in progress; changing the
store during that day leaves manual Check now and Pull available.
If the connection fails, no automatic retry or prompt is made that day;
manual Check now and Pull remain available. Automatic pull can be disabled.
Both variants may download changes; only the full variant allows local edits.

Fetch is limited to the configured SSH remote and branch, into a private
local ref refs/selio/password-check (normal remote-tracking refs are not
changed). The daily download only applies clean fast-forwards. In Sync,
Enter fetches the latest comparison and previews incoming commits and net
entry changes, without modifying local entries. Enter confirms the existing
Pull preview; Esc cancels it. Selio rechecks the exact repository and both
commit tips before applying the approved changes. If no updates are available,
or the transfer succeeds, is cancelled or fails, Sync shows the result.
Explicit Pull in either variant can also merge divergent histories into one local merge
commit if both sides' committed files can be preserved. It requires a clean
worktree, one common merge base and a Git identity; different changes to the
same path are refused, even if a text merge driver could combine them.
Selio verifies the merged tree before committing, aborts unsuccessful merges
and reports if it could not restore the clean state. No rebase, stash, force
push or automatic upload. Manual upload fetches the
current upstream first, refuses dirty/diverged repositories and changed
confirmation targets, and pushes one exact commit to one matching SSH
destination without force, tags or automatic staging. The same lock prevents
Selio editing/deletion and network transfers from racing across windows.
Local edits refresh comparison counts without contacting the server or
changing the last server-check date. External Git/provider processes are
not governed by Selio's lock. Native SSH trusted host checks remain
strict; automated authentication is silent; explicit checks, downloads and
confirmed uploads may open Selio's SSH askpass. It identifies standard SSH
key-passphrase and server-password prompts, retains the original sanitized
SSH question, and starts masked. Click the eye or press F2 to show/hide the
response; losing window focus masks it again. Git author name and email are
not SSH credentials. Do not rely on this as a network
sandbox for external Git filters, tools or other processes.

All list footers use the same compact renderer: yellow shortcut, grey
action, grey status and separators. Hints describe the active view.
