# Project status

- Local Git repository; no GitHub required.
- Linux Pass CLI and both GUI experiments built and copied passwords successfully.
- Software GUI selected after user testing: 4.7 MB binary, 106 dependency-tree entries and 34 MiB RSS versus 9.5 MB, 181 entries and 103 MiB RSS for eframe.
- Multi-term AND search and highlights verified on Linux; five tests passed before this update.
- Removed eframe and added shared natural numeric sorting; new build and test pending.

## Next steps

1. Verify the consolidated GUI and natural sorting.
2. Implement file search and TOML configuration.
3. Implement desktop mutation/sync with conflict handling and test Windows password backend.
4. Implement Android read-only client and verify multi-recipient GPG compatibility.

Open decisions: final name, Android crypto/Git backend, unlock strategy, supported OS versions and exact shortcuts. DPI, IME, accessibility and asynchronous copying remain pending.

File picker prototype added; Linux build and manual tests pending. Configurable exclusions, cached ranking and clipboard paths remain pending.

File search now uses a background ranking worker and bounded result snapshots. Large-home responsiveness and Linux application launching require manual verification. The in-memory path inventory still grows with the number of discovered entries.

Editor settings prototype: TOML persistence and PATH-based known editor discovery. Desktop registry discovery, terminal editor launching and directory settings remain pending.

Linux: desktop editor label, restore ordering/color and background password listing implemented; local build and manual verification pending. Clipboard ownership and GUI state simplification remain open.

- Unify native clipboard handling for paths and passwords; Linux runtime verification pending.

- Password list cancellation implemented; local tests and GUI verification pending.

- Typed settings navigation and shared page reset implemented; local build and tests pending. Next: consolidate background polling and reduce redundant state.

- Unified background polling and derived password loading state; local compilation and tests pending.

## Desktop password editing

Before the field editor, the user verified 18 default tests and 20 with `password-edit`, navigation, Windows installation and Alt+P. The new editor and provider writes await local compilation and disposable-store checks on Linux and Windows. The generator is a separate follow-up. Installer feature selection and Android remain deferred.

Linux: field editing verified by user (18 default / 25 feature tests, release build and manual save, read, cancellation, Unicode and notes). Ordinary copy still returns the first line of notes. Generator added; local tests and GUI verification pending. Windows editing verification remains pending.

## v0.2.0 verification

Tested by the user at commit `9619806` on Debian 13 + i3/X11 and Windows. Both platforms passed 20 default and 31 password-edit tests, and built the feature-enabled release without warnings. Linux installation, editing, generator and scaling were verified. Alt+P works through an i3 binding. Windows source update, installation, Alt+P and application functions were reported working.

Binary packaging and publication scripts are added for the release. Native package builds and installation from the resulting archives still need local verification before publication. No Rust runtime code changed in the packaging patch. The automatic updater, synchronization conflict improvements, and Android remain future work.


## Develop — shared text editing

User reported 27 default and 38 password-edit tests passing after location selection and global paste on Linux; the Windows checks for those changes are pending. The shared input editor replaces the separate editing paths; local compilation, automated tests and manual mouse/keyboard verification on both desktops are pending. Published v0.2.0 packages remain unchanged.

On-demand HTTP updater added on develop: manifest and archive validation plus native per-user binary replacement. Source builds, unit tests and manual installation/rollback on both systems are pending. Published v0.2.0 remains unchanged. No release signing or GitHub Releases client yet.

Prepared 0.3.0 version metadata and the simplified three-command release workflow. The 0.2.0 updater build was reported working on Linux and Windows; end-to-end update and release packaging/upload/publication for 0.3.0 are pending.

The user confirmed that the 0.2.0 development updater successfully installed the published 0.3.0 on both platforms, but closing the window did not clearly acknowledge completion. Development changes add restart/result feedback and a 20% wider window; local validation is pending. The published 0.3.0 remains unchanged.

The wider-window/update-feedback patch built and passed tests on both desktops. The user verified removal of the bright external i3 border with a class-specific border-none command. Add a one-pixel internal Linux frame and prepare 0.3.1; local release testing remains pending.

Optional Just developer workflow added for Linux (installed 1.40.0) and Windows (installed 1.60.0). Native command verification remains pending. No runtime or published release changes.

## Local checkout relocation and shared-library preparation (2026-12-28)

User moved the Linux checkouts to ~/tools/selio and ~/tools/edutor; Git status, commits and remotes were unchanged. Selio passed 47 default and 65 password-edit tests plus release build. Edutor passed 273 default, 255 core-only and 275 GUI/TUI tests plus release build after rebuilding stale CLI test artifacts following relocation. Independent rust-common and linked refactor/matching worktrees exist locally; no shared code has been integrated. New workflow guards and installer changes require native verification. Ordinary development and the Edutor teaching release are not blocked by future extraction.

## Windows checksum and Files shortcut follow-up

Linux passed the relocated checkout workflow; Edutor Windows sync was reported working. Selio Windows checksum test failed while invoking PowerShell from Rust, but a standalone Get-FileHash check on the same host succeeded. Change the Windows hash call to -File, retain test-only child diagnostics and assert corruption produces the expected mismatch. The precise root cause is not yet confirmed. Add Alt+F to the existing Windows listener and document the optional Linux binding. Native tests and manual hotkey checks remain pending.

The follow-up Windows test reported CommandNotFoundException for Get-FileHash in the Cargo-launched PowerShell child, although direct invocation worked. Use streaming SHA-256 via .NET rather than PowerShell module discovery. Keep the existing mismatch regression and test diagnostics. Linux build/tests and Windows verification are pending for this follow-up.


## Rust Common integration (refactor/matching)

Rust Common v0.1.0 is published and documented on mygit/docs.lan.
Selio delegates existing matching, highlighting and natural sorting to
matching::path_terms and compiles the query once per list refresh/generation.
The matching compatibility stage passed 49 default and 67 password-edit
tests plus a release build on Legion, without compiler warnings.
The compatible native filesystem API was added in Rust Common v0.1.1
and passed 195 test executions and a 20,000-file parity benchmark.
Selio now uses walk instead of its own traversal, preserving its worker,
configuration, native path identity and mixed link types.
Credential directories/reparse targets are protected by the library.
No new app features or Smart mode changes are introduced.
Final adapter verified on Legion: 51 default and 69 password-edit tests passed, Cargo.lock resolved, release build and installer tests passed. Windows and macOS verification remain pending.

## Public source distribution

- MIT license.
- Rust Common v0.1.2 from public GitHub.
- Matching and filesystem behavior unchanged.
- Existing binary release workflow remains unchanged.
- Legion: 51 default and 69 password-edit tests passed; release build and installer tests OK.

## Smart search activation (pending native verification)

Files and ordinary Passwords (GUI/CLI) use the shared search crate from the
same pinned v0.1.2 revision. Smart is the default, with optional [search] TOML
configuration for other modes. Control lists and password management creation
keep their prior matcher. Files use shared ranking during discovery, then a
prepared corpus; generation cancellation and matching highlights are integrated.
Added mode, configuration and incremental-search regressions. Native tests,
build and performance comparison remain pending; no binary release changes.

## Files header and direct-mode Escape (pending native verification)

The path header replaces the drive icon; Ctrl+D remains unchanged. Direct
Files/Passwords sessions close with Escape through the existing guarded quit
path; main-menu sessions keep back/cancel navigation. Geometry and shortcut
regression tests added. Native checks remain pending.

## Direct-mode cancellation correction and file-open diagnostics

Previous header patch: Legion passed 55 default and 73 password-edit tests,
installer smoke test, release build and installation. Manual testing found
that Esc in the location list quit a direct Files session rather than
restoring its scope. Restrict the direct-mode quit to its root picker,
preserve cancellation of temporary views and ignore repeated Esc events.
File-opening NotFound was reported from Files; underlying local cause not
yet verified. Distinguish missing selected path, configured editor, terminal
and system opener startup errors in the GUI without logging path details.
Native verification of this correction remains pending.

## Linux desktop menu registration (pending native verification)

The Legion report confirmed the installed executable opens successfully,
but the i3 session PATH lacks ~/.local/bin. Generate the XDG desktop entry
with a quoted absolute Exec path for the per-user executable, for source
and binary installation. No window-manager or shell configuration changes.
The binary installer fixture now covers a home path containing spaces and
validates the generated desktop entry when desktop-file-validate is present.
Rofi run mode remains PATH-based; drun uses XDG desktop entries.


## Contextual keyboard bindings

The user confirmed the desktop entry launches Selio and that file opening
now works after the external editor issue was resolved separately. The
editor-resolution patch was not applied. The user approved context-scoped
Ctrl+D for Files / Locations and Passwords / confirmed deletion. Defaults,
partial TOML overrides, exact-modifier handling, help overlays and tests
are updated; neither global hotkeys nor the trusted LAN update source
are changed. Native compilation and manual tests remain pending.


## Applications picker (native verification pending)

Legion reported the contextual shortcut patch works: 60 default and 78
password-edit tests passed, Linux installer smoke and release installation
succeeded. Add a separate Applications mode to the existing main menu
and direct `selio apps`, with shared Smart search, stable launcher identity
and cancellable discovery. Linux uses XDG entries and GIO; Windows uses
Start Menu shortcuts and the Shell API. Coverage of packaged Windows apps
without shortcut files, PATH commands, window switching and replacement
of the user's Rofi binding is deferred. Both feature variants and both
platforms require local verification. Existing updater and OS bindings
are unchanged.

Legion: compilation succeeded and 36 of 37 library tests passed. The visibility fixture exposed conflicting OnlyShowIn/NotShowIn metadata. Prefer the denial for the same desktop while retaining XDG_CURRENT_DESKTOP order for valid entries. The test stopped installation; rerun both test suites and install after the correction.


## Running-window mode and planned i3 migration

The user reported Applications works after the visibility correction.
The active i3 config includes a separate Rofi bindings file with Mod+d
for drun and Mod+a for window switching. The requested future defaults
are Mod+a for Applications and Mod+d for Windows, with Alt+a on Windows.
Do not replace working Rofi bindings until the newly added window mode
has passed native tests. Add a separate Page, Tab/header switching, X11
EWMH and Win32 providers. Native Wayland support and installer migration
are subsequent work.


## Application catalogue and launcher integration

Native Windows tests/install succeeded; the user confirmed the two modes
work, but Terminal was missing from the classic shortcut-only list.
Supplement packaged catalogue identities, highlight the active tab and
rename the visible window picker Running apps. Add Alt+A/D to the Windows
listener and Mod+A/D installation for active i3 configurations, including
the user's included Rofi file. Native verification of this follow-up is
pending. Keep the LAN updater unchanged.


## Running apps columns and shorter application names

The user confirmed the previous installer and active-tab patch on Debian/i3
and requested concise names, an ID column, actual workspace labels, and
application-name search. Numeric-only queries now select stable row IDs,
not workspace numbers. X11 uses native EWMH labels. Windows uses public
membership and GUID group labels rather than claiming actual Task View
desktop numbers. Both native builds and activation behaviour need testing.


## Windows application catalogue correction

Windows at 9f8c405 built, tested and installed successfully; the user
confirmed the new layout and reported that Applications still had 94
entries and no Terminal. The catalogue query's output formatting was
fragile. Use independent StartApps, AppsFolder and Terminal manifest sources,
a known enabled alias fallback, short Windows-only labels and recognized
setup-action filtering. Windows manual verification is pending; Linux is
already accepted and its provider is unchanged.


## File picker core (native tests pending)

The user accepted the Windows catalogue correction at 163a56b. The Debian
audit confirmed active xdg-desktop-portal 1.20.3, GTK backend and FileChooser
version 4; the downloads directory is /home/u1/Pobrane. The user explicitly
requires Wayland compatibility, system light preference with dark fallback,
full-row multi-selection (no checkboxes), Files / Recent / Downloads tabs
and direct file handoff to the caller. Start with a synchronous pick
protocol and reusable selection state; no system portal changes yet.
Recent/Downloads, palette and portal integration are next stages.

The Debian core verification passed (75 default and 93 extended tests, plus
installer smoke test). The user verified range selection and returned paths.
Follow-up: Escape clears marked files before exiting; Space toggles on list
focus without breaking multiword search. Native retest pending.


## File picker tabs (pending native verification)

Linux selection fix passed 77/95 tests; Windows confirmed 76/93 tests
and installation at 4417d02. Add File/Recent/Downloads sources, shared
query and selection, native directory detection and timestamp-ordered
Recent. Palette and OS chooser integration remain outstanding.

Windows picker tabs were confirmed by the user at 656684f (80/97 tests).
The Files header exposed the technical verbatim path prefix. Normalize
standard Windows drive/UNC labels for presentation only, retaining the
original native paths for file operations and caller output. Retest pending.


## Shared Files tabs (pending native verification)

At 2c9388b Windows path labels and both platform test suites were accepted
(Linux 82/100, Windows 81/98). Expose Files/Recent/Downloads in ordinary Files
and Pick through one tab-navigation state, preserving immediate file open
vs caller-owned selection semantics. The user published Rust Common v0.1.3
and requires updating all common dependencies and the lockfile when adding
.gitignore support; do not reimplement that mechanism locally. Respect
.gitignore in project searches, not general home/drive scans by default.
This patch does not change Rust Common, the updater, theme or OS chooser.


## Downloads browse order and Debian chooser pilot (pending native verification)

Shared tabs accepted on Debian (83/101 tests and installation). Downloads
now browses newest-first in both Files and Pick when no query is entered,
using last modification time then creation time. Add opt-in
Set / Global file chooser (system by default), with a Debian i3 GTK portal
pilot. Only compatible OpenFile requests use Pick. Unsupported options,
directory selection and save requests delegate to GTK. The user's prior
portal config is backed up and restored on disabling. Installation itself
does not enable the portal. Windows and other desktop integrations remain
deferred; Wayland uses the same XDG protocol but requires native verification.


The initial Debian pilot compiled and passed native Linux tests (86/104).
The first activation discovered a separate GNOME Keyring Secret portal;
allow unrelated portal descriptors and avoid introducing a catch-all default.
Retain the previous GTK FileChooser requirement; show the setup error in GUI.


The corrected portal activation passed the user's Debian test (86/104 Rust
tests, three Python tests and install). Add a Downloads-only Modified column
in Files and Pick, carrying the scan's exact timestamps through bounded
snapshots and formatting them in local time. No portal or updater changes.


Downloads date accepted on Debian (88/106) and Windows (87/104, commit
40d8038, missing shared tab module included). Add Network source reusing
the dated list and file search. The user requested automatic detection of
already-mounted SMB shares, not network browsing. Native Linux/Windows
and macOS paths require verification after this patch.


Network accepted on Debian (90/108) and Windows (88/105), commit 036dd46.
Windows global chooser replacement is not provided by a documented
XDG-style API; implement an optional clipboard bridge with Alt+O and
explicit paste (native verification pending). Linux portal is unchanged.

### Password navigation

- Passwords and Manage passwords share a tab header; the read-only build displays the latter disabled.
- Full builds use Tab/header, Ctrl+E for a selected independent field, and Ctrl+N for the existing creation workflow. Query and selected identifier survive switching.
- Repository synchronization remains a separate next step; periodic read-only checks and explicit pull/push only, with ahead/behind status, configured Git identity and no automatic provider sync. Native tests and disposable-store smoke tests are required before acceptance.

- Password UI ergonomics: remove duplicate main-menu management row; grouped, smaller footer hints and state-dependent field save/cancel instructions. Preserve the delete mouse hit target at its new position.

- Unified footer typography for all picker pages, help, file chooser, field editor, delete confirmation, generator and updater. All clickable confirmation/cancel targets follow the exact new text geometry.

- Unified structured footer hints across the list views and help; contextual
  English descriptions and matching compact visual style. Sync is now a
  separate password tab in both variants. It checks status using read-only
  Git over SSH, on opening the configured password UI and every five minutes;
  no fetch, pull or push. Explicit transfer operations and provider
  auto-sync prevention remain outstanding. Debian report confirms 92/114
  Rust tests and Linux installer smoke tests passed; Windows and interactive
  Sync verification remain pending. Current Debian provider is Gopass 1.18.2
  with no additional mounts; keep Pass and future compatible adapters.
  Use ordinary Git commit history, not separate connection/transfer logs.

- Detect active Pass/Gopass Git stores automatically through the provider;
  manual path selection is a fallback. Native verification pending.

- Auto root accepted on Debian: 94/116 Rust tests and installer passed;
  screenshot confirms remote status. Separate Sync, Repository (scrollable
  Overview/Details) and password Settings tabs now replace the previous Sync
  menu. Provider/store configuration, existing remote/upstream and periodic
  check settings added; native compilation and verification pending. No
  transfers or provider auto-sync enforcement yet.

- Password tabs compiled and tests passed on Debian (98/120 tests); follow-up
  improves SSH failure classification, audit timestamps, keyboard navigation
  and provider selection. Native verification pending.

- Repository diagnostics tested on Debian: 100/122 Rust tests passed.
  Daily check snapshot, immediate view switching, grouped password settings
  and native Gopass options added; native verification pending.

- Password Settings uses Selio / Git / Manager sub-tabs rather than a section
  menu. Contextual footer labels show Ctrl+Q only when Escape is not a quit
  action and quitting is safe; update cancellation can explicitly quit after cleanup.

- Repository snapshot preserves the validated endpoint with a successful
  remote commit. Local HEAD metadata distinguishes author and committer;
  Pull / Push status is confined to Sync. Gopass requests local-only
  commands and gates writes on disabled, verified native auto flags.
  Native provider integration still requires testing with disposable stores.

- Repository Enter / Check now requests coalesce behind automatic work and
  upgrade pending store discovery. Both audit views show live check
  feedback, and timestamps include seconds.


- Explicit Repository Check now can invoke a short-lived native masked SSH
  askpass helper; scheduled checks disable askpass and show authentication
  status only. Host verification stays strict. Requires native compilation
  and disposable-store authentication testing. No transfer actions added.


- Debian manual-auth patch: 111 read-only and 134 full Rust tests passed,
  installer smoke test passed; manual Check now succeeded using existing
  credentials. The requested authentication prompt itself remains to be
  tested without agent/key access.
- Follow-up: display only the commit recorder and commit date in local time;
  identify native Gopass flags and initialize both false once in full builds.
  Global portal Pick starts at home independently of the caller's remembered
  upload directory. Portal helper tests and isolated Linux installer pass;
  native Rust/Gopass tests and live portal verification remain pending.


### Password repository daily download (development)
The daily download is triggered once per local calendar day by the first
graphical Selio launch, not a resident service or periodic timer. The helper
only reads the selected password repository's configured SSH branch, and
applies a clean fast-forward locally. Manual Check now fetches without
applying changes; Sync / Enter explicitly pulls. Push is not implemented in
this stage. The previous status-check interval is superseded. Both builds
can receive updates; local editing remains a full-build feature.
The implementation uses Rust's standard file locking API (Rust 1.89 or newer).
Validate on disposable password stores before enabling on production stores.


### Selio 0.3.2 release candidate

The previous password performance patch passed 117 read-only and 142 full
Rust tests on Debian (plus one launcher test in each build), the Linux
installer smoke test, and the user confirmed responsive password listing.
This release candidate adds missing-state recovery, cross-window mutation
locking, local comparison refresh after edits and explicitly confirmed
manual SSH upload. Both feature variants require a fresh native test run;
the new Push must also be tested with a disposable remote, including
cancelled authentication, divergence, and readonly behavior. The release
is not published until both native builders upload matching packages and
the existing server publisher succeeds. Native Wayland window switching
and macOS are not release claims.

### 0.3.2 follow-up: local commits and divergent Pull

Debian: the local-commit patch passed 287 Rust tests across both variants
(including both launcher tests), the installer smoke test and full source
installation. Explicit Pull now supports a checked two-parent merge on a
clean divergent store, including in the read-only build; daily Pull still
only fast-forwards. Different edits to the same path are refused and
unsuccessful merges are aborted. Native compilation and tests for the new
Pull changes and the actual Windows divergent-store test remain pending.

### 0.3.2 follow-up: confirmed Pull

The user confirmed bidirectional Pull, Push and confirmations on Debian
and Windows, including the earlier divergent-history test. Both variants'
automated suites passed: 307 Rust tests on Debian and 306 on Windows
(including launcher tests); full installation succeeded on both.
The original compact Linux picker window type was restored after the i3
tiling regression. The user confirmed readonly installation and Pull on both
systems, with blocked Push and disabled Manage passwords; full installation
was restored on Windows. The readonly variant retains Check now and Pull
(manual confirmed and optional daily); it excludes password management and
Push. The isolated publication fixture passed; actual native release packages
and publication are still pending. Linux window switching still needs
separate investigation.
