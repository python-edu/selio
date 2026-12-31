//! Read-only file discovery. Never follows directory symlinks.
use std::{io, path::{Path, PathBuf}, sync::{atomic::AtomicBool, mpsc::SyncSender}};
use rust_common_filesystem::{walk, Limits, ScanError, ScanOptions, WalkOptions};
pub use rust_common_filesystem::EntryKind;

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

#[cfg(windows)]
pub fn locations() -> io::Result<Vec<String>> { logical_drives() }

#[cfg(not(windows))]
pub fn locations() -> io::Result<Vec<String>> {
    let mut roots = vec!["/".to_owned()];
    if let Ok(path) = home() {
        let path = path.to_string_lossy().into_owned();
        if !roots.contains(&path) { roots.push(path); }
    }
    #[cfg(target_os = "linux")]
    for path in mounted_locations(&std::fs::read_to_string("/proc/self/mountinfo")?) {
        if !roots.contains(&path) { roots.push(path); }
    }
    Ok(roots)
}

#[cfg(any(target_os = "linux", test))]
fn mounted_locations(info: &str) -> Vec<String> {
    let mut roots = std::collections::BTreeSet::new();
    for line in info.lines() {
        let Some((left, right)) = line.split_once(" - ") else { continue; };
        let Some(raw) = left.split_whitespace().nth(4) else { continue; };
        let Some(kind) = right.split_whitespace().next() else { continue; };
        if matches!(kind, "proc" | "sysfs" | "tmpfs" | "devtmpfs" | "devpts" | "cgroup" | "cgroup2" | "overlay" | "squashfs" | "autofs" | "nsfs" | "mqueue" | "hugetlbfs" | "debugfs" | "tracefs" | "securityfs" | "pstore" | "configfs" | "fusectl" | "bpf" | "rpc_pipefs" | "binfmt_misc") { continue; }
        // mountinfo escapes whitespace and literal backslashes with octal codes.
        let path = raw.replace("\\040", " ").replace("\\011", "\t").replace("\\012", "\n").replace("\\134", "\\");
        let p = Path::new(&path);
        if path != "/" && !system_excluded(p) && !p.starts_with("/boot") && !p.starts_with("/snap") {
            roots.insert(path);
        }
    }
    roots.into_iter().collect()
}

pub fn scan(root: &Path, output: SyncSender<(PathBuf, EntryKind)>, cancel: &AtomicBool) -> io::Result<()> {
    if system_excluded(root) { return Err(io::Error::other("System directory excluded")); }
    let hidden_files = crate::config::hidden("hidden_files")?;
    let hidden_directories = crate::config::hidden("hidden_directories")?;
    let use_exclusions = crate::config::use_exclusions()?;
    let exclusions = if use_exclusions { crate::config::exclusions()? } else { vec![] };
    scan_with_options_cancel(root, output, hidden_files, hidden_directories, &exclusions, cancel)
}

#[cfg(test)]
fn scan_with_options(root: &Path, output: SyncSender<(PathBuf, EntryKind)>, hidden_files: bool, hidden_directories: bool, exclusions: &[String]) -> io::Result<()> {
    scan_with_options_cancel(root, output, hidden_files, hidden_directories, exclusions, &AtomicBool::new(false))
}

fn scan_with_options_cancel(root: &Path, output: SyncSender<(PathBuf, EntryKind)>, hidden_files: bool, hidden_directories: bool, exclusions: &[String], cancel: &AtomicBool) -> io::Result<()> {
    // Match existing Selio settings and mixed-entry scope.
    // The common library enforces protected credential/system directories
    // and does not recurse into links, including Windows reparse points.
    let options = WalkOptions {
        filters: ScanOptions {
            skip_technical_dirs: !exclusions.is_empty(),
            excluded_dir_names: exclusions.to_vec(),
            include_technical_dirs: Vec::new(),
        },
        hidden_files,
        hidden_directories,
        include_links: true,
        // Existing Selio allows mounted storage within a selected root.
        cross_mounts: true,
    };
    // Preserve the existing uncapped scan of the selected root. The host
    // still owns the bounded presentation cache and cancels by flag and dropping rx.
    match walk(root, Limits::unbounded(), &options, cancel, |entry| {
        output.send((root.join(entry.relative), entry.kind)).is_ok()
    }) {
        Ok(_) | Err(ScanError::Cancelled) => Ok(()),
        Err(ScanError::Io(error)) => Err(error),
    }
}

// Windows canonicalize() can add a verbatim prefix, while Known Folders
// and Recent links normally return ordinary drive paths. Recognize this
// representation difference without folding case-sensitive directory names.
#[cfg(windows)]
pub fn normalized_windows_path(path: &Path) -> PathBuf {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    match parts.next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::VerbatimDisk(letter) => {
                let mut normal = PathBuf::from(format!("{}:\\", letter as char));
                for part in parts { if part != Component::RootDir { normal.push(part.as_os_str()); } }
                normal
            }
            Prefix::VerbatimUNC(server, share) => {
                let mut prefix = std::ffi::OsString::from(r"\\");
                prefix.push(server);
                prefix.push(r"\");
                prefix.push(share);
                prefix.push(r"\");
                let mut normal = PathBuf::from(prefix);
                for part in parts { if part != Component::RootDir { normal.push(part.as_os_str()); } }
                normal
            }
            _ => path.to_path_buf(),
        },
        _ => path.to_path_buf(),
    }
}

/// Human-readable file label. Never use this for opening or returning paths:
/// verbatim Windows paths retain their original semantics in PathBuf.
pub fn display_path(path: &Path) -> String {
    #[cfg(windows)]
    { normalized_windows_path(path).to_string_lossy().into_owned() }
    #[cfg(not(windows))]
    { path.to_string_lossy().into_owned() }
}

pub fn home() -> io::Result<PathBuf> {
    rust_common_filesystem::home_dir().ok_or_else(|| io::Error::other("Home directory unavailable"))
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

// Only static context and the error kind reach the GUI. No file names,
// command arguments, configuration contents or raw OS messages are logged.
fn open_error(context: &str, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{context}: {:?}", error.kind()))
}

fn open_metadata(path: &Path) -> io::Result<std::fs::Metadata> {
    std::fs::metadata(path).map_err(|e| open_error("Selected path unavailable", e))
}

pub fn open(path: &Path) -> io::Result<()> {
    let is_file = open_metadata(path)?.is_file();
    let textual = is_file && path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "txt" | "md" | "rs" | "py" | "toml" | "csv" | "json" | "yaml" | "yml" | "sh" | "c" | "cpp" | "h" | "js" | "css" | "ini" | "log" | "tex" | "bib"));
    let textual = textual || (is_file && text_without_extension(path));
    if textual {
        let editor = crate::config::editor().map_err(|e| open_error("Cannot read editor configuration", e))?;
        if let Some((program, args)) = editor.split_first() {
            return spawn_editor(program, args, path);
        }
    }
    open_system(path)
}

fn spawn_editor(program: &str, args: &[String], path: &Path) -> io::Result<()> {
    if !crate::config::available(program) {
        return Err(io::Error::new(io::ErrorKind::NotFound, "Configured editor not found. Check Set / Editor or use Alt+Enter"));
    }
    let mut command = editor_command(program, args, path)
        .map_err(|e| open_error("Cannot prepare editor or terminal", e))?;
    command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
        .spawn().map_err(|e| open_error("Cannot start editor or terminal", e))?;
    Ok(())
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
    open_metadata(path)?;
    #[cfg(target_os = "linux")]
    { std::process::Command::new("xdg-open").arg(path).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().map_err(|e| open_error("Cannot start xdg-open", e))?; Ok(()) }
    #[cfg(target_os = "windows")]
    { std::process::Command::new("explorer.exe").arg(path).spawn().map_err(|e| open_error("Cannot start Explorer", e))?; Ok(()) }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    { Err(io::Error::other("File opening unsupported")) }
}

pub(crate) fn system_excluded(path: &Path) -> bool {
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
    #[cfg(windows)]
    #[test]
    fn display_path_hides_only_standard_verbatim_prefixes() {
        assert_eq!(display_path(Path::new(r"\\?\C:\Users\BH")), r"C:\Users\BH");
        assert_eq!(display_path(Path::new(r"\\?\UNC\server\share\folder")), r"\\server\share\folder");
        assert_eq!(display_path(Path::new(r"C:\Users\BH")), r"C:\Users\BH");
        let volume = r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\file.txt";
        assert_eq!(display_path(Path::new(volume)), volume);
    }

    #[cfg(not(windows))]
    #[test]
    fn display_path_preserves_unix_label() {
        assert_eq!(display_path(Path::new("/home/u1/Pobrane")), "/home/u1/Pobrane");
    }

    use super::*;
    #[test]
    fn linux_mount_locations() {
        let info = "1 0 8:1 / / rw - ext4 /dev/sda1 rw\n2 1 0:1 / /mnt/my\\040share rw - cifs //server/share rw\n3 1 0:2 / /proc rw - proc proc rw\n4 1 0:3 / /run rw - tmpfs tmpfs rw\n5 1 8:2 / /media/disk rw - ext4 /dev/sdb1 rw\n";
        assert_eq!(mounted_locations(info), ["/media/disk", "/mnt/my share"]);
    }
    #[test]
    fn windows_drive_roots() {
        assert_eq!(drive_roots((1 << 2) | (1 << 3) | (1 << 22) | (1 << 25)),
            ["C:\\", "D:\\", "W:\\", "Z:\\"]);
        assert!(drive_roots(0).is_empty());
        assert!(drive_roots(1 << 26).is_empty());
    }
    #[test]
    fn directory_exclusions_follow_platform_case_policy() {
        let dir = tempfile::tempdir().unwrap();
        for path in ["a/site-packages", "b/SITE-PACKAGES", "c/site-packages-extra", "d/żółć", "e/ŻÓŁĆ"] {
            std::fs::create_dir_all(dir.path().join(path)).unwrap();
            std::fs::write(dir.path().join(path).join("example"), "").unwrap();
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(64);
        scan_with_options(dir.path(), tx, false, false, &["site-packages".into(), "żółć".into()]).unwrap();
        let paths: Vec<_> = rx.into_iter().map(|(path, _)| path.strip_prefix(dir.path()).unwrap().to_path_buf()).collect();
        let has = |path: &str| paths.contains(&PathBuf::from(path));
        assert!(!has("a/site-packages"));
        assert!(!has("d/żółć"));
        assert_eq!(has("b/SITE-PACKAGES"), !cfg!(windows));
        assert_eq!(has("e/ŻÓŁĆ"), !cfg!(windows));
        assert!(has("c/site-packages-extra/example"));
    }

    #[test]
    fn common_scan_preserves_hidden_flags_native_paths_and_credential_boundary() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".hidden")).unwrap();
        std::fs::create_dir_all(dir.path().join(".password-store")).unwrap();
        for path in ["visible", ".hidden-file", ".hidden/normal", ".password-store/entry.gpg"] {
            std::fs::write(dir.path().join(path), "").unwrap();
        }
        let scan = |hidden_files, hidden_directories| {
            let (tx, rx) = std::sync::mpsc::sync_channel(64);
            scan_with_options(dir.path(), tx, hidden_files, hidden_directories, &[]).unwrap();
            rx.into_iter().collect::<Vec<_>>()
        };
        let has = |rows: &[(PathBuf, EntryKind)], path, kind| rows.contains(&(dir.path().join(path), kind));
        let files = scan(true, false);
        assert!(has(&files, ".hidden-file", EntryKind::File));
        assert!(!has(&files, ".hidden", EntryKind::Directory));
        let dirs = scan(false, true);
        assert!(!has(&dirs, ".hidden-file", EntryKind::File));
        assert!(has(&dirs, ".hidden/normal", EntryKind::File));
        let all = scan(true, true);
        assert!(has(&all, "visible", EntryKind::File));
        assert!(!all.iter().any(|(path, _)| path.starts_with(dir.path().join(".password-store"))));
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        drop(rx);
        assert!(scan_with_options(dir.path(), tx, true, true, &[]).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn common_scan_keeps_link_rows_without_following_them() {
        use std::{ffi::OsString, os::unix::{ffi::OsStringExt, fs::symlink}};
        let dir = tempfile::tempdir().unwrap();
        let odd = OsString::from_vec(vec![b'x', 0xff]);
        std::fs::write(dir.path().join(&odd), "").unwrap();
        symlink(dir.path(), dir.path().join("cycle")).unwrap();
        symlink("missing", dir.path().join("broken")).unwrap();
        let (tx, rx) = std::sync::mpsc::sync_channel(64);
        scan_with_options(dir.path(), tx, false, false, &[]).unwrap();
        let rows: Vec<_> = rx.into_iter().collect();
        assert_eq!(rows.len(), 3);
        assert!(rows.contains(&(dir.path().join(&odd), EntryKind::File)));
        assert!(rows.contains(&(dir.path().join("cycle"), EntryKind::Link)));
        assert!(rows.contains(&(dir.path().join("broken"), EntryKind::BrokenLink)));
    }

    #[test]
    fn directory_exclusions_prune_nested_subtrees() {
        let dir = tempfile::tempdir().unwrap();
        for path in ["env/lib/site-packages/numpy.py", "project/site-packages/numpy.py", "project/site-packages-extra/numpy.py", "project/numpy.py", "site-packages"] {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let scan = |exclusions: &[String]| {
            let (tx, rx) = std::sync::mpsc::sync_channel(64);
            scan_with_options(dir.path(), tx, false, false, exclusions).unwrap();
            rx.into_iter().map(|(path, _)| path.strip_prefix(dir.path()).unwrap().to_path_buf()).collect::<Vec<_>>()
        };
        let all = scan(&[]);
        assert!(all.contains(&PathBuf::from("env/lib/site-packages/numpy.py")));
        assert!(all.contains(&PathBuf::from("project/site-packages/numpy.py")));
        let filtered = scan(&["site-packages".into()]);
        assert!(!filtered.contains(&PathBuf::from("env/lib/site-packages")));
        assert!(!filtered.contains(&PathBuf::from("env/lib/site-packages/numpy.py")));
        assert!(!filtered.contains(&PathBuf::from("project/site-packages/numpy.py")));
        assert!(filtered.contains(&PathBuf::from("project/site-packages-extra/numpy.py")));
        assert!(filtered.contains(&PathBuf::from("project/numpy.py")));
        assert!(filtered.contains(&PathBuf::from("site-packages"))); // ordinary file, not directory
    }
    #[test]
    fn terminal_editor_detection() {
        assert!(terminal_editor("/usr/bin/nvim"));
        assert!(terminal_editor("micro"));
        assert!(!terminal_editor("gvim"));
        assert!(!terminal_editor("code"));
    }
    #[test]
    fn opening_reports_missing_path_separately_from_missing_editor() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("missing.txt");
        for error in [open(&missing).unwrap_err(), open_system(&missing).unwrap_err()] {
            assert_eq!(error.kind(), io::ErrorKind::NotFound);
            assert!(error.to_string().starts_with("Selected path unavailable"));
            assert!(!error.to_string().contains("missing.txt"));
        }
        let path = root.path().join("dummy.txt");
        std::fs::write(&path, "dummy").unwrap();
        let missing_editor = root.path().join("no-executable");
        let error = spawn_editor(missing_editor.to_str().unwrap(), &[], &path).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(error.to_string().starts_with("Configured editor not found"));
        assert!(!error.to_string().contains("no-executable"));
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
