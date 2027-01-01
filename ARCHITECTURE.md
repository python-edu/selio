# Architecture

## Design

Shared Rust core with separate platform adapters and UI frontends. Keep domain logic independent of GUI, operating system and password backend.

```text
UI / CLI
    -> application controller
        -> search / configuration / integration engine
        -> password provider / password repository Git service / file provider
            -> platform adapters / external tools
```

## Boundaries

- Search: pure functions, ranking and sorting, no I/O.
- Configuration: typed schema, defaults, validation, comment-preserving edits.
- Integrations: explicit executable and argument arrays; cancellation and error handling.
- Password provider: list identifiers, copy/read, and capability-gated mutations. Pass and Gopass are two interchangeable desktop adapters, not a closed list. Additional compatible managers may be supported without changing the GUI or repository synchronization. Android backend to be selected after a compatibility and security spike.
- Password repository Git service: operate on the exact configured repository, independently of its provider. Read status without fetching objects; explicit pull/push only. Reuse Git identity, upstream and SSH configuration. Native Git commit history is the sole required history of changes; no separate transfer or connection audit log.
- Files: platform-aware access, bounded traversal and cancellation.
- UI: shared interaction semantics, desktop keyboard/mouse and mobile touch.

Do not assume desktop CLI tools are available on Android. Evaluate GUI and Android OpenPGP/Git options before selecting dependencies. Android must enforce read-only access on the server as well as in the UI. Do not implement cryptography ourselves.

## Initial milestone

Implement and test search core first. Then implement read-only Pass listing and copying against a disposable store, followed by desktop UI. No automatic synchronization or mutation of the real store during initial tests.

## Desktop GUI

GUI layout uses logical dimensions converted to physical pixels using the current window scale factor. Fonts are rasterized at the scaled size. Windows centers the initial window on its monitor; Linux window placement remains managed by the window manager.

The selected desktop renderer uses winit, softbuffer and fontdue in `src/gui.rs` and `src/gui/`. It does not require OpenGL. The eframe experiment was removed after Linux measurements showed lower memory use, binary size and dependency count with software rendering. Android may use a separate frontend; compatibility is not yet verified. The search and copy picker holds identifiers only. A cancellable worker decrypts and passes the first line through a private pipe to a native clipboard owner.

Password listing uses a background thread and a one-shot channel. The GUI polls while loading; leaving the password picker signals cancellation and joins its worker. Pass traversal checks cancellation between entries; Gopass listing polls its child every 25 ms and terminates its process group on cancellation. A separate pipe reader drains stdout. Filesystem calls can still delay cancellation. The editor settings label reports the desktop text/plain association, while opening still uses the existing per-file system association.

GUI responsibilities are split without introducing another controller: `gui.rs` owns picker state and input routing, `gui/settings.rs` handles settings pages and actions, `gui/view.rs` draws the picker, `gui/render.rs` provides text rasterization, and `gui/background.rs` polls background operations.

The active picker page is represented by one `Page` enum (including the shared location list), rather than independent mode flags. Settings use a dedicated `SettingsPage` enum with explicit parent navigation. All page transitions share the query, selection, entry and error reset logic.

Background polling sets the event-loop schedule once per cycle: 50 ms while a search, password listing, password copy or field operation is pending, otherwise idle. Password listing state is derived from worker presence; only file search retains a snapshot busy flag.

On both platforms, clicking the scope header or using Ctrl+D opens the location list from any file scope without changing the initial working-directory navigation. Shared DPI-scaled geometry excludes the help hint and the search input from the header action; no separate drive icon is rendered. On Linux, the location list reads /proc/self/mountinfo without traversing mounts, includes root and home, and filters system mounts. On Windows, the drive list uses GetLogicalDrives through the file adapter without new dependencies or filesystem traversal. Selecting a location starts the existing background search at its absolute root with the saved Files query, independent of the temporary location filter. The scanner prunes excluded directory subtrees when Use exclusions is enabled (the default), independently of hidden-directory filtering. Leaving a scope cancels its search; Escape from the location list restores the previous scope and query in either invocation mode. Direct invocation records a session-level flag, so Escape from the root picker routes to the same guarded exit action as Ctrl+Q instead of visiting the main menu. Temporary views, help, confirmations and pending copies keep their cancellation action; repeated Escape presses from a held key are ignored. The scan worker keeps its result channel open until any root error is sent, so a failed scan cannot silently become idle.

The shared `gui/text_edit.rs` component owns each input's string, UTF-8 grapheme-boundary cursor, selection anchor and viewport/drag state. The picker query, independent decrypted field and three generator text inputs use the same keyboard, mouse, clipboard and clipped-rendering path. The old query paste and field/generator-specific editing code are removed. A typed input policy preserves single-line, notes and numeric validation; only query content changes trigger result refresh. Geometry is shared between drawing and hit testing. The existing locked `unicode-segmentation` crate is now used directly to avoid splitting graphemes. The renderer remains software-based (font coverage, complex-script shaping and IME behavior still require platform testing).

Manual editor path input uses the shared native clipboard in both feature variants. The editor helper completes only one directory level per Tab and retains the current candidate set for forward/backward cycling until the input changes. It preserves literal executable paths (including spaces and Windows backslashes), and retains shell-style argument parsing for commands. Commands are still saved as argument arrays and executed without a shell.

File result metadata is stored in row order alongside the displayed labels. Both vectors are replaced together from each search snapshot; opening, copying and drawing use the same row index instead of label-keyed maps.

## Optional password management

Build with `cargo build --release --features password-edit` to enable Manage passwords editing. The default build retains password search, copy, repository status, Check now and both manual confirmed and optional daily Pull. It disables password creation, editing, deletion, generation and Push, and always renders the management tab disabled. Non-password functions are unchanged. In the full build, switching tabs reuses the loaded identifiers and manager, restores a bookmark of the browse query and selected identity, and refreshes the filtered rows from the management paths. Direct editing reuses the field dialog and its existing overwrite/validation rules. Management reads and saves one selected field under `group/subject/field`. The root TOML array `password_fields` supplies the suggested names and order. Other path depths remain available in ordinary search. A feature-gated deletion confirmation captures the selected identifier and manager. A background worker validates exact existence, calls the backend non-recursive removal, verifies absence and refreshes the list without changing the query. No values are read. Input is blocked during the submitted deletion; failures refresh or invalidate the cached list.

Field rows preserve configured order with existing fields first, followed by dimmed missing fields. Unconfigured existing fields follow configured existing fields alphabetically. Filtering does not reorder field rows.

`gui/field.rs` draws a modal editor in the existing window. Its draft and original stay outside the query, list, diagnostics and configuration. Reads can be cancelled. A failed read never falls back to creation. A submitted write finishes before the picker accepts more input.

`pass/edit.rs` uses private pipes for UTF-8 output from show and input to insert. Pass uses multiline stdin even for single lines. Gopass receives piped input without its external-editor option. Only confirmed replacements use force. Selio removes one LF or CRLF record terminator on single-line reads and rejects additional lines. Notes retain the full backend output. Writes send the exact input bytes with no added newline. Provider stderr and write stdout are discarded.

Before inserting, Selio checks for a newly occupied path or re-reads the original for comparison. The check and backend write are separate operations. Avoid concurrent writers. Provider configuration and system clipboard history currently remain outside Selio's control. Before enabling explicit transfer workflows, each writable provider adapter must ensure edits cannot trigger implicit network synchronization. Dropping editor strings does not guarantee memory erasure. Explicit copies/cuts of a selected field or generator input go through the private-pipe secret clipboard owner and use its existing 45-second expiry. Cutting removes the selection only after a successful copy; errors contain no field values.

The optional generator core uses the already locked `getrandom` dependency for OS randomness, unbiased index sampling and a Fisher–Yates shuffle. The two-row GUI with graphical checkboxes and a shortcut hint holds temporary options separately from the field editor. Generation replaces only the in-memory editor value; the existing confirmed save path is unchanged.

The main menu filters without ranking or reordering. Generator control order is alphanumeric, brackets, special; the internal configuration indices remain unchanged. The centered shortcut hint uses muted green.

The GUI scale multiplier is loaded once at startup and applied to logical window dimensions, rendering and mouse coordinates in addition to monitor DPI. Invalid values fall back to the platform default and are logged.

Source installation builds the selected Cargo feature variant with the lockfile. Binary packages contain executables for the selected variant and reuse the per-user installers in binary mode. Linux uses a desktop entry plus an optional active-i3 shortcut helper; Windows retains one launcher and hotkey listener for Alt+P (Passwords), Alt+F (Files), Alt+A (Applications) and Alt+D (Running apps); registration and conflicts are handled independently. The updater is an explicit GUI action; there is no resident update service.

Release archives are kept outside the bare Git repository. The two native build scripts optionally upload complete pairs through SSH/SCP. The server-side Selio publisher checks all four archive metadata records against main, creates or verifies the release tag, generates checksums and manifest, and invokes the separate existing HTTP publisher only after a complete release is staged. SSH host authentication and access control establish trust for manual distribution. The on-demand update client uses the public distribution layout (default http://software.lan/selio). `update.rs` validates numeric versions and exact platform/feature package names, then downloads and checks SHA-256 and embedded RELEASE.txt metadata. Network operations run in a cancellable worker; the GUI separately confirms installation. No new Rust dependency is used: curl on both systems, GNU tar and sha256sum on Linux, PowerShell 5.1 and .NET archive/hash APIs on Windows. The client extracts only expected file members, never runs downloaded installer scripts and refuses to replace an executable outside the existing user installation. After the final confirmation installation runs in a non-cancellable worker. The new GUI starts with an internal result argument and only displays green success when its compiled version matches the expected release; no network check is required to show the result. Linux atomically replaces the installed executable. Windows runs a local helper after the picker exits, checks for other installed processes, stops and restarts the installed hotkey launcher, replaces both binaries and attempts rollback if a replacement fails. HTTP checksums are not independent release authentication; release signing and GitHub-specific source support remain deferred.

The Linux renderer draws a single physical-pixel gray border as the final drawing operation in the shared view, including modal dialogs and help. i3 can remove its separate external decoration for the selio WM_CLASS only; The installer edits only eligible Mod+A/D bindings in an active i3 configuration; the renderer never changes WM settings. Windows retains native decoration.

## Cross-application library boundary

Selio and Edutor remain separate Rust applications and Git repositories. The separate rust-common repository will host independently testable and versioned crates, beginning with matching (no GUI or filesystem dependency) and filesystem (discovery, traversal and filtering). Applications choose their own query, ranking and sort policies and supply options via APIs rather than exposing their configuration. Platform adapters remain optional and independent of specific window managers/compositors. Document search/editing and password/secret handling remain app-specific. Reuse starts by preserving current behavior; see the migration boundary below.

The published Rust Common workspace separates independently usable crates: matching (no I/O), search (uses matching, owns the adaptive planner and optional TOML parsing), filesystem and words (independent candidate providers), plus catalog (optional command and extension metadata). The host supplies the query context, data and settings. The planner selects execution from measured corpus characteristics and provider capabilities; smart ranking is a separate policy. Preserve stable result identities and revision/cancellation boundaries. Provider indices, OS access, editor transactions and secret handling stay outside matching and search. Only pin validated library revisions after compatibility and quality tests.


### Historical compatibility migration (Rust Common v0.1.1)

- Pin matching and filesystem at a single verified Git tag `v0.1.1`; matching remains crate version 0.1.0, filesystem 0.1.1.
- `src/lib.rs` re-exports path_terms ranking, ranges and natural sorting. The
  file worker, selector GUI and pass CLI compile PathQuery once per query.
  No duplicate production matching implementation remains in Selio.
- Preserve the existing AND terms, case policy, literal highlights, file
  leaf-score preference, depth/name ordering, password and menu rules.
- Filesystem discovery: `src/files.rs` passes the existing configuration
  and streaming channel to rust-common-filesystem::walk. Mixed native
  PathBuf entries, symlinks, broken links, independent hidden flags and
  explicit directory exclusions are preserved. Selio keeps its worker
  generation/cancellation boundaries, root-selection UI policy, result
  ranking, depth sorting, and bounded display cache. No local recursive
  scanner remains. Existing selected-root mount behavior and uncapped
  scanning are explicit adapter policy.
- Mandatory credential-directory and reparse-point exclusions are retained
  by the shared scanner. The password manager is a separate provider;
  no general file scan enters credential stores.
- Smart ranking was deliberately excluded from this migration; see the
  subsequent Smart search integration below.
- API and tutorial: http://docs.lan/rust-common.html.

### Smart search integration

The `rust-common-search` crate is pinned to v0.1.2 alongside matching and
filesystem. Files uses the Files preset and Passwords the Selector preset;
`src/search.rs` applies the shared optional TOML settings and handles empty
queries consistently. Passwords applies Terms after loading the shared settings,
so a global fuzzy mode cannot change identifier filtering. GUI data-row highlights use the compiled shared query.
Other control lists still use the legacy literal matcher. The CLI uses the
shared corpus and pages through all matches.

Files retain relative display labels paired by discovery index with native
paths and entry kinds. During asynchronous discovery the worker folds each
new batch into the previous top-k by re-ranking through the common API,
retaining all labels for new queries. After discovery it prepares one
CandidateCorpus for subsequent queries, using its cancellation and preview
API. Obsolete generations are cancelled and never published. The scan is
cancelled separately on scope close. No shared scoring rules are duplicated.


## Context-specific keyboard dispatch

`gui/shortcuts.rs` owns the typed mode-action registry, default chords,
validated partial TOML overrides and display labels. The active Page or
field selects its context; controls and text selection retain priority.
Fixed navigation, text editing, help, quit and confirmation keys are not
remappable. Exact modifiers avoid accidental alternate chord matches.
Invalid maps fall back atomically to defaults and expose a warning in F1.
Help is an input-consuming overlay above temporary dialogs, including
updater and password confirmations. It does not expose decrypted values.
The Windows launcher and user-managed Linux hotkeys are separate.


## Application picker

`applications.rs` traverses only platform launcher directories, without
following directory links. Linux precedence uses the desktop-file ID,
including Hidden suppression; localized names and visibility filters apply.
Flatpak/Snap export roots are appended if missing from XDG directories.
GIO handles launch semantics (Exec argument expansion, terminal and D-Bus
activation) rather than Selio implementing a shell-like parser. Windows
uses Start Menu .lnk shortcuts and ShellExecuteW on a COM-initialized worker.
The provider keeps a concrete launcher path separate from its display name.
Duplicate names are disambiguated in presentation; Rust Common queries
rank the original names and return stable indices. The catalog crate is
reference metadata, not installed-application discovery, and is not used.
Reopen the mode for fresh discovery; a cancellable list worker and separate
launch worker keep the GUI responsive subject to filesystem access. No
new Cargo dependencies, persistent index, global hooks or updater changes.


## Window switcher

`windows.rs` contains independent X11 EWMH and Win32 adapters. The
existing locked x11rb 0.13.2 dependency is used directly on Linux. No
external window-list shell command is needed. Window identities and PIDs
remain separate from labels; closed targets and refused activation are
reported without content in diagnostics. X11 sends an EWMH pager request
and waits briefly for active-window confirmation, and Windows uses the
foreground activation API. A cancellable discovery worker and the existing
application action worker serve a separate Page::Windows. Tab/header
switching preserves the query. Native Wayland enumeration/activation is
deferred; the provider returns an unavailable capability.


The Windows Applications adapter supplements classic shortcuts through a
fixed hidden Windows PowerShell Get-StartApps query in the discovery worker.
A finished local shortcut/Terminal-alias snapshot is delivered before
PowerShell starts, and the final snapshot replaces it while preserving the
query and selected launch identity. The Linux adapter is unchanged.
It accepts only validated package identities and activates the corresponding
shell namespace target; query input is never executable. Running apps
retains Page::Windows internally and selio windows as the CLI name.
The i3 helper reads the active root and included config paths from IPC,
writes only eligible user-owned config files with backups, checks the real
root with i3 -C before reload, and preserves restoration state. It is
optional and never runs a global keyboard listener on Linux.


Running apps retains snapshot indices as UI IDs, separate from native
activation identifiers; the numeric-only selector produces the exact
row without searching workspace labels. The row header and click/scroll
geometry share the additional column-header height. X11 reads
_NET_WM_DESKTOP and _NET_DESKTOP_NAMES; Windows queries process identity
and the public IVirtualDesktopManager for membership and GUID grouping,
without undocumented desktop names/order or changing desktop assignment.


The Windows packaged catalogue now combines independent StartLayout,
Shell AppsFolder and Terminal manifest sources in a bounded worker. The
fixed PowerShell script is encoded as UTF-16LE for reliable delivery; only
validated package identities are accepted. App activation prefers the
public ApplicationActivationManager in a local server; ShellExecute and
the enabled Terminal execution alias are fallbacks. The alias is resolved
only at its known per-user path, not through arbitrary PATH discovery.
Windows-only presentation compacts long labels and excludes recognized
administrative setup links; Linux discovery and the updater are unchanged.


The synchronous pick CLI reuses the GUI Files page and search worker, with
an isolated caller-owned selection state in gui/pick.rs. Selection uses
native PathBuf identity instead of row indices; range anchors follow
identity during result reordering. The accepted path vector is returned
after the event loop exits, with a NUL-delimited stdout protocol separate
from diagnostics. The direct pick process never detaches or opens a selected
file. This core is independent of window-manager APIs; a later XDG portal
backend will consume the protocol without replacing other portal interfaces.

The picker owns a list/search focus flag for Space dispatch. Arrow movement
and row clicks focus the list; typing and search clicks focus the query.
The root Escape handler clears the selection and anchor before guarded exit,
without disturbing the temporary-view cancellation ordering.


Both ordinary Files and Pick share Page::Files and file_tabs::State for
source navigation, suspension and restoring a query. Only Pick has an
independent selection state. Files retains its
last root, Downloads uses a native known-folder adapter, and Recent
uses a bounded, cancellable history snapshot in file_search alongside
the recursive scan backend. A tab change drops the previous worker and
reapplies the same query. Empty Recent queries preserve native timestamp
order; nonempty queries use configured matching. XBEL is parsed as data
(never executed); file URIs are decoded as native local paths. Windows uses
SHGetKnownFolderPath plus a bounded hidden PowerShell reader for Recent
shortcuts, never executing shortcut targets. The picker normalizes
ordinary/verbatim Windows path representations for selection equality.


Downloads shares the recursive source scan but keeps an independent,
bounded newest-first browse top-k, merged across discovery batches. Only
Downloads reads modification/creation metadata. A nonempty query still
ranks the complete corpus using Rust Common; clearing it restores the
date order without rescanning. No new dependencies.


The optional Debian pilot uses a Python D-Bus backend and the existing
synchronous Pick NUL-path protocol. It accepts calls only from the desktop
portal and returns escaped file URIs. GTK remains the fallback for requests
outside the supported open-file subset. The user-specific override preserves
the effective preferred backend settings and stores an exact backup; conflicts
are rejected rather than overwritten. No X11-specific input interception is
used. The pilot has not yet been verified under Wayland.


Downloads snapshots carry date metadata in the same display order as their
rows, including the creation-time fallback flag. The GUI formats the bounded
snapshot once on receipt and draws a separate date column; ordinary Files
and Recent carry no dates. Native local-time conversion adds no dependency.


Network adds a fourth shared file source. A native mount/drive adapter
reads already-connected storage without LAN discovery. The GUI receives
share roots asynchronously through a single outstanding channel; it never
joins the discovery worker. The share list uses native PathBuf identity,
with labels solely for display, and the existing location page. A separate
remembered share root and nested scope keep Network independent of Files.
The existing Downloads date-sorted scan and snapshot renderer are reused.


The Windows picker clipboard bridge is a separate explicit delivery
mode of the same selection state. It validates paths and publishes
CF_HDROP with copy effect plus CF_UNICODETEXT to the system clipboard
using Selio's own HWND, without cross-process UI hooks or input injection.
The installed launcher's optional Alt+O registration follows the stored
clipboard mode using a low-frequency thread timer and remains independent
of the four existing shortcuts. Linux portal and caller stdout protocols
are unchanged.


### Password provider and Git repository contract (next milestone)

The configured backend is a replaceable implementation, not a permanent
selection of Gopass. A provider adapter supplies its exact store/repository
root(s), entry listing, secret copy/read and optional local mutations. It
declares supported operations, including whether local-only mutation can be
enforced. Unsupported capabilities remain disabled. Auto selection chooses
among supported adapters; explicit selection is always available. New
adapters require compatibility and security tests; arbitrary executables
must not be treated as compatible merely because they have similar names.

The Git service does not depend on the command name of a password manager.
For a Git-backed encrypted store, use the existing Git branch, upstream and
identity. A successful add/edit/delete should produce a normal Git commit
with the user's configured author, timestamp and a meaningful operation
description; preserve a provider-created local commit rather than duplicate
it. If Selio must commit, stage only verified encrypted store changes, never
secrets, unrelated working-tree changes or plaintext files. Do not silently
amend, rewrite or manufacture empty commits. Git history, not a connection
or transfer log, is the requested record of who changed what and when.
Author identity is metadata, not proof of authenticated identity.

The Git service uses the active provider’s exact store root; it does not
maintain an independent synchronization path. Password Settings selects the
existing store through the provider adapter and configures the daily pull;
Git upstream and identity are inherited, not duplicated. Repository shows
audit information separately from Sync transfer controls.

The disposable password-check.toml holds one comparison and one daily
attempt marker. Missing, invalid or incomplete attempt metadata permits a
new daily attempt. The helper claims the day under an OS file lock before
network access. Password enumeration runs independently; an open list
refreshes after the helper exits. The lock also guards local Selio mutations
against concurrent transfers in another Selio process. It does not guard
external tools.

Scheduled transfers are silent, while explicit Check now, Pull and confirmed
Push may invoke the existing SSH askpass helper. It labels recognizable SSH
key-passphrase and account-password prompts without guessing unknown prompt
types. The shared eye renderer and F2 optionally reveal the existing secret
buffer without copying it; loss of focus remasks it. Fetch uses an isolated
local ref. Daily Pull applies only clean fast-forwards. Manual Pull fetches
and previews incoming changes in the existing Sync confirmation view.
Only a separate confirmation applies changes after revalidating the
repository, branch and both commit tips; cancellation performs no merge.
Manual Pull in both variants can also create a local two-parent merge commit with a clean store,
one common merge base and Git identity. Reject different changes to the same
path, disable automatic conflict resolution and verify the resulting tree
preserves each side before committing. Abort an unsuccessful merge started by
Selio and verify the original HEAD and clean state. Push is full-build only
and binds confirmation to the local HEAD, branch and repository/upstream key.
It revalidates the target, checks the remote history, and uses an explicit
non-forcing single-ref push. No scheduled merge or automatic push.
Full-build local edits verify provider-created commits and commit only the
exact encrypted entry if needed. Changes in local HEAD refresh the cached
comparison without a new server request.

Additional Gopass mounts, HTTPS remotes, and automatic conflict resolution
are not supported by this service. Validate actual provider behavior with
disposable stores and separate readers/writers on Linux and Windows.

Password transfers resolve the configured OpenSSH executable only for network
Git commands, respecting environment and repository Git configuration.
Executable-only configuration is accepted; custom shell fragments/wrappers
are rejected rather than bypassing batch mode or trusted-host checks.
The askpass helper receives only its existing liveness token and optional
parent window coordinates; window placement is compositor-dependent.
