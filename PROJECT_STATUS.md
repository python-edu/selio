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
