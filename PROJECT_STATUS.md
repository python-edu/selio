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
