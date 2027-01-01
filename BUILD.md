# Build and test

Install stable Rust with Cargo. From the repository root:

```sh
cargo test
cargo build --release
```

The desktop executable uses winit, softbuffer and fontdue. The search core remains independent of GUI libraries. Commit the generated Cargo.lock after the first successful build. Pin the verified toolchain before establishing CI.

Future CI: native Linux and Windows builds, formatting, Clippy, tests, security audits and Android build/device validation. Never use a real password store for mutation tests.

Source builds use public GitHub dependencies. Test the read-only CLI with `cargo run -- pass list` and `cargo run -- pass search QUERY`. Copy only after verifying the selected identifier. Selio handles clipboard expiry; decrypted values pass through memory and private pipes.

The desktop GUI uses software rendering with X11/Wayland support. Run `selio` for the menu or `selio pass` for the password picker. Set SELIO_FONT to a local TrueType font if automatic lookup fails. No fonts are bundled. Verify shared text editing on both desktops and with both feature variants. Test Set / Exclusions / Add, Manual editor, Files and password search, management names, ordinary fields, masked/visible password, multiline notes and generator Length/Include/Exclude. In each input insert in the middle, navigate with Left/Right/Home/End, select with Shift+arrows and mouse drag, copy/cut/paste selected text, and edit long Unicode values with combining marks/emoji. In Files verify Up/Down and incremental ranking and Ctrl+C with and without a text selection. In notes verify line navigation, Ctrl+Home/End and Ctrl+S; in the generator verify Tab and numeric validation. Use only dummy secrets for clipboard tests (expiry after 45 seconds if unchanged). Verify the editor separately on both desktops: paste a native executable path with spaces using Ctrl+V, cycle directory and file names using Tab and Shift+Tab (including empty or ambiguous prefixes in C:/Users/ and C:\Users\), descend into a selected directory with Enter or a separator, and save a quoted path with arguments. Verify opening a text file with the configured editor. Android, IME and accessibility remain unverified. A graphical GPG pinentry may be needed.

For local development, test with `./target/release/selio` (Windows: `.\target\release\selio.exe`). Keep the installed executable separate from development builds.

Run `selio files [DIRECTORY]` to search a directory. On Windows, Files starts in the working directory as on Linux. Click the current path in the scope header or press Ctrl+D to open the location list. Verify header clicks in nested directories, during file scanning, at different DPI scales and with long scope paths; the F1 hint and search field must not open the list. Verify switching between C: and another local drive or mapped network drive (e.g. W:), typing a drive letter to filter without changing the prior Files query, selecting a location with that query restored, Escape restoring the prior root and query in either invocation mode, and GUI errors for an inaccessible assigned drive. Check that opening and copying paths work on the selected drive. On Linux, verify that Files still starts in the working directory and Alt+Up still navigates to the parent. On both platforms verify that exclusions are enabled by default and after factory reset in a disposable configuration. Add site-packages to the exclusions, check the enabled/disabled footer (no menu option count; matching names counted on the current list) and verify that Use exclusions = Yes removes matching directory subtrees on a new Files scan while No permits them.

## Developer shortcuts (optional)

Install Just 1.40.0 or newer (Debian 13: `sudo apt install just`; Windows: `winget install --id Casey.Just --exact`). From the repository root, `just` lists the tasks. Windows uses the existing Windows PowerShell; Linux uses the default POSIX shell. Just is not a build or runtime dependency of Selio.

Typical development loop on Linux:

```sh
just patch ~/Pobrane/selio-change.patch
git diff
# Verify the installed application manually.
just commit "Describe the change"
```

On Windows, receive the committed changes and test/install them:

```powershell
Set-Location "$HOME\selio"
just sync
```

`just patch PATH` switches to develop, checks and applies the patch, runs both locked test suites and runs the existing full-variant source installer. Supply a full path (quote paths containing spaces); on Windows this can also be used with an explicit Windows patch path. `just sync` switches to develop and pulls fast-forward only before the same tests and installation. Close Selio before either command. A failed stage stops subsequent tasks; if tests or installation fail after applying a patch, the source changes remain. Fix the issue and run `just test` / `just install` rather than applying the same patch again.

`just install` installs password-edit; `just install-readonly` deliberately installs read-only. Source installation is for development and does not publish an update. `just commit "Message"` switches to develop, checks whitespace, stages tracked changes and any explicitly staged new files, commits and pushes develop. Review `git status` and `git diff` and test manually before invoking it. For release tasks see RELEASE.md. Existing direct commands remain supported.

Validate the command definitions locally with `just --list` on both systems. No separate Just test script is required.

## User installation

For source installation, use the commands below. Ready-built packages and publication instructions are in RELEASE.md. Install stable Rust, Cargo and the platform build prerequisites first. Close Selio before installing or uninstalling. The scripts build the selected variant with the committed lockfile; no administrator rights are needed. Pulling source or running a development build does not replace the installed version. To use tested changes from the current branch immediately, close the picker and rerun the source installer below on each machine (choose the same feature variant). On Windows the installer also restarts the installed hotkey listener. No new release or tag is required for a local development installation. Re-run the installer to update or switch variants. Configuration and password stores are preserved. Installed x86-64 builds also offer on-demand binary updates in Set / Update; see RELEASE.md.

### Linux

```sh
sh install.sh --password-edit  # or sh install.sh for read-only passwords
```

Installs a separate executable in `~/.local/bin/selio` (replacing the old development symlink if present) and a desktop menu entry. The generated desktop entry uses the absolute installed executable path, so XDG application menus do not require `~/.local/bin` in the session PATH. Bare command-name launchers (for example Rofi run mode) and shell invocation by name still require that directory in their PATH; application launchers such as Rofi drun use the desktop entry. The optional i3 helper configures Mod+A and Mod+D only in the active i3 session (Python 3 required); existing Alt+P/F bindings are user-managed. Other desktops are not modified. Run `sh uninstall.sh` to remove the installed executable and menu entry. Development builds no longer replace the installed executable; use `./target/release/selio` to test them.

### Windows

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\install.ps1 -PasswordEdit
```

Omit `-PasswordEdit` for read-only passwords. Before upgrading, close any open Selio window and copy non-secret text to replace the previous clipboard contents if needed. The installer refuses to overwrite an active installed picker or clipboard-owner process. The installer copies both executables into `%LOCALAPPDATA%\Programs\Selio`, creates a Start menu shortcut and starts a per-user hotkey listener (also at login). Alt+P opens Passwords; Alt+F opens Files; Alt+A opens Applications; Alt+D opens Running apps. A registration conflict is reported in a dialog without disabling the other registered shortcut. Verify all four hotkeys after installation. Run `powershell -NoProfile -ExecutionPolicy Bypass -File .\uninstall.ps1` with Selio closed to uninstall.

### Release checklist

On Windows verify differently-cased directory exclusion names, Ctrl+V and ordinary/secret clipboard copies (including expiry during temporary clipboard contention), and a reinstall after ordinary text copying. On both systems run `cargo test --locked`, `cargo test --locked --features password-edit` and install each variant in turn. Verify menu, password search/copy, file search, shortcuts, editing/generator in a disposable store, GUI scaling, reinstall and uninstall. Verify configuration and password store preservation. Run `sh tests/install-linux.sh` for the isolated binary installer smoke test. Follow RELEASE.md to package, verify, tag and publish.

## Optional password management

Build with `cargo build --release --features password-edit` to enable Manage passwords editing. The default build retains password search, copy, repository status, Check now and both manual confirmed and optional daily Pull. It excludes local password management, generation and Push; other Selio functions are unchanged. Management reads and saves one selected field under `group/subject/field`. The root TOML array `password_fields` supplies the suggested names and order. Other path depths remain available in ordinary search.

Run `cargo test` and `cargo test --features password-edit`. For manual checks use isolated disposable Pass and Gopass stores with test keys. Verify the selected backend and store first, especially when using auto. In each disposable store verify ordinary Delete edits the query, Ctrl+D and footer click show the full selected identifier, Esc cancels, Enter confirms once, the query survives and neighboring entries remain. Test a legacy identifier and one file with a same-name subdirectory if supported. Check that the read-only build offers no deletion action and that a failed or stale deletion does not leave a usable stale result list. Do not expect historical Git versions to be erased.

1. Check that the default build still searches and copies. Manage passwords must be visible but greyed out in the Passwords header; clicking the tab, Tab, Ctrl+E, Ctrl+N and Ctrl+D must not open mutation actions. In the full build, search for a test entry, select it, switch via Tab or click, return, and check the same query and selected identifier. Ctrl+E must open that exact field and return to the same selection on cancel/save. Ctrl+N must open Groups; add a disposable entry using the existing workflow, return to Passwords and find the new entry. Legacy identifiers must refuse direct editing. Esc from manage hierarchy goes back one level, then returns to Passwords; direct Passwords Esc closes.
2. Cancel a new path and reject an empty save. Check that neither creates files.
3. Save a dummy password with Unicode, leading and trailing spaces and punctuation. Toggle the eye while typing and pasting. Reopen and verify the exact value independently with the provider.
4. Cancel the overwrite prompt, then cancel editing. Verify the original. Repeat and confirm a change. Try a failed decryption and a concurrent change before saving.
5. Round-trip multiline notes with Ctrl+S and check line endings. Check ordinary fields with Enter. Verify errors in the window and absence of test values in logs and process arguments.

## Linked worktrees and local relocation

On the Linux development host, use ~/tools/selio and ~/tools/edutor as primary checkouts; other absolute paths remain supported. Linked worktrees under ~/tools/worktrees are for isolated refactoring. Run just apply PATH to apply a patch to the current checkout without changing branch or installing, just test for native tests and just build for an uninstalled release build. Use just install, patch, sync, commit, promote, release and publish only in the primary checkout. Source installers refuse linked checkouts; ordinary extracted binary packages still work. Server paths on mygit/debserver are unchanged.

## Rust Common integration

The matching and filesystem crates use tag v0.1.2 from
https://github.com/python-edu/rust-common.

Building Selio no longer requires access to the private mygit
repository for shared libraries. Commit Cargo.lock.

Check the Rust Common API and project status before updating
dependencies. Pin all shared crates to the same validated tag.
Test after an update. Do not duplicate shared implementations.

Documentation: http://docs.lan/rust-common.html

## Repository synchronization

- origin: private mygit repository.
- github: public https://github.com/python-edu/selio.git.
- After just commit: git push github develop
- After just promote: git push github main
- After publishing a release on mygit:
  git fetch origin --tags
  git push github --tags

Never force-push or rewrite published tags.
The existing binary release workflow remains unchanged.

### Smart search verification

Run both locked Cargo test suites. With disposable files named config.toml,
config2.toml, other.py and a nested directory, verify default Smart finds
config.toml for `cfg`, matches are highlighted, and changing or erasing an
active query restores the full applicable corpus. Test regex `\.py$` and an
invalid pattern, then return to Smart. Change `[search].mode` in config.toml,
re-enter the mode, and verify exact/terms/fuzzy/regex behavior, result limits
and counts. Check query preservation across locations, cancellation during a
large scan, selection by native path, and opening/copying matching entries.
Check Passwords and CLI with dummy identifiers, both feature variants, and
verify Set changes to root keys preserve an explicit [search] table.
Measure responsiveness and memory on large Linux and Windows trees before
claiming performance parity.

Verify directly launched `selio files` and `selio pass` (including Alt+F and
Alt+P) exit on Esc from the root picker and do not show the main menu. In
the location list, help, pending copy or delete confirmation, Esc first
cancels that view/action without quitting. Hold Esc in the location list
and ensure the subsequent key repeats do not close Files. Run `selio` without arguments, enter Files or Passwords, and verify Esc
returns to the main menu; Escape in Files / Locations restores the previous
scope and query. Ctrl+Q always exits unless an existing write guard applies.

For file opening use disposable text files: verify an existing configured
editor, a missing editor executable (clear GUI error, then Alt+Enter to
use the system opener), and a selected path removed after discovery. Do
not read or log file contents during diagnosis.


### Context shortcuts verification

Use both feature variants. In Files Ctrl+D opens locations, Esc restores
the scope/query (including direct mode), and Ctrl+C copies selected query
text or the full path if no text is selected. In Passwords Ctrl+D opens
confirmation only in the password-edit variant; Esc cancels and ordinary
Delete edits the query. Verify Ctrl+Delete is no longer the default.
Use only a disposable password store. Hold Enter, Esc, F1 and Ctrl+D and
check no repeated activation of another view; extra modifiers must not
trigger an action. Open F1 in Files, locations, Passwords, settings,
manual editor, field, generator, deletion and update dialogs; keyboard
and pointer actions cannot reach the hidden view. Scroll help at minimum
window size. Verify guarded quit and update cancellation without publishing
or changing the update source.
Override locations and delete to Alt+D in TOML and restart; test both
contexts independently, including labels and clickable deletion footer.
Create a same-context collision or a reserved key, restart and verify
defaults and warning; restore all defaults and verify reset. Check both
variants and ordinary Set changes preserve explicit [shortcuts] tables.


### Applications verification

Linux: check `command -v gio` (Debian: libglib2.0-bin). With both feature
variants, open the main menu and direct `selio apps` from terminal and
application menu/hotkey. Verify visible apps, localized name search,
Smart and exact modes, duplicate names, hidden entries, user overrides,
Flatpak/Snap exports if installed, no results and Escape/F1 behavior.
Launch known benign GUI apps (e.g. browser or text editor) by Enter and
click; verify the picker closes after the system accepts the launch.
Test a terminal launcher if the installed terminal supports it.
For failure testing use a disposable desktop entry with an absent Exec
program (do not launch arbitrary or untrusted desktop files); verify
the picker stays open with an error. Reopen after adding/removing entries.
Windows: verify user and common Start Menu shortcuts, nested groups,
duplicate names, and a broken disposable .lnk. Packaged Windows apps (including Terminal) are discovered by Get-StartApps; verify a packaged entry launches, and that ordinary shortcuts still work.
On Windows, time Alt+A from launch to usable local list and then to the
complete catalogue. While "Finding more..." is shown, search and launch a
classic shortcut, switch tabs, or press Escape. Verify query and selected
app survive the final snapshot. Test Terminal alias/package activation and
reopen after adding or removing a shortcut.
Run both locked
test suites and installer tests; retain existing Files/Passwords checks.


### Windows (running-window picker) verification

On X11/i3 and Windows, open at least two applications and multiple windows
of one application. Invoke selio windows, verify a searchable list of
individual windows, no own picker or desktop/dock entries, and Enter
activates the selected existing window (including another workspace or
minimized window). Close one listed window externally and verify selecting
it does not launch a new process or silently close on failure. Tab and
header switching should preserve the query and refresh discovery. Test Esc
from a direct invocation and via the main menu, F1 and held Tab. Verify
the unsupported capability message on Wayland. Run both locked test suites;
keep existing Rofi bindings until manual switching verification succeeds.


### Application shortcuts and active-tab verification

On Windows verify Terminal appears in Applications when installed, launch it,
then activate the running window in Running apps. Check both direct hotkeys,
Alt+A and Alt+D, at login and after reinstall; verify Alt+P/F remain working.
On both platforms check Tab and mouse switching, query preservation, the
orange underlined active label and the separation between labels at each DPI.

On i3 test installation with the active included Rofi config, verify Mod+A
and Mod+D, and verify other Rofi bindings are unchanged. Ensure an unrelated
binding is not overwritten, repeat install is idempotent, validation failure
rolls back, and uninstall restores the previous shortcuts. The isolated
installer test stubs i3 IPC and validation; real i3 reload needs native testing.


### Running apps columns

On i3 name two workspaces and open several windows of one application.
Confirm the rows show each actual workspace label and short application
name (no tab titles or terminal directory paths). Filter by ID 3; only ID
3 should remain, without renumbering. Filter by application name; matching
IDs remain stable, and the workspace label is not a search field. Check
zero, unavailable IDs, keyboard/selection, clicks on the column header,
and scrolling with DPI scaling. Duplicate installed application names
should have short numeric suffixes rather than IDs or paths; test Google
Drive, Chromium, Brave and Terminal where available.

On Windows check application names derived from the process identity,
Current/Other group labels on multiple virtual desktops, unavailable
membership, and whether the OS grants foreground activation. The public
virtual desktop API does not provide Task View ordering/names; the Other
numbers are snapshot-local group labels, not OS desktop numbers.


### Windows packaged catalogue follow-up

Verify Terminal is displayed and searchable as Terminal even with localized
package names. Enter should activate the installed application, not execute
the search text. Verify another installed Store app, normal Start Menu
shortcuts, short labels, Visual Studio prompt names and excluded VPN setup
links. In Windows PowerShell, compare the catalogue with Get-StartApps,
Get-AppxPackage -Name 'Microsoft.WindowsTerminal*' and the presence of the
per-user Microsoft/WindowsApps/wt.exe alias. Check that the Linux list is
unchanged. Both locked suites and a native Windows launch test are required.


### File picker core verification

From a terminal, run `selio pick "$HOME"` with stdout captured by a caller.
Select two harmless files using Space on list focus, Ctrl+Space, Ctrl+click
and Shift+Up/Down; toggle the same file off, verify held Space cannot toggle
repeatedly, and type a multiword query including spaces after clicking Search;
shrink a range, type another query, and confirm the stored paths with
Ctrl+Enter. Verify a plain click selects but never opens the file.
Use the clickable scope header/Ctrl+D and escape without losing selection.
Enter a directory with Enter; Ctrl+Enter or Open confirms previously
selected files from any row. Esc with a selection clears all marks while
keeping the query and scope; a second Esc cancels and stdout is empty.
Holding Esc must not close after clearing. Ctrl+Q still cancels immediately.
Repeat with `selio pick --single DIRECTORY`, ensuring at most one file is
returned. Test spaces and non-ASCII names, and a file removed after
selection. On Windows check the byte stream via a non-interactive caller
rather than PowerShell text redirection. Ordinary Files, Apps and
Passwords behaviour must remain unchanged. No portal installation is
required for these tests; test both native platforms.


### Picker source tabs
On Debian verify that Downloads displays the result of `xdg-user-dir DOWNLOAD`
and on Windows verify a redirected Downloads Known Folder. No path is
hardcoded to the user's language. Test an unavailable/disabled download
directory with a disposable XDG configuration; Files and Recent must remain
available. Open harmless documents with a history-aware application or
Explorer, then verify Recent (most recently opened first without a query).
Linux may have no XBEL history; this is a valid empty result. Check that
stale records, web URLs, credential directories and hidden/excluded paths
do not appear. Test Tab/Shift+Tab and mouse tabs, path header/Ctrl+D then Esc
from each tab, query persistence and selecting files from multiple tabs.
Entering a Downloads subdirectory or choosing a location must switch to
Files; returning to Downloads restores its native root. Verify result
paths are returned once (including Windows verbatim vs ordinary drive
paths), no external file opening, and no new system portal registration.
The existing locked quick-xml version is a Linux-only direct dependency.

Verify that the Windows file scope header and Recent labels use ordinary drive
and UNC notation without a verbatim prefix. Actual selected native paths
remain unchanged (including extended-length paths).


### Shared tabs in ordinary Files
Run from the main menu and using the direct Files shortcut. Cycle all four
tabs with Tab, Shift+Tab and mouse clicks, keeping the query. Verify that
Space still inserts a space in ordinary Files, while Enter, mouse click,
Alt+Enter and Ctrl+C retain original file-opening/path-copy behaviour.
Check Ctrl+D and the scope row (below tabs and F1), then Escape in Locations
from Files, Recent and Downloads, including an empty query or unavailable
Downloads. Selecting a location switches to Files. Enter a Downloads
directory and cycle away/back: Downloads resets to its native directory;
Files remembers the entered directory. Esc from a direct Files session
quits, whereas Files entered via the menu returns to the menu and reopening
restores the previous tab and query. Repeat existing Pick checks, including
multi-selection/Space/Esc and stdout; no new dependencies or hotkeys.


### Downloads chronological browse
In both Files and Pick, create or download a new harmless file outside the
alphabetic top hits and verify it appears first in Downloads when Search
is empty. Browse a nested directory, test the result limit and search for
an older file not shown initially. Clear the query to recover descending
date order. Files and Recent must retain their own selection and sorting
policies. Modification time is used where supported, otherwise creation
time; equal dates use native path order and unknown dates are last.


### Opt-in Debian i3 portal pilot

Install Selio normally (the helper and descriptor are installed but dormant).
On Debian with GTK as the FileChooser backend, install the system Python
dependencies and register the static descriptor once:

```sh
sudo apt install python3-dbus python3-gi
sudo install -Dm644 "${XDG_DATA_HOME:-$HOME/.local/share}/selio/selio.portal" \
  /usr/share/xdg-desktop-portal/portals/selio.portal
selio set global_file_chooser selio
```

Close active portal dialogs first. The helper restarts the user portal, not
the desktop. Close/restart the browser if it caches portal discovery.
Test uploading one and multiple files, cancel, verify save and directory
selection still use GTK. Application-specific filters may also trigger GTK.
To revert: `selio set global_file_chooser system`. Check the original portal
config is restored byte-for-byte; if edited while active, the helper refuses
to overwrite changes and retains its state and backups. For diagnostics:
`journalctl --user -u xdg-desktop-portal.service -n 80 --no-pager`.
The static descriptor may remain installed when disabled. It is not selected
by default on i3. No system changes are made by ordinary installation.
The opt-in helper currently requires an i3 session with GTK as the
unambiguous or explicitly configured FileChooser backend. Other portal
interfaces (for example Secret and ScreenCast) keep their existing selection. This is a D-Bus portal, not an X11 hook; Wayland
sessions need separate integration and testing. The existing in-app updater
only replaces the binary; use the full installer for the new portal assets.


### Downloads date column
In both Files and Pick, switch to Downloads. Check that the Modified column
shows local date and time for each file, follows the correct row after
searching/clearing the query, and does not overlap a long name. Compare with
the OS file properties; a creation-time fallback has an asterisk and
an unknown timestamp has a dash. Test clicking, keyboard range selection,
scrolling and switching to Files/Recent (no date column there). Repeat on
Windows to verify native time zone conversion.


### Network tab
Test with an already-mounted SMB share (Debian: `findmnt -t cifs,smb3`;
Windows: a mapped remote drive; macOS: an smbfs volume). With one share,
Network opens the share root and shows the Modified column. With several,
select by path in the temporary share list; Escape returns without closing
the app. Ctrl+D or the path header reopens the list. Navigate to a nested
directory, Alt+Up back to the root and again to the share list; switch back
to Files and verify its remembered scope is independent. Test search,
multiple selection in Pick, a returned native file path, no shares and a
disconnected share: tab switching/closing must remain responsive during
discovery and scanning. Explicit file opening or confirmation can still
wait on the OS. Native macOS build/run remains to be verified.


### Windows clipboard picker smoke test

Install through the existing Windows installer and verify the four
existing hotkeys. In the default setting Alt+O must not launch Selio.
Enable Set / Global file chooser / Selio (clipboard), close Selio and
wait one second. Alt+O should launch Copy files. Select one harmless
file and then several (including spaces, Unicode and a mapped drive)
and press Enter or Copy. Paste into an application accepting file-list
clipboard data; verify the ordinary Open dialog File name field also
accepts the quoted paths for its supported selection options. Test Esc
twice after marking files and verify the previous clipboard was not
changed. Confirm that file contents are never moved/deleted by Selio.
Switch to System default and check Alt+O is released, then enable again.
Check an occupied shortcut reports a conflict without affecting the
other four. Verify the opt-in survives a fresh login and installer
upgrade. The native paste behavior depends on the target application.

For repository status, test both variants against a disposable SSH bare
repository with fake encrypted files, a configured upstream and a trusted
host key. Verify equal commits, local pending edits, different server tip,
missing SSH identity and offline server; a failure must never appear as
synchronized. Verify the status check leaves HEAD, worktree and tracking
refs unchanged. Confirm Tab and Shift+Tab traverse enabled password tabs,
and Esc from a settings editor returns to the password Settings tab. Verify color and
context of footers in all screens including Files, Recent, Downloads,
Network, picker, settings, applications and help.

Verify all five password tabs and the Repository audit Overview/Details on
both OSes and both build variants. Pull and Check now remain available in
both builds when the store is configured; Push and Manage passwords are
unavailable in readonly. Confirm unavailable transfers without a Git store
or configured upstream are reported safely.
Test the daily Pull toggle, persistence, manual checks with automatic Pull
disabled, and automatic discovery. Test provider/store changes and Git
configuration writes only against disposable stores.
Check keyboard and mouse controls and long paths at minimum size and high DPI.
Use a disposable repository to check clean/dirty status, missing upstream,
offline SSH and differing commits; local information must remain available
when the server cannot be reached. Do not copy secret values or remote URLs
into a test report.

Verify Repository Left/Right immediate view switching, Enter check now, and mouse controls.
Verify separate attempt/success times after failed checks, local/inherited Git
identity, sanitized SSH diagnostics and installed-provider choices.

Test daily scheduling across two launches, manual check bypass, stale/cached labeling,
settings groups and native Gopass settings using a disposable configuration.

### Settings sub-tabs and contextual quit hints

In Passwords / Settings, use Left/Right or click Selio, Git and Manager.
Tab still switches the main password tabs; Esc leaves Settings, while Esc
from a setting editor returns to the selected sub-tab. Verify Pass and Gopass
settings differ. In both builds, check the footer and Ctrl+Q in help, Set
and its subpages, Locations, password sub-tabs, and Files/Passwords/Apps
opened from the main menu. Direct root pickers and the main menu must omit
Ctrl+Q while Esc closes; a marked file picker must show Ctrl+Q until the
selection is cleared. In the full build also check password editing,
generator, overwrite and delete confirmation. No quit hint during critical
writes/install. In updater check/download Ctrl+Q must quit after cancellation
and cleanup, whereas Esc returns. Check narrow windows and the clickable
password delete hint.

### Repository snapshot and provider-local operations

Run Check now on a disposable SSH-backed store. Close and reopen Selio
within the configured interval: the same endpoint must appear marked as
last check, with no new SSH check. A failed check must not show a cached
endpoint as verified. Verify an older snapshot without an IP prompts for
Check now. Repository Details must omit Pull / Push. Compare local HEAD
metadata against git show --no-patch --format=fuller HEAD. With disposable
Gopass storage, test both auto flags enabled/disabled and verify blocked
writes when a flag cannot be read; after disabling both, edits may commit
locally but must not advance the remote ref. Test both supported OSes and
Pass as a regression check. Do not test with production password entries.
For a disposable main Git-backed store, test add/edit/delete with a configured
Git identity and verify one local commit per operation, including when a
provider stages but does not commit the encrypted file. The central ref must
remain unchanged until manual Push. Test a missing Git identity, dirty tree,
unrelated pending path and failed commit: no automatic recovery of unrelated
files, no false success message. Verify the non-Git and read-only variants
remain usable without creating a repository.

Press Enter in both Repository views while idle, during store discovery,
during an automatic audit and during a manual check. Confirm the request
bypasses the daily cache, queues at most once behind automatic work and does
not start extra jobs on repeat. Click Check now and verify identical
behavior. Verify progress and completion (or failure) beside the button,
including when commits are unchanged and multiple checks occur in one
minute. Inspect timestamps with seconds in Overview. Test with automatic
checks disabled to confirm explicit checks remain available.


### Explicit SSH authentication

Use a disposable SSH repository and a trusted host. With agent/key access,
Check now should complete without a prompt. Then use an encrypted test key
without an unlocked agent, or password authentication on the test server.
Confirm the scheduled check returns an authentication-needed status without
opening the dialog. Press Enter in Repository and verify a masked prompt,
distinct SSH key-passphrase and server-account-password labels (and the
original sanitized SSH prompt), eye/F2 visibility toggle, remasking on loss
of focus, successful submission, Esc cancellation, wrong password, parent
closure and timeout. Use dummy secrets only for visibility tests; confirm
no credential is saved or exposed in audit output.
Repeat with a disconnected server and an untrusted host key; neither
should request a password just because the server is unreachable or
untrusted. Test on Debian X11, Wayland and Windows with the installed
OpenSSH/Git combination. On Windows test with
core.sshCommand=C:/Windows/System32/OpenSSH/ssh.exe and an unlocked native
SSH agent; also test a locked key and check whether that installed client
supports askpass. Confirm no automatic prompt, and verify an unsupported
custom command produces a clear error without falling back to a different
client. Verify the prompt placement on X11/Windows; Wayland may ignore
placement requests. The manual check must not modify the active branch or password files; the
private check ref can be updated. Repeat authentication with manual Pull and
confirmed Push on a disposable repository.


Verify the last local commit name and date against Git using the system
local time. Only Last commit by and Last commit date should appear, including
when original author/date differ. Verify the date uses the committer's
timestamp converted to the current system time zone, without an offset.
In Settings / Manager, change both Gopass flags on a disposable config,
then confirm the read-back and persistence with `gopass --nosync config
core.autosync` and `gopass --nosync config core.autopush`. The UI must
identify Gopass as owner and not change either flag without confirmation.

### Global picker start and default native Gopass preferences

After closing file chooser dialogs, install the new binary and verify an
already enabled portal reloads. Select a file under a mounted share in a
browser upload, then reopen the chooser. Files must start in home; Network
still opens the share on explicit selection. Test explicit CLI scope and
Tab navigation as before. No system chooser setting is changed.

Use an isolated existing Git-backed Gopass store and config: enable both
native automatic flags, install the full build, verify both are false
and that no remote transfer took place. Confirm the marker is saved only
after success. Change one flag explicitly, reinstall, and confirm the
choice persists and Selio refuses unsafe writes. Restore both disabled.
Test missing provider, failed configuration write, read-only variant,
and the deferred first Passwords opening. Test on Debian and Windows.


### Password repository daily download (development)
The daily download is triggered once per local calendar day by the first
graphical Selio launch, not a resident service or periodic timer. The helper
only reads the selected password repository's configured SSH branch, and
applies a clean fast-forward locally. Manual Check now fetches without
applying changes; Sync / Enter fetches and previews changes, then a separate
Enter confirms Pull, which may safely merge divergent histories. Push is explicit and confirmed in the full build only. The previous
status-check interval is superseded. Both builds can receive updates; local
editing remains a full-build feature.
The implementation uses Rust's standard file locking API (Rust 1.89 or newer).
Validate on disposable password stores before enabling on production stores.

### Manual Pull of divergent histories

On Debian and Windows, in both variants, use disposable SSH-backed stores
with configured Git identity. Create independent local and server commits
on different entries. Daily Pull and Check now must leave the local branch
unchanged. In Sync, press Enter to fetch and verify the preview counts;
Esc cancels without changing HEAD or entries. Repeat, then press Enter
again to confirm. Manual Pull must retain both original commits and their authors
as ancestors of one new local merge commit, with all entries intact. For one
local and nineteen server commits, the resulting counts must be two to upload
and zero to download. The server branch must remain unchanged, and another
Pull must not create another commit. Test conflicting different edits to the
same encrypted path, file/directory conflicts, a dirty tree, missing identity
and unrelated histories: no merge commit, no lost files, a clear warning.
After an attempted conflicting merge, verify the original clean state.

Verify that an unchanged server produces "No commits to download" with no
confirmation. Check a fast-forward and a divergent download: Sync reports
the downloaded commit count. If either tip changes after preview, the
confirmation must be refused; the user must request a new preview. Hold
Enter during the preview and verify auto-repeat never confirms. On Linux
X11/i3, switch to another application and back while Sync is idle, checking
or showing confirmation; no additional window is created for confirmation.
