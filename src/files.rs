//! Read-only file discovery. Never follows directory symlinks.
use std::{io, path::{Path, PathBuf}, sync::mpsc::SyncSender};

#[cfg(any(windows, test))]
fn drive_roots(mask: u32) -> Vec<String> {
    (0u8..26).filter(|&i| mask & (1u32 << i) != 0)
        .map(|i| format!("{}:\\", (b'A' + i) as char)).collect()
}

#[cfg(windows)]
pub fn logical_drives() -> io::Result<Vec<String>> {
    #[link(name = "kernel32")]
    extern "system" { fn GetLogicalDrives() -> u32; }
    // Windows supplies the assigned drive letters, including mapped drives.
    let mask = unsafe { GetLogicalDrives() };
    if mask == 0 { return Err(io::Error::last_os_error()); }
    Ok(drive_roots(mask))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntryKind { File, Directory, Link, BrokenLink }

pub fn scan(root: &Path, output: SyncSender<(PathBuf, EntryKind)>) -> io::Result<()> {
    if system_excluded(root) { return Err(io::Error::other("System directory excluded")); }
    let hidden_files = crate::config::hidden("hidden_files")?;
    let hidden_directories = crate::config::hidden("hidden_directories")?;
    let use_exclusions = crate::config::use_exclusions()?;
    let exclusions = if use_exclusions { crate::config::exclusions()? } else { vec![] };
    let mut pending = std::collections::VecDeque::from([root.to_path_buf()]);
    while let Some(dir) = pending.pop_front() {
        let children = match std::fs::read_dir(&dir) {
            Ok(children) => children,
            Err(e) if dir != root => { let _ = e; continue; }
            Err(e) => return Err(e),
        };
        for child in children.flatten() {
            let Ok(kind) = child.file_type() else { continue; };
            if kind.is_dir() && exclusions.iter().any(|name| child.file_name() == std::ffi::OsStr::new(name)) { continue; }
            let hidden = child.file_name().to_string_lossy().starts_with('.');
            #[cfg(windows)]
            let hidden = hidden || { use std::os::windows::fs::MetadataExt; child.metadata().map(|m| m.file_attributes() & 2 != 0).unwrap_or(false) };
            if hidden && !(if kind.is_dir() { hidden_directories } else { hidden_files }) { continue; }
            let path = child.path();
            if kind.is_dir() && system_excluded(&path) { continue; }
            if kind.is_dir() { pending.push_back(path.clone()); }
            let entry_kind = if kind.is_symlink() {
                match std::fs::metadata(&path) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => EntryKind::BrokenLink,
                    _ => EntryKind::Link,
                }
            } else if kind.is_dir() { EntryKind::Directory }
            else if kind.is_file() { EntryKind::File }
            else { continue; };
            if output.send((path, entry_kind)).is_err() { return Ok(()); }
        }
    }
    Ok(())
}

pub fn home() -> io::Result<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from).ok_or_else(|| io::Error::other("Home directory unavailable"))
}

fn text_sample(bytes: &[u8]) -> bool {
    // Allow ordinary text whitespace and an incomplete UTF-8 character at the sample boundary.
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text,
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or(""),
        Err(_) => return false,
    };
    text.chars().all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
}

fn text_without_extension(path: &Path) -> bool {
    use std::io::Read;
    if path.extension().is_some() { return false; }
    let mut sample = Vec::new();
    std::fs::File::open(path).and_then(|f| f.take(8192).read_to_end(&mut sample)).is_ok() && text_sample(&sample)
}

pub fn open(path: &Path) -> io::Result<()> {
    let textual = path.is_file() && path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "txt" | "md" | "rs" | "py" | "toml" | "csv" | "json" | "yaml" | "yml" | "sh" | "c" | "cpp" | "h" | "js" | "css" | "ini" | "log" | "tex" | "bib"));
    let textual = textual || (path.is_file() && text_without_extension(path));
    if textual {
        let editor = crate::config::editor()?;
        if let Some((program, args)) = editor.split_first() {
            let mut command = editor_command(program, args, path)?;
            command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn()?;
            return Ok(());
        }
    }
    open_system(path)
}

#[cfg(any(target_os = "linux", test))]
fn terminal_editor(program: &str) -> bool {
    matches!(Path::new(program).file_name().and_then(|n| n.to_str()),
        Some("nvim" | "vim" | "vi" | "micro" | "nano" | "helix" | "hx" | "fe"))
}

fn editor_command(program: &str, args: &[String], path: &Path) -> io::Result<std::process::Command> {
    use std::process::Command;
    #[cfg(target_os = "linux")]
    if terminal_editor(program) {
        // Prefer the desktop terminal selector, or an explicit user choice.
        if let Ok(value) = std::env::var("TERMINAL") {
            if let Some(parts) = shlex::split(&value) {
                if let Some((terminal, options)) = parts.split_first() {
                    if crate::config::available(terminal) {
                        let flag = if Path::new(terminal).file_name().and_then(|n| n.to_str()) == Some("gnome-terminal") { "--" } else { "-e" };
                        let mut command = Command::new(terminal);
                        command.args(options).arg(flag).arg(program).args(args).arg(path);
                        return Ok(command);
                    }
                }
            }
        }
        if crate::config::available("xdg-terminal-exec") {
            let mut command = Command::new("xdg-terminal-exec");
            command.arg(program).args(args).arg(path);
            return Ok(command);
        }
        // Each terminal receives an argument vector, never a shell command.
        for (terminal, flag) in [("x-terminal-emulator", "-e"), ("kitty", "-e"), ("alacritty", "-e"), ("foot", "-e"), ("konsole", "-e"), ("gnome-terminal", "--"), ("xterm", "-e")] {
            if crate::config::available(terminal) {
                let mut command = Command::new(terminal);
                command.arg(flag).arg(program).args(args).arg(path);
                return Ok(command);
            }
        }
        return Err(io::Error::other("No supported terminal emulator found"));
    }
    let mut command = Command::new(program);
    command.args(args).arg(path);
    Ok(command)
}

pub fn open_system(path: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    { std::process::Command::new("xdg-open").arg(path).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn()?; Ok(()) }
    #[cfg(target_os = "windows")]
    { std::process::Command::new("explorer.exe").arg(path).spawn()?; Ok(()) }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    { let _ = path; Err(io::Error::other("File opening unsupported")) }
}

fn system_excluded(path: &Path) -> bool {
    #[cfg(target_os = "linux")]
    { ["/proc", "/sys", "/dev", "/run"].iter().any(|p| path.starts_with(Path::new(p))) }
    #[cfg(windows)]
    { std::env::var_os("SystemRoot").is_some_and(|root| path.to_string_lossy().eq_ignore_ascii_case(&PathBuf::from(root).join("WinSxS").to_string_lossy())) }
    #[cfg(not(any(target_os = "linux", windows)))]
    { let _ = path; false }
}

pub fn copy_path(path: &Path) -> io::Result<()> {
    crate::clipboard::copy(path.to_str().ok_or_else(|| io::Error::other("Path is not valid Unicode"))?, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_drive_roots() {
        assert_eq!(drive_roots((1 << 2) | (1 << 3) | (1 << 22) | (1 << 25)),
            ["C:\\", "D:\\", "W:\\", "Z:\\"]);
        assert!(drive_roots(0).is_empty());
        assert!(drive_roots(1 << 26).is_empty());
    }
    #[test]
    fn terminal_editor_detection() {
        assert!(terminal_editor("/usr/bin/nvim"));
        assert!(terminal_editor("micro"));
        assert!(!terminal_editor("gvim"));
        assert!(!terminal_editor("code"));
    }
    #[test]
    fn extensionless_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("00info");
        std::fs::write(&path, "Zażółć\n").unwrap();
        assert!(text_without_extension(&path));
        std::fs::write(&path, [0, 1, 2]).unwrap();
        assert!(!text_without_extension(&path));
    }
}
