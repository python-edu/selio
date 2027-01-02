# Selio

A small, lightweight launcher for **Linux and Windows**, written in Rust.

**Important: To use passwords in Selio, you must install and configure Pass or Gopass yourself, including the password store and encryption keys.** Selio does not install these password managers. They are not required for file search or application launching.

Selio is a personal open-source project created to solve everyday problems: accessing passwords, finding files and launching applications in a simple and consistent way.

The project is designed and tested by its author, with code written using AI (ChatGPT by OpenAI).

| Passwords | Files |
|---|---|
| ![Passwords](docs/screenshots/passwords.webp) | ![Files](docs/screenshots/files.webp) |

## Motivation

The goal is to provide one easy-to-use tool for Linux and Windows, including for people without technical knowledge.

Selio works with existing tools rather than replacing them.

## Design

- Simple, compact windows.
- Keyboard-first interface with mouse support.
- Intuitive and consistent tab-based navigation.
- A small number of context-sensitive keyboard shortcuts.

| Key | Action |
|---|---|
| Tab | Switch tabs |
| Esc | Go back or close |
| Enter | Perform the current action |
| F1 | Show available shortcuts |

## Quick access

| Function | Linux \* | Windows |
|---|---|---|
| Passwords | Mod+P | Alt+P |
| Files | Mod+F | Alt+F |
| Applications | Mod+A | Alt+A |
| Running apps \*\* | Mod+D | Alt+D |
| Select and attach files | Application file dialog | Alt+O |

\* On Linux, keyboard shortcuts depend on your desktop configuration. Mod can be Alt, Super or another configured modifier key.

\*\* Applications and Running apps can also be accessed by switching tabs with Tab.

## Passwords

Supported password managers: Pass and Gopass.

Passwords can be stored locally, with or without Git, or shared between multiple computers using a central repository, which requires Git and SSH.

### Local storage

- No central repository or network connection required.
- Git is optional and can be used to keep a history of password changes.
- In the Full edition, changes to a Git-based password store are automatically committed locally.

### Shared storage

- Each computer has its own local Git repository connected to a central repository using SSH.
- **Pull** — downloads updates from the central repository, automatically once a day if enabled, or manually with confirmation.
- **Push** — uploads local changes to the central repository. Always manual, with confirmation.
- Encryption and password storage are handled by Pass or Gopass.

### Full and Read-only editions

| Feature | Full | Read-only |
|---|---|---|
| Search and copy passwords | Yes | Yes |
| Automatic Pull | Yes | Yes |
| Manual Pull | Yes | Yes |
| Add passwords | Yes | No |
| Edit passwords | Yes | No |
| Delete passwords | Yes | No |
| Generate passwords | Yes | No |
| Push | Yes | No |

Pull and Push require a configured central repository.

All non-password features are available in both editions.

## Files

Quickly find and open files using four tabs:

- **Files** — browse and search folders and drives.
- **Recent** — recently used files.
- **Downloads** — downloaded files, newest first.
- **Network** — connected network drives and shared folders.

Smart search is enabled by default. It helps find files even when you remember only part of their name.

For example, searching for `cfg` can find `config.toml`.

Other search modes include exact, prefix, substring, fuzzy and regular expression matching.

File paths can also be copied to the clipboard.

## File selection and attachments

The File Picker allows you to select one or more files for use in another application.

**Linux**

Selio can replace the standard file-selection dialog in supported applications, for example when attaching documents to a message.

**Windows**

Press Alt+O, select files and use Ctrl+V to paste them into another application that supports file pasting.

Enable these integrations in Selio settings under **Global file chooser**. Linux integration may require additional setup.

## Applications

- Search and launch installed applications.
- Search and switch to applications that are already running.
- Switch between these two views using Tab.

## Supported platforms

- Linux — X11 and Wayland.
- Windows 11.

Switching between running applications is currently supported on X11 and Windows. Some desktop integrations have platform-specific limitations.

## Requirements

Selio does not require a password manager to search files or launch applications.

| Feature | Requirements |
|---|---|
| Password access | Pass or Gopass with configured encryption keys |
| Local Git history | Git |
| Password synchronization | Git, SSH and a central repository |
| Linux application launcher | GIO |
| Building from source | Rust and Cargo |

Prebuilt packages do not require Rust or Cargo.

## Installation

Choose your operating system and edition: Full or Read-only.

Two installation methods are available:

### Manual setup

Extract the package, run Selio and configure your own shortcuts.

### Automatic setup

Extract the package and run the included installer.

The installer:

- Installs Selio for the current user.
- Adds Selio to the application menu.
- Configures supported keyboard shortcuts.
- Sets up automatic startup of the Windows shortcut listener.
- Preserves existing Selio settings and password stores.
- Provides an uninstall script.

Administrator rights are not required for standard installation.

## Future development

- Custom script-based actions and extensions, inspired by Rofi.
- Further desktop integration.

## Documentation

- [Usage and configuration](USAGE.md)
- [Build and installation](BUILD.md)
- [Release information](RELEASE.md)
- [Changelog](CHANGELOG.md)

## License

Selio is free and open-source software, released under the [MIT License](LICENSE).
