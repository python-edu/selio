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

Linux (X11 and Wayland) and Windows are primary desktop platforms. Android is a high-priority mobile target, initially read-only password access; a separate native mobile application may reuse portable Rust libraries. macOS is a desktop target of lower initial priority. Selio must not require a particular desktop environment, window manager, compositor or terminal emulator; optional platform adapters report unavailable capabilities.

| Feature | Desktop password-edit | Desktop readonly | Android (planned) |
|---|---|---|---|
| Password search, read, copy | Required | Required | Required |
| Password add, edit, delete and generator | Required | Prohibited | Prohibited |
| Password synchronization | Check, Pull, confirmed Push | Check, Pull only | Pull only |
| File and directory search, open, copy path | Required | Required | Optional |
| Application launcher | Required | Required | Optional |
| Interactive configuration | Required | Required | Required |

Both desktop variants provide manual confirmed Pull and optional once-daily
fast-forward Pull. The readonly restriction applies to password management
and uploads through Selio, not the other desktop features or receiving
updates. It does not replace server-side read-only credentials.

Volume, Wi-Fi, Bluetooth and clipboard history are deferred.

## Interaction

- Desktop invocation from terminal, application menu, global shortcut or another program.
- Windows listener: Alt+P opens Passwords, Alt+F opens Files, Alt+A opens Applications, Alt+D opens Running apps; a conflict must not disable other registered shortcuts. Active i3 installations configure Mod+A/D only, back up and validate config changes, and preserve unrelated bindings. Other desktops remain user-managed.
- Same graphical interface regardless of invocation; no duplicate visible windows.
- Searchable main menu and mode-specific search. Preserve main menu order: Passwords, Files, Applications, Running apps, Set (muted red), including when filtered. Global search must not automatically enumerate sensitive sources or scan entire disks.
- Direct mode invocation; keyboard-first desktop operation, mouse support and touch-friendly Android operation. A directly invoked graphical mode closes with Escape from its root picker (same guarded exit as Ctrl+Q). Temporary views, help, confirmations and pending copies take precedence and Escape cancels them without exiting. Invocation without a mode exposes the main menu and keeps Escape back/cancel navigation.
- Scope mode-specific shortcuts to the active picker/field; Ctrl+D selects a location in Files and requests confirmed deletion in editable Passwords. Keep ordinary text keys, quit, help, Escape and confirmations fixed. Support optional TOML overrides, exact modifier matching, within-context conflict validation and safe default fallback with a visible warning. F1 uses the effective bindings in the active page or modal, and help must never activate the view behind it.
- Close after successful actions where appropriate; Escape cancels. No mandatory desktop background process except where platform capabilities require it.
- Minimal interface, visible selection and highlighted matches; no unnecessary animation.

- Selio is primarily a graphical application, including when launched from a terminal. Report operational errors in the GUI; log startup failures when a window cannot be shown. Do not print errors to the terminal. Explicit CLI data output remains supported. Logs must not contain secrets or password entry names.

## Applications

- Discover installed GUI/application menu entries on Linux and Windows.
  Linux uses XDG desktop entries and their precedence, localized names
  and visibility rules; Windows uses native Start Menu shortcuts plus packaged Start catalogue identities.
- Search application names through shared Smart/explicit search modes.
  Preserve separate identity even for identical display names; launch only
  the selected registered entry. Never execute arbitrary query text.
- Discover and launch outside the GUI event loop. Open directly with
  `selio apps`; close after accepted activation, show errors in the picker.
  Only the per-user installer may configure eligible active i3 shortcuts.
- Cover Linux desktop entries, Windows Start Menu shortcuts and packaged
  Start catalogue identities, not arbitrary command execution.

## Running apps

- A separate searchable window picker is available from the main menu and
  `selio windows`. Tab and the header switch between Applications and
  Running apps; retain the query. Enter focuses the selected existing window.
- Maintain native window identities separately from titles, exclude the
  picker itself and non-task windows, revalidate before activation, and
  keep the picker open on errors. Never store or log window titles.
- Discover and activate through platform adapters. First implementation:
  X11 EWMH and Windows desktop APIs. Report unsupported Wayland
  capability explicitly; do not assume compositor-specific support.

## Search

In the Terms mode, whitespace-separated terms use AND matching across the full candidate path, in any order. Rank by the weakest matching term: exact match, prefix, word-boundary substring, inside-word substring. Highlight all matching fragments. Natural numeric sorting; deterministic ties. Configurable case sensitivity and optional fuzzy matching. Responsive, cancellable file search in configured roots, with exclusions. Never follow directory symlink cycles. Reuse only complete candidate filters when the library can prove narrowing is safe; include matches outside the visible limit and newly discovered entries, and fall back to a full search when necessary. Idle search workers must sleep. Linux virtual system directories are excluded independently of user exclusions.

Windows file search must support all drive letters assigned to the current session, including mapped network drives and removable media. Enumerate drives without scanning them; scan only the selected scope. Keep the default working-directory navigation on both platforms. Allow changing drives from any Windows file scope by clicking the current path in the header or pressing Ctrl+D, and report inaccessible roots in the GUI. Linux uses the same actions to list root, home and mounted storage locations. Preserve the file query when choosing or cancelling a location in either invocation mode; use a separate query to filter locations.

## Configuration

One schema and one TOML configuration per installation: built-in defaults, generated commented configuration for manual editing, and interactive selection of supported values. Interactive edits preserve unrelated settings and comments. Validate changes, apply immediately where possible, support per-setting and full reset. Report settings requiring restart.

All editable text inputs share cursor navigation (Left/Right, Home/End), mouse hit testing and drag selection, Shift selection, Ctrl+A/C/X/V, insertion/replacement and Backspace/Delete. Support Unicode grapheme boundaries without normalization, clipped rendering with a visible caret and selection, and scrolling for long values. Preserve Up/Down result navigation and refresh results only when the query changes. Notes retain multiline navigation and Ctrl+S; generator inputs and password values retain their own validation. Files Ctrl+C copies the full selected result path when no text is selected. Explicit copies/cuts of managed values and generator text use the secret clipboard expiry mechanism.

Manual editor configuration supports single-line clipboard paste and Tab completion of local filesystem paths, including native Windows paths with spaces and backslashes. Cycle ambiguous matches in both directions and allow directory navigation from completion. Keep explicit executable argument arrays and report clipboard or path errors in the GUI.

## Passwords

- Preserve existing Pass entries at all depths for search and copy. Manage independent encrypted entries at `group/subject/field`, e.g. `shops/example/password.gpg`. Only `notes` may contain multiple lines.
- Optional password management is separate from search and copy but directly accessible from Passwords using tabs, Ctrl+E for an existing independent field, and Ctrl+N for the creation workflow. Restore the original query and selection when returning. Do not expose mutation actions in the read-only variant. Browse group / subject / field; each field is an independent encrypted file. Create only explicitly selected fields, never empty placeholders.
- Default field order in TOML: `password`, `user`, `email`, `url`, `token`, `notes`. Existing fields precede missing fields; preserve configured order within each section, then append unconfigured existing fields alphabetically. Show names only; missing fields are dimmed but selectable. Filtering preserves this order.
- At each hierarchy level, Enter selects the highlighted existing name or accepts a new name when there is no match. Navigation alone never creates directories or encrypted files. Escape cancels without writing.
- Password editing uses an initially empty input for new entries, with a persistent visibility toggle (eye icon) on the right. Show Ctrl+G on the right of the Password label. Typing and pasting are supported; Enter saves, Escape cancels. Existing values require explicit overwrite confirmation. Use the same editor with the decrypted value for existing fields. Mask password by default, omit placeholders and retain visibility while typing. Other fields use plain text without a generator. Enter inserts a line break in notes and Ctrl+S saves them. Reject empty values. Keep all values out of process arguments, logs and plaintext temporary files.
- The password generator is implemented in Selio using cryptographically secure system randomness; Pass/Gopass remain responsible for encryption and storage. Ctrl+G opens the generator only from the password editor. Use two rows of controls with graphical checkboxes and a discreet keyboard shortcut hint below; no extra buttons. The controls are length (default 20) and three selectable character groups (alphanumeric, brackets, special); Include and Exclude inputs share the second row. Enter generates into the editor without saving; Escape cancels; Tab navigates controls.
- Default to ASCII, with only alphanumeric characters enabled by default. The alphanumeric group contains ASCII lowercase, uppercase and digits, with at least one of each when selected. Selected groups must be represented; reject impossible combinations. Character sets, defaults and length are configurable in TOML. Include accepts explicit Unicode characters; Exclude removes characters from the allowed pool. Do not derive character sets from the system locale or normalize entered secrets. Length counts Unicode scalar values, from 1 to 1024. Exclude takes precedence over Include. Reject impossible selections in the GUI.
- Search groups and individual entries; copy individual values without exposing other fields.
- Support Pass and Gopass through independent adapters and allow other compatible managers through capability-based adapters. Gopass is the current user choice, not a required backend. Do not require migration or re-encryption for initial testing.
- Two family users have individual GPG keys and passphrases; shared entries encrypted for both recipients. Both desktop users may add, edit and delete. The password-edit build can delete one exact selected Passwords entry via Ctrl+D or its footer action, after a separate confirmation showing the full identifier. Never delete recursively or decrypt for deletion; refresh the list with the existing query, and keep ordinary Delete for text editing. The read-only build has no delete action. Android uses server-enforced read-only Git credentials and has no mutation actions.
- Use existing private Git server; handle conflicts without silent overwrites. Never commit plaintext.
- Delegate cryptography to established implementations. No secrets in arguments, logs, search history, configuration or persistent clipboard history. Selio owns clipboard handling; document OS clipboard limitations.
- Support secure temporary unlocking and automatic locking. Biometric or hardware-backed unlocking where supported and verified. Never store a master passphrase in TOML.
- Initial tests use read-only operations; mutation tests use a disposable store only.

## Integration

Modes are discoverable from the main menu. Integrations define a source, interface and action. Support list, menu, action, input, toggle and slider progressively. Use argument arrays, not implicit shell execution. Support external scripts in any language, stdin/stdout picker and predictable exit codes. Python is optional; no embedded interpreter. Detect unavailable integrations and explain prerequisites.

## Distribution and maintenance

Stable Rust, minimal dependencies, committed lockfile, pinned toolchain once verified. Automated Linux/Windows builds and tests; Android build and device tests when implemented. Native installation/uninstallation and menu/terminal integration. Security audits and controlled dependency updates. No telemetry. Network access only for requested integrations or synchronization.

- On Linux, launch known terminal editors in a terminal emulator, including for extensionless text files and TeX sources. Settings must offer a confirmed restore of all configuration defaults.

- Directory exclusions are enabled by default, including after factory reset. An explicit false disables them; hidden directory filtering is independent. Display their enabled state in the exclusions menu and list; show counts only for data lists, not menu options or input screens; when enabled, prune matching directory names and their subtrees during scanning (case-insensitive on Windows). Prefer the user-selected terminal for terminal editors. Escape cancels an active password-copy process without stopping the shared GPG agent.

## Clipboard

- Use one native clipboard module for paths, text and passwords, without xclip, xsel or wl-copy.
- Support X11 and Wayland; report unsupported clipboard access in the GUI or log. Retry temporary clipboard contention during secret expiry; ordinary Windows text copying does not need a persistent owner process.
- For copy operations, password providers only decrypt and Selio manages the clipboard. Transfer secrets through private pipes, never command arguments or files.
- Clear copied passwords after 45 seconds if still present; never intentionally clear a different clipboard value.
- Keep clipboard ownership after the picker closes; release obsolete owners and cancel pending operations.

- Default GUI scale is 0.85 on Linux and 1.0 on Windows; allow a TOML override. Generator shortcut keys are green, descriptions lowercase gray, with separated groups.

- Desktop user installers select the read-only or password-edit build, preserve settings and password stores on reinstall/uninstall, and keep installed binaries separate from development builds. User-initiated updates use the existing home server manifest and verify the selected archive with SHA-256 before a separate installation confirmation. The owner explicitly accepts unsigned HTTP distribution on the trusted local network for now; independent release authentication and GitHub Releases integration remain future work. Never interpret HTTP checksums as publisher authentication. No background checks.

- Publish native binary packages for both desktop variants without requiring Rust or Cargo on user machines. Keep release archives outside Git history, use a manifest and checksums, and preserve the existing SSH-only distribution workflow.

## Shared libraries with Edutor

Reuse genuinely shared functionality in an independently maintained Rust library repository (working name rust-common), initially matching and filesystem. Keep app-specific policy configurable, pass settings through explicit APIs, and do not depend on either consuming application. Preserve existing behavior with regression tests. Incremental extraction must not block normal application releases. Use pinned revisions for shared dependencies; review licensing before publication. The first compatibility migration uses the published matching crate.

The published shared workspace contains independently consumable crates: matching (text algorithms and scoring), search (query orchestration and adaptive planning), filesystem (file discovery and indexing), words (lexical token discovery and incremental indexing), and catalog (optional command and extension metadata). No crate imports either application. The default data search mode is smart: combine exact, prefix, boundary, substring, AND-term, fuzzy and, once validated, typo-tolerant matching, with a profile-appropriate ranking. Explicit modes remain selectable. Excellent measured defaults require no TOML file; partial overrides and simple per-context settings support different user needs.

Adapt execution to corpus characteristics (item, word, line and byte counts, query complexity, index availability and freshness, update rate, storage cost and resource limits). Prefer direct execution on small in-memory collections; bounded top-k, indexed/streamed discovery, incremental updates, caching and measured parallelism on larger collections. Do not silently change ranking or completeness for an equivalent exact execution strategy. Progressive results must preserve stable selection and cancel obsolete work. Use relevance fixtures and reproducible benchmarks to tune defaults and trade-offs; no unmeasured performance promises. Integration must preserve existing application behavior until an explicit, tested migration.

Selio profiles cover files, directories, applications, commands and windows; discovery must not depend on a particular window manager or compositor. Do not index password stores or secret contents through shared generic providers.


- The compatibility migration must preserve all existing matching, sorting,
  file discovery, exclusions, password operations, menus and commands.
- Use matching and the compatible native filesystem walk API instead of local algorithms.
  Do not enable Smart or add application features as part of this migration.
  Generic file scans must exclude protected credential directories and never
  recurse into link/reparse targets. Dedicated password operations remain separate.
- Keep shared dependencies pinned; commit Cargo.lock after native tests.
  Publish public GitHub dependencies only after both applications complete
  migration and the dependency is available for public builds.

### Smart activation (after the compatibility migration)

Files and ordinary Passwords search (GUI and CLI) use the Rust Common search
API. Files defaults to Smart, while Passwords requires contiguous
space-separated terms even when the shared mode is fuzzy. A single optional
`[search]` table selects other shared settings; per-context presets remain
automatic unless explicitly overridden. Password browse Escape clears a
nonempty search before exit/back; mouse selection never copies a password.
Control lists and password management name creation retain their literal behavior.
File query changes must not narrow by previous Smart matches (Smart is not
monotonic). Preserve full-corpus matching, native paths and cancellation while
keeping the visible result list bounded.

- Applications / Running apps use clearly separated header labels, with an orange underlined active label. Keep the existing selio windows command.


- Applications shows concise standard app names, with numeric duplicate
  suffixes instead of internal launcher IDs. Running apps shows ID,
  Workspace, Application; numeric-only queries select the exact stable
  one-based row ID, text matches the app name only. Prefer real workspace
  names or indices when supported; provide explicit unknown/group labels
  when a platform cannot expose OS names or numbers.


## File picker

- Reuse the Files search, location chooser, hidden-file and exclusion
  configuration in a separate synchronous selection mode. Confirm one or
  multiple files back to the caller, never open them. Preserve path identity
  across filter/scope changes; support anchored range and independent
  multi-selection, full-row selection without checkboxes. Respect the
  caller's single-selection constraint. Space toggles in list focus; text
  editing retains spaces and Ctrl+Space toggles independently. Escape
  cancels temporary views first, clears a nonempty selection next, and only
  closes the picker when nothing is marked. Cancellation emits no paths.
- Files / Recent / Downloads / Network tabs are shared by ordinary Files and Pick;
  retain each source scope and the query, with marked files only in Pick. Use
  native download-directory resolution (localized or redirected paths),
  newest-first Downloads browsing for an empty search (modification time or
  creation fallback; configured matching for nonempty queries),
  system recent history without creating new history, and show empty or
  unavailable sources honestly. Default dark unless the system prefers
  light; support TOML override. Support Linux X11 and Wayland through XDG FileChooser,
  preserve other portal interfaces and previous backend, and support
  Windows with an appropriate native integration. macOS remains planned.


- Global file chooser must be opt-in (default system) and reversible, with
  GTK fallback for unsupported requests in the Debian pilot. Do not claim
  coverage of direct toolkit dialogs or unsupported desktops.


- Show a separate local modification date/time column in Downloads in both
  Files and Pick. Distinguish creation fallback and unavailable timestamps.


- Network discovers existing SMB/CIFS mount points or Windows remote
  drive letters without LAN scanning or new connections. Display Name
  and Modified in Files and Pick, using the Downloads ordering and
  search rules. Select shares via the location header/shortcut; remember
  the chosen share independently and do not block UI on discovery.


- Windows offers an explicit opt-in clipboard picker via Alt+O, with a
  file-list and quoted Unicode paths, and no global dialog replacement.
  System default releases the shortcut; cancel leaves clipboard unchanged.
  Do not inject keystrokes or modify other processes.


### Password repository synchronization

- One silent daily fetch and fast-forward Pull on the first graphical launch may be enabled or disabled; no resident network service. Explicit Check now and Pull remain available. No automatic Push or provider-triggered remote transfers during Selio edits. Persist only the latest scoped remote check snapshot; label cached results.
- Sync shows transfer status and explicit transfer actions; Repository shows a separate scrollable Overview/Details audit with local changes, commits ahead/behind, divergence, check outcome and time. Check now fetches objects into a private Selio ref without updating the active branch or normal tracking refs. Counts are available only when both commit objects exist locally; otherwise report that they differ without inventing counts. Never report stale tracking state as current remote state.
- Daily Pull uses non-interactive authentication and applies only clean fast-forwards. Explicit Pull first fetches and previews server changes in Sync, then requires separate confirmation against the same repository and commit tips. It reports the result and may also create a local merge commit preserving both histories and all independently changed files; stop on conflicts, missing identity, unrelated or ambiguous histories, or uncommitted changes. Never rebase or automatically resolve conflicts. Push is explicit, confirmed and requires authentication; never force-push. Read-only builds expose status/check/pull (including safe explicit merge), never push or content editing.
- Use a separate password Settings tab for auto-detection and manual provider/store selection, existing remote/upstream, Git identity and check interval. Inherited encryption, local branch and SSH authentication are read-only for now. Reuse the active store and its upstream, not an independent sync folder. Explicit Push must verify the configured destination and confirmed commits. No secrets in configuration or logs. Preserve existing commit authorship; verify author and committer identity when creating local commits. Fast-forward Pull or Push of existing commits must not manufacture a new commit merely to record synchronization; a real divergent merge may require one two-parent commit.
- Use native Git commit history to identify who changed entries, when, and which encrypted files changed. No separate connection or transfer audit history is required. Each explicit local mutation must create or preserve the corresponding ordinary local Git commit; do not duplicate provider-created commits or include secrets in descriptions. Commit identity is not authentication.


### Password repository authentication

- Scheduled status checks must never request interactive SSH credentials.
- Explicit checks may request SSH password or key passphrase only when SSH
  needs authentication. The input must be masked, cancellable and not saved.
- Untrusted hosts and unavailable servers must not be treated as missing
  passwords. Host key verification must remain enabled.
- Status checks must not pull, push, fetch or modify password entries.


- Global portal Pick opens at home; an application-specific remembered
  upload directory must not change its initial searchable Files scope.
  Explicit command-line directory and user-selected locations remain valid.
- Display one local commit date, using the system time zone, not an
  author timestamp or a raw UTC offset. Preserve the underlying history.
- On full installation or deferred first use of a configured Git-backed
  Gopass store, native automatic sync and push default to disabled. Verify
  both native settings, initialize once, and preserve explicit later
  choices. Read-only installers and applications must not change them.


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
