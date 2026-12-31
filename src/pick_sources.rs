//! Native sources for the file chooser. Read-only; no history is created.
use std::{io, path::{Path, PathBuf}, sync::atomic::{AtomicBool, Ordering}};
const MAX_RECENT: usize = 2000;

#[cfg(target_os = "linux")]
pub fn downloads() -> io::Result<PathBuf> {
    let home = crate::files::home()?;
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
        .filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".config"));
    match std::fs::read_to_string(config.join("user-dirs.dirs")) {
        Ok(text) => {
            if let Some(path) = xdg_download_dir(&text, &home)? {
                return check_download(path, &home);
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    check_download(home.join("Downloads"), &home)
}

#[cfg(any(target_os = "linux", test))]
fn xdg_download_dir(text: &str, home: &Path) -> io::Result<Option<PathBuf>> {
    // XDG user-dirs stores a double-quoted absolute path or $HOME-relative
    // path. Parse data only: never source or execute the shell file.
    for line in text.lines() {
        let Some(value) = line.trim().strip_prefix("XDG_DOWNLOAD_DIR=") else { continue; };
        let invalid = || io::Error::other("Invalid XDG_DOWNLOAD_DIR");
        let value = value.strip_prefix('"').and_then(|s| s.strip_suffix('"')).ok_or_else(invalid)?;
        let (base, tail) = if value == "$HOME" { (home.to_path_buf(), "") }
            else if let Some(tail) = value.strip_prefix("$HOME/") { (home.to_path_buf(), tail) }
            else if let Some(tail) = value.strip_prefix('/') { (PathBuf::from("/"), tail) }
            else { return Err(invalid()); };
        let mut decoded = String::new();
        let mut chars = tail.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    let escaped = chars.next().ok_or_else(invalid)?;
                    if !matches!(escaped, '\\' | '"' | '$' | '`') { decoded.push('\\'); }
                    decoded.push(escaped);
                }
                '$' | '`' | '"' | '\0' => return Err(invalid()),
                c => decoded.push(c),
            }
        }
        return Ok(Some(base.join(decoded.trim_start_matches('/'))));
    }
    Ok(None)
}

fn check_download(path: PathBuf, home: &Path) -> io::Result<PathBuf> {
    if path == home || !path.is_absolute() || !path.is_dir() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "System Downloads directory unavailable or disabled"));
    }
    Ok(path)
}

#[cfg(windows)]
pub fn downloads() -> io::Result<PathBuf> {
    use std::{ffi::{c_void, OsString}, os::windows::ffi::OsStringExt};
    #[repr(C)]
    struct Guid { a: u32, b: u16, c: u16, d: [u8; 8] }
    const DOWNLOADS: Guid = Guid { a: 0x374de290, b: 0x123f, c: 0x4565, d: [0x91,0x64,0x39,0xc4,0x92,0x5e,0x46,0x7b] };
    #[link(name = "shell32")]
    extern "system" { fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: *mut c_void, output: *mut *mut u16) -> i32; }
    #[link(name = "ole32")]
    extern "system" { fn CoTaskMemFree(ptr: *mut c_void); }
    let mut raw = std::ptr::null_mut();
    let result = unsafe { SHGetKnownFolderPath(&DOWNLOADS, 0, std::ptr::null_mut(), &mut raw) };
    let path = if result >= 0 && !raw.is_null() {
        let mut len = 0;
        unsafe {
            while *raw.add(len) != 0 { len += 1; }
            Some(PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(raw, len))))
        }
    } else { None };
    if !raw.is_null() { unsafe { CoTaskMemFree(raw.cast()); } }
    check_download(path.ok_or_else(|| io::Error::other("System Downloads directory unavailable"))?, &crate::files::home()?)
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn downloads() -> io::Result<PathBuf> {
    let home = crate::files::home()?;
    check_download(home.join("Downloads"), &home)
}

// A bounded snapshot of native recent-file records. Only real files are
// returned, never URLs, remote URI hosts, saved commands or shortcuts.
pub fn recent(cancel: &AtomicBool) -> io::Result<Vec<PathBuf>> {
    let candidates = native_recent(cancel)?;
    let hidden_files = crate::config::hidden("hidden_files")?;
    let hidden_dirs = crate::config::hidden("hidden_directories")?;
    let exclusions = if crate::config::use_exclusions()? { crate::config::exclusions()? } else { vec![] };
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::new();
    for path in candidates {
        if cancel.load(Ordering::Relaxed) || result.len() >= MAX_RECENT { break; }
        if !allowed_recent(&path, hidden_files, hidden_dirs, &exclusions) || !path.is_file() { continue; }
        // Check the resolved target too, without changing the displayed path.
        let Ok(resolved) = std::fs::canonicalize(&path) else { continue; };
        if !allowed_recent(&resolved, hidden_files, hidden_dirs, &exclusions) { continue; }
        if seen.insert(resolved) { result.push(path); }
    }
    Ok(result)
}

fn allowed_recent(path: &Path, hidden_files: bool, hidden_dirs: bool, exclusions: &[String]) -> bool {
    if !path.is_absolute() || crate::files::system_excluded(path) { return false; }
    let Some(name) = path.file_name() else { return false; };
    if !hidden_files && name.to_string_lossy().starts_with('.') { return false; }
    for part in path.parent().into_iter().flat_map(Path::components) {
        let std::path::Component::Normal(name) = part else { continue; };
        let name = name.to_string_lossy();
        if matches!(name.to_ascii_lowercase().as_str(), ".password-store" | ".gnupg" | ".ssh" | ".gopass" | "gopass" | "winsxs")
            || (!hidden_dirs && name.starts_with('.'))
            || exclusions.iter().any(|e| if cfg!(windows) { e.eq_ignore_ascii_case(&name) } else { e == name.as_ref() }) { return false; }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN: u32 = 2;
        if !hidden_files && std::fs::metadata(path).is_ok_and(|m| m.file_attributes() & HIDDEN != 0) { return false; }
        if !hidden_dirs && path.ancestors().skip(1).any(|p| std::fs::metadata(p).is_ok_and(|m| m.file_attributes() & HIDDEN != 0)) { return false; }
    }
    true
}

#[cfg(target_os = "linux")]
fn native_recent(cancel: &AtomicBool) -> io::Result<Vec<PathBuf>> {
    use std::io::Read;
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
        .filter(|p| p.is_absolute()).unwrap_or(crate::files::home()?.join(".local/share"));
    let file = match std::fs::File::open(data.join("recently-used.xbel")) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    let mut xml = Vec::new();
    file.take(16 * 1024 * 1024 + 1).read_to_end(&mut xml)?;
    if xml.len() > 16 * 1024 * 1024 { return Err(io::Error::other("Recent file history is too large")); }
    parse_xbel(&xml, cancel)
}

#[cfg(target_os = "linux")]
fn parse_xbel(xml: &[u8], cancel: &AtomicBool) -> io::Result<Vec<PathBuf>> {
    use quick_xml::{Reader, events::Event};
    let mut reader = Reader::from_reader(xml);
    let mut entries = Vec::new();
    loop {
        if cancel.load(Ordering::Relaxed) { return Ok(vec![]); }
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) if e.name().as_ref() == b"bookmark" => {
                let (mut uri, mut visited, mut modified, mut added) = (None, None, None, None);
                for attr in e.attributes().flatten() {
                    #[allow(deprecated)]
                    let Ok(value) = attr.decode_and_unescape_value(reader.decoder()) else { continue; };
                    match attr.key.as_ref() {
                        b"href" => uri = local_file_uri(&value),
                        b"visited" => visited = Some(value.into_owned()),
                        b"modified" => modified = Some(value.into_owned()),
                        b"added" => added = Some(value.into_owned()),
                        _ => {}
                    }
                }
                if let Some(path) = uri { entries.push((visited.or(modified).or(added).unwrap_or_default(), path)); }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return Err(io::Error::other("Invalid recent file history")),
        }
    }
    // XBEL timestamps from GTK are ISO-8601 UTC strings.
    entries.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(entries.into_iter().map(|(_, p)| p).collect())
}

#[cfg(target_os = "linux")]
fn local_file_uri(uri: &str) -> Option<PathBuf> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let rest = uri.strip_prefix("file://")?;
    let path = if rest.starts_with('/') { rest } else {
        rest.strip_prefix("localhost").filter(|p| p.starts_with('/'))?
    };
    if path.starts_with("//") || path.contains(['?', '#']) { return None; }
    let mut decoded = Vec::new();
    let mut bytes = path.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let high = (bytes.next()? as char).to_digit(16)?;
            let low = (bytes.next()? as char).to_digit(16)?;
            let b = ((high << 4) | low) as u8;
            if b == 0 { return None; }
            decoded.push(b);
        } else { if b == 0 { return None; } decoded.push(b); }
    }
    if decoded.starts_with(b"//") { return None; }
    Some(PathBuf::from(OsString::from_vec(decoded)))
}

#[cfg(windows)]
fn native_recent(cancel: &AtomicBool) -> io::Result<Vec<PathBuf>> {
    use std::{io::{Read, Seek, SeekFrom}, os::windows::process::CommandExt,
        process::{Command, Stdio}, time::{Duration, Instant}};
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::other("Windows system directory unavailable"))?;
    let exe = root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    // Read the native Recent folder's existing links. Never launch, resolve
    // interactively, save, or otherwise modify a link. Output targets only.
    let script = r#"
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$ErrorActionPreference = 'Stop'
$recent = [Environment]::GetFolderPath('Recent')
if ([string]::IsNullOrWhiteSpace($recent)) { exit 0 }
$shell = New-Object -ComObject WScript.Shell
Get-ChildItem -LiteralPath $recent -Filter '*.lnk' -File |
    Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 2000 |
    ForEach-Object {
        try {
            $target = [string]$shell.CreateShortcut($_.FullName).TargetPath
            if ($target) { [Console]::Write($target + [char]0) }
        } catch {}
    }
"#;
    let mut output = tempfile::tempfile()?;
    let mut child = Command::new(exe).args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script])
        .creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::from(output.try_clone()?)).stderr(Stdio::null()).spawn()?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err(io::Error::other("Windows recent file discovery failed")),
            Ok(None) if !cancel.load(Ordering::Relaxed) && started.elapsed() < Duration::from_secs(8) =>
                std::thread::sleep(Duration::from_millis(40)),
            _ => { let _ = child.kill(); let _ = child.wait(); return Err(io::Error::other("Recent file discovery interrupted")); }
        }
    }
    output.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    output.take(16 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 16 * 1024 * 1024 { return Err(io::Error::other("Recent file history is too large")); }
    Ok(bytes.split(|b| *b == 0).filter_map(|s| std::str::from_utf8(s).ok())
        .filter(|s| !s.is_empty()).map(PathBuf::from).collect())
}

#[cfg(not(any(target_os = "linux", windows)))]
fn native_recent(_: &AtomicBool) -> io::Result<Vec<PathBuf>> { Err(io::Error::other("Recent files unavailable on this system")) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn download_directory_parses_localized_path_without_shell() {
        let home = Path::new("/home/test");
        assert_eq!(xdg_download_dir("XDG_DOWNLOAD_DIR=\"$HOME/Pobrane pliki\"",home).unwrap(), Some(home.join("Pobrane pliki")));
        assert_eq!(xdg_download_dir("XDG_DOWNLOAD_DIR=\"$HOME\"",home).unwrap(), Some(home.to_path_buf()));
        assert!(xdg_download_dir("XDG_DOWNLOAD_DIR=\"$(whoami)\"",home).is_err());
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn recent_uri_and_xbel() {
        let xml = br#"<xbel><bookmark href="file:///tmp/first%20file" visited="2026-01-01T10:00:00Z"/><bookmark href="file://localhost/tmp/a&amp;b" visited="2026-01-02T10:00:00Z"/><bookmark href="file://remote/tmp/no"/><bookmark href="https://example.com/no"/></xbel>"#;
        assert_eq!(parse_xbel(xml,&AtomicBool::new(false)).unwrap(), vec![PathBuf::from("/tmp/a&b"),PathBuf::from("/tmp/first file")]);
        assert!(local_file_uri("file:///tmp/a%00").is_none());
        assert!(local_file_uri("file://server/file").is_none());
    }
    #[test]
    fn recent_respects_credential_and_hidden_paths() {
        let root = std::env::temp_dir();
        assert!(!allowed_recent(&root.join(".password-store/secret.gpg"),true,true,&[]));
        assert!(!allowed_recent(&root.join(".hidden/file"),true,false,&[]));
        assert!(!allowed_recent(&root.join("excluded/file"),true,true,&["excluded".into()]));
    }
}
