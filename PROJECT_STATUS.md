# Project status

## Bootstrap

- Requirements and architecture drafted.
- Initial dependency-free search ranking function and unit tests written; not compiled or executed.
- No GUI, password adapter, file traversal, configuration parser or Android implementation yet.

## Next steps

1. Verify the Rust bootstrap and refine search ranking/natural sorting.
2. Implement read-only Pass adapter with mock commands and disposable GPG store tests.
3. Evaluate desktop GUI and Android compatibility before committing to dependencies.
4. Implement desktop picker and test with existing Pass store in read-only mode.
5. Implement file search and TOML configuration.
6. Implement desktop mutation/sync with conflict handling and test Gopass on Windows.
7. Implement Android read-only client and verify multi-recipient GPG compatibility.

Open decisions: final name availability, GUI stack, Android crypto/Git backend, unlock strategy, supported OS versions and exact shortcut defaults.

## Local development

Bootstrap: both tests passed on the user's Linux machine. Repository remains local; no GitHub required.
Read-only Pass CLI implemented for listing, searching and delegating clipboard copying. New code not compiled in preparation environment. Natural sorting and GUI remain pending.

Pass CLI: all three tests and release build passed on the user's Linux machine; listing, search and copying verified manually. Desktop GUI prototype added; build and interaction tests pending. File search, configuration, Android and Windows adapters remain pending. GUI dependency choice is provisional until platform and resource tests.

The eframe prototype passed Linux build and manual password copying. A separate experimental software renderer is provided for comparison; compilation and runtime validation are pending. It is not a production replacement.
