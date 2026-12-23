# Architecture

## Design

Shared Rust core with separate platform adapters and UI frontends. Keep domain logic independent of GUI, operating system and password backend.

```text
UI / CLI
    -> application controller
        -> search / configuration / integration engine
        -> password provider / file provider
            -> platform adapters / external tools
```

## Boundaries

- Search: pure functions, ranking and sorting, no I/O.
- Configuration: typed schema, defaults, validation, comment-preserving edits.
- Integrations: explicit executable and argument arrays; cancellation and error handling.
- Password provider: list identifiers, copy/read, capability-gated mutations and synchronization. Desktop Pass/Gopass adapters; Android backend to be selected after a compatibility and security spike.
- Files: platform-aware access, bounded traversal and cancellation.
- UI: shared interaction semantics, desktop keyboard/mouse and mobile touch.

Do not assume desktop CLI tools are available on Android. Evaluate GUI and Android OpenPGP/Git options before selecting dependencies. Android must enforce read-only access on the server as well as in the UI. Do not implement cryptography ourselves.

## Initial milestone

Implement and test search core first. Then implement read-only Pass listing and copying against a disposable store, followed by desktop UI. No automatic synchronization or mutation of the real store during initial tests.

## Desktop GUI

GUI layout uses logical dimensions converted to physical pixels using the current window scale factor. Fonts are rasterized at the scaled size. Windows centers the initial window on its monitor; Linux window placement remains managed by the window manager.

The selected desktop renderer uses winit, softbuffer and fontdue in `src/gui.rs` and `src/gui/`. It does not require OpenGL. The eframe experiment was removed after Linux measurements showed lower memory use, binary size and dependency count with software rendering. Android may use a separate frontend; compatibility is not yet verified. The picker holds identifiers only. A cancellable worker decrypts and passes the first line through a private pipe to a native clipboard owner.

Password listing uses a background thread and a one-shot channel. The GUI polls while loading; leaving the password picker signals cancellation and joins its worker. Pass traversal checks cancellation between entries; Gopass listing polls its child every 25 ms and terminates its process group on cancellation. A separate pipe reader drains stdout. Filesystem calls can still delay cancellation. The editor settings label reports the desktop text/plain association, while opening still uses the existing per-file system association.

GUI responsibilities are split without introducing another controller: `gui.rs` owns picker state and input routing, `gui/settings.rs` handles settings pages and actions, `gui/view.rs` draws the picker, `gui/render.rs` provides text rasterization, and `gui/background.rs` polls background operations.

The active picker page is represented by one `Page` enum (menu, files, passwords or settings), rather than independent mode flags. Settings use a dedicated `SettingsPage` enum with explicit parent navigation. All page transitions share the query, selection, entry and error reset logic.

Background polling sets the event-loop schedule once per cycle: 50 ms while a search, password listing or password copy is pending, otherwise idle. Password listing state is derived from worker presence; only file search retains a snapshot busy flag.

File result metadata is stored in row order alongside the displayed labels. Both vectors are replaced together from each search snapshot; opening, copying and drawing use the same row index instead of label-keyed maps.
