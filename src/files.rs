//! Read-only file discovery. Never follows directory symlinks.
use std::{io, path::{Path, PathBuf}, sync::mpsc::SyncSender};

pub fn scan(root: &Path, output: SyncSender<PathBuf>) -> io::Result<()> {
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
            if kind.is_symlink() { continue; }
            if kind.is_dir() && exclusions.iter().any(|name| child.file_name() == std::ffi::OsStr::new(name)) { continue; }
            #[cfg(windows)]
            let hidden = { use std::os::windows::fs::MetadataExt; child.metadata().map(|m| m.file_attributes() & 2 != 0).unwrap_or(false) };
            #[cfg(not(windows))]
            let hidden = child.file_name().to_string_lossy().starts_with('.');
            if hidden && !(if kind.is_dir() { hidden_directories } else { hidden_files }) { continue; }
            let path = child.path();
            if kind.is_dir() && use_exclusions && system_excluded(&path) { continue; }
            if kind.is_dir() { pending.push_back(path.clone()); }
            if (kind.is_dir() || kind.is_file()) && output.send(path).is_err() { return Ok(()); }
        }
    }
    Ok(())
}

pub fn home() -> io::Result<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from).ok_or_else(|| io::Error::other("Home directory unavailable"))
}

pub fn open(path: &Path) -> io::Result<()> {
    let textual = path.is_file() && path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "txt" | "md" | "rs" | "py" | "toml" | "csv" | "json" | "yaml" | "yml" | "sh" | "c" | "cpp" | "h" | "js" | "css" | "ini" | "log"));
    if textual {
        let editor = crate::config::editor()?;
        if let Some((program, args)) = editor.split_first() {
            std::process::Command::new(program).args(args).arg(path).spawn()?;
            return Ok(());
        }
    }
    open_system(path)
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
    { ["/proc", "/sys", "/dev", "/run"].iter().any(|p| path == Path::new(p)) }
    #[cfg(windows)]
    { std::env::var_os("SystemRoot").is_some_and(|root| path.to_string_lossy().eq_ignore_ascii_case(&PathBuf::from(root).join("WinSxS").to_string_lossy())) }
    #[cfg(not(any(target_os = "linux", windows)))]
    { let _ = path; false }
}

/// Use a clipboard owner that survives the picker process on Linux.
pub fn copy_path(path: &Path) -> io::Result<()> {
    use std::{io::Write, process::{Command, Stdio}};
    let text = path.to_str().ok_or_else(|| io::Error::other("Path is not valid Unicode"))?;
    #[cfg(target_os = "linux")]
    let candidates: &[(&str, &[&str])] = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        &[("wl-copy", &[]), ("xclip", &["-selection", "clipboard", "-in"]), ("xsel", &["--clipboard", "--input"])]
    } else { &[("xclip", &["-selection", "clipboard", "-in"]), ("xsel", &["--clipboard", "--input"])] };
    #[cfg(windows)]
    let candidates: &[(&str, &[&str])] = &[("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", "[Console]::InputEncoding = [System.Text.Encoding]::UTF8; Set-Clipboard -Value ([Console]::In.ReadToEnd())"])];
    #[cfg(not(any(target_os = "linux", windows)))]
    let candidates: &[(&str, &[&str])] = &[];
    for (program, args) in candidates {
        let Ok(mut child) = Command::new(program).args(*args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { continue; };
        let written = child.stdin.take().is_some_and(|mut input| input.write_all(text.as_bytes()).is_ok());
        if child.wait().is_ok_and(|status| status.success()) && written { return Ok(()); }
    }
    Err(io::Error::other("Clipboard unavailable; install wl-clipboard, xclip or xsel on Linux"))
}
