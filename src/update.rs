//! On-demand distribution client. HTTP checksums detect corruption, not authorship.
use std::{fs, io, path::{Path, PathBuf}, process::{Command, Stdio}, sync::atomic::{AtomicBool, Ordering}, time::{Duration, Instant}};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const VARIANT: &str = if cfg!(feature = "password-edit") { "password-edit" } else { "readonly" };
const PLATFORM: &str = if cfg!(windows) { "windows-x86_64" } else { "linux-x86_64" };
const MAX_METADATA: u64 = 64 * 1024;
const MAX_PACKAGE: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    base: String,
    package: String,
}

pub struct Prepared {
    pub release: Release,
    stage: tempfile::TempDir,
}

pub enum InstallOutcome {
    Restarting,
    #[cfg(unix)]
    NeedsRestart(String),
}

pub fn result_notice(status: &str, expected: &str, actual: &str) -> (String, bool) {
    if numeric_version(expected).is_err() { return ("Invalid update result.".into(), false); }
    match status {
        "ok" if expected == actual => (format!("Successfully updated to {actual}."), true),
        "hotkey" if expected == actual => (format!("Updated to {actual}; shortcut listener could not be restarted."), false),
        "ok" | "hotkey" => ("Update version mismatch. Reinstall Selio manually.".into(), false),
        "failed" => ("Update failed. Close other Selio windows and retry.".into(), false),
        _ => ("Unknown update result.".into(), false),
    }
}


fn invalid(message: &'static str) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, message) }

fn numeric_version(s: &str) -> io::Result<[u64; 3]> {
    let parts: Vec<_> = s.split('.').collect();
    if parts.len() != 3 || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|c| c.is_ascii_digit()) || (p.len() > 1 && p.starts_with('0'))) {
        return Err(invalid("Expected numeric version x.y.z"));
    }
    let mut result = [0; 3];
    for (number, part) in result.iter_mut().zip(parts) { *number = part.parse().map_err(|_| invalid("Invalid version"))?; }
    Ok(result)
}

fn package_name(platform: &str, variant: &str) -> String {
    format!("selio-{platform}-{variant}.{}", if platform.starts_with("windows") { "zip" } else { "tar.gz" })
}

fn parse_manifest(text: &str, source: &str, installed: &str, platform: &str, variant: &str) -> io::Result<Option<Release>> {
    let doc: toml_edit::DocumentMut = text.parse().map_err(|_| invalid("Invalid release manifest"))?;
    let version = doc.get("version").and_then(|v| v.as_str()).ok_or_else(|| invalid("Missing version"))?;
    let version_number = numeric_version(version)?;
    let directory = format!("v{version}");
    if doc.get("directory").and_then(|v| v.as_str()) != Some(directory.as_str())
        || doc.get("checksums").and_then(|v| v.as_str()) != Some("SHA256SUMS") {
        return Err(invalid("Invalid release directory or checksum filename"));
    }
    let key = format!("{}_{}", platform.split('-').next().unwrap_or(""), variant.replace('-', "_"));
    let package = package_name(platform, variant);
    if doc.get("packages").and_then(|v| v.as_table()).and_then(|v| v.get(key.as_str())).and_then(|v| v.as_str()) != Some(package.as_str()) {
        return Err(invalid("No matching package in release manifest"));
    }
    if version_number <= numeric_version(installed)? { return Ok(None); }
    Ok(Some(Release { version: version.into(), base: format!("{source}/{directory}"), package }))
}

fn checksum(text: &str, package: &str) -> io::Result<String> {
    let mut found = None;
    for line in text.lines() {
        let Some((hash, name)) = line.split_once("  ").or_else(|| line.split_once(" *")) else { continue; };
        if name != package { continue; }
        if found.is_some() || hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(invalid("Invalid or duplicate package checksum"));
        }
        found = Some(hash.to_ascii_lowercase());
    }
    found.ok_or_else(|| invalid("Package checksum missing"))
}

fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)] {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}

fn download(url: &str, target: &Path, max: u64, cancel: &AtomicBool) -> io::Result<()> {
    let mut cmd = command(if cfg!(windows) { "curl.exe" } else { "curl" });
    // Do not load user curlrc, follow redirects or accept non-HTTP protocols.
    // Read into a bounded file even when Content-Length is absent.
    let output = fs::File::create(target)?;
    cmd.args(["-q", "--fail", "--silent", "--globoff", "--proto", "=http,https",
        "--connect-timeout", "8", "--max-time", "90", "--max-filesize", &max.to_string(), "--", url]);
    capture(&mut cmd, &output, max, cancel)
}

fn run(cmd: &mut Command, output: Option<(&fs::File, u64)>, cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) { return Err(io::Error::other("Update cancelled")); }
    if let Some((file, _)) = output { cmd.stdout(Stdio::from(file.try_clone()?)); }
    let mut child = cmd.spawn()?;
    let start = Instant::now();
    loop {
        let result = (|| -> io::Result<Option<()>> {
            if cancel.load(Ordering::Relaxed) { return Err(io::Error::other("Update cancelled")); }
            if start.elapsed() > Duration::from_secs(100) { return Err(io::Error::other("Update command timed out")); }
            if let Some((file, max)) = output {
                if file.metadata()?.len() > max { return Err(invalid("Download or archive exceeds limit")); }
            }
            match child.try_wait()? {
                Some(status) if status.success() => Ok(Some(())),
                Some(status) => {
                    #[cfg(test)]
                    eprintln!("External update command exited with {status}");
                    #[cfg(not(test))]
                    let _ = status;
                    Err(io::Error::other("External update command failed"))
                },
                None => Ok(None),
            }
        })();
        match result {
            Ok(Some(())) => {
                if let Some((file, max)) = output {
                    if file.metadata()?.len() > max { return Err(invalid("Download or archive exceeds limit")); }
                }
                return Ok(());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => { let _ = child.kill(); let _ = child.wait(); return Err(e); }
        }
    }
}

fn capture(cmd: &mut Command, output: &fs::File, max: u64, cancel: &AtomicBool) -> io::Result<()> {
    run(cmd, Some((output,max)), cancel)
}

pub fn check(source: &str, cancel: &AtomicBool) -> io::Result<Option<Release>> {
    if !cfg!(all(target_arch = "x86_64", any(target_os = "linux", windows))) {
        return Err(io::Error::other("Updates support x86-64 Linux and Windows"));
    }
    let source = source.trim_end_matches('/');
    let stage = tempfile::tempdir()?;
    let path = stage.path().join("latest.toml");
    download(&format!("{source}/latest.toml"), &path, MAX_METADATA, cancel)?;
    parse_manifest(&fs::read_to_string(path)?, source, VERSION, PLATFORM, VARIANT)
}

fn installed_path() -> io::Result<PathBuf> {
    let path = if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("LOCALAPPDATA missing"))?)
            .join("Programs").join("Selio").join("selio.exe")
    } else {
        selio::files::home()?.join(".local/bin/selio")
    };
    // Do not replace development builds, external installations or symlinks.
    if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && !m.file_type().is_symlink())
        || fs::canonicalize(&path)? != fs::canonicalize(std::env::current_exe()?)? {
        return Err(io::Error::other("Run the installed Selio to update"));
    }
    Ok(path)
}

#[cfg(windows)]
fn powershell_file(script: &Path) -> Command {
    let mut cmd = command("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]).arg(script);
    cmd
}

fn verify_hash(archive: &Path, expected: &str, cancel: &AtomicBool) -> io::Result<()> {
    #[cfg(not(windows))]
    let mut cmd = {
        let mut cmd = command("sha256sum");
        cmd.arg("--").arg(archive);
        cmd
    };
    #[cfg(windows)]
    let script_dir = tempfile::tempdir()?;
    #[cfg(windows)]
    let mut cmd = {
        // Use the same -File invocation as the archive helper rather than
        // passing a PowerShell command string through native argv quoting.
        let script = script_dir.path().join("sha256.ps1");
        // The PowerShell module search path may differ under Cargo/Just.
        // Use the platform's .NET crypto API directly, without auto-loading
        // Microsoft.PowerShell.Utility or reading the whole archive at once.
        fs::write(&script, br#"$ErrorActionPreference = 'Stop'
$stream = [System.IO.File]::OpenRead($env:SELIO_UPDATE_ARCHIVE)
try {
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        [System.BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '')
    } finally { $sha.Dispose() }
} finally { $stream.Dispose() }
"#)?;
        let mut cmd = powershell_file(&script);
        cmd.env("SELIO_UPDATE_ARCHIVE", archive);
        cmd
    };
    // Report external errors in test logs only, never in the graphical runtime.
    #[cfg(test)]
    cmd.stderr(Stdio::inherit());
    let output = tempfile::NamedTempFile::new()?;
    capture(&mut cmd, output.as_file(), MAX_METADATA, cancel)?;
    let text = fs::read_to_string(output.path())?;
    if !text.split_whitespace().next().is_some_and(|s| s.eq_ignore_ascii_case(expected)) {
        return Err(invalid("Package checksum mismatch"));
    }
    Ok(())
}

#[cfg(not(windows))]
fn extract(archive: &Path, stage: &Path, cancel: &AtomicBool) -> io::Result<()> {
    for (name, limit) in [("RELEASE.txt", MAX_METADATA), ("selio", MAX_PACKAGE)] {
        // Stream only the fixed member to a regular file; never unpack archive paths.
        let output = fs::File::create(stage.join(name))?;
        let mut cmd = command("tar");
        cmd.arg("-xOzf").arg(archive).args(["--", name]);
        capture(&mut cmd, &output, limit, cancel)?;
    }
    Ok(())
}

#[cfg(windows)]
fn extract(archive: &Path, stage: &Path, cancel: &AtomicBool) -> io::Result<()> {
    let script = stage.join("extract-update.ps1");
    fs::write(&script, include_str!("update_extract.ps1"))?;
    run(powershell_file(&script).env("SELIO_UPDATE_ARCHIVE", archive).env("SELIO_UPDATE_STAGE", stage), None, cancel)
}

fn validate_release(text: &str, release: &Release, platform: &str, variant: &str) -> io::Result<()> {
    for (key, expected) in [("version", release.version.as_str()), ("platform", platform), ("variant", variant)] {
        let mut values = text.lines().filter_map(|line| line.split_once('=')).filter(|(k, _)| *k == key).map(|(_, v)| v);
        if values.next() != Some(expected) || values.next().is_some() { return Err(invalid("Package release metadata mismatch")); }
    }
    Ok(())
}

pub fn prepare(release: Release, cancel: &AtomicBool) -> io::Result<Prepared> {
    installed_path()?;
    let stage = tempfile::tempdir()?;
    let list = stage.path().join("SHA256SUMS");
    download(&format!("{}/SHA256SUMS", release.base), &list, MAX_METADATA, cancel)?;
    let expected = checksum(&fs::read_to_string(list)?, &release.package)?;
    let archive = stage.path().join(&release.package);
    download(&format!("{}/{}", release.base, release.package), &archive, MAX_PACKAGE, cancel)?;
    verify_hash(&archive, &expected, cancel)?;
    extract(&archive, stage.path(), cancel)?;
    validate_release(&fs::read_to_string(stage.path().join("RELEASE.txt"))?, &release, PLATFORM, VARIANT)?;
    for name in if cfg!(windows) { &["selio.exe", "selio-launcher.exe"][..] } else { &["selio"][..] } {
        if fs::metadata(stage.path().join(name))?.len() == 0 { return Err(invalid("Empty executable")); }
    }
    Ok(Prepared { release, stage })
}

#[cfg(unix)]
pub fn install(prepared: Prepared) -> io::Result<InstallOutcome> {
    use std::os::unix::fs::PermissionsExt;
    let path = installed_path()?;
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    io::copy(&mut fs::File::open(prepared.stage.path().join("selio"))?, &mut tmp)?;
    tmp.as_file().set_permissions(fs::Permissions::from_mode(0o755))?;
    tmp.as_file().sync_all()?;
    // Recheck the running image before atomically replacing the installed file.
    installed_path()?;
    tmp.persist(&path).map_err(|e| e.error)?;
    let version = prepared.release.version;
    // The restarted executable confirms its own compiled version, not the old process.
    match command(&path)
        .args(["--foreground", "--update-result", "ok", &version]).spawn() {
        Ok(_) => Ok(InstallOutcome::Restarting),
        Err(e) => {
            crate::diagnostic::record("Update restart failed", Some(e.kind()));
            Ok(InstallOutcome::NeedsRestart(version))
        }
    }
}

#[cfg(windows)]
pub fn install(prepared: Prepared) -> io::Result<InstallOutcome> {
    installed_path()?;
    let script = prepared.stage.path().join("install-update.ps1");
    fs::write(&script, include_str!("update_install.ps1"))?;
    let version = prepared.release.version;
    let stage = prepared.stage.keep();
    // The local helper waits for this picker to exit, then replaces both EXEs.
    let result = powershell_file(&script)
        .env("SELIO_UPDATE_STAGE", &stage)
        .env("SELIO_UPDATE_PID", std::process::id().to_string())
        .env("SELIO_UPDATE_VERSION", version).spawn();
    match result {
        Ok(_) => Ok(InstallOutcome::Restarting),
        Err(e) => { let _ = fs::remove_dir_all(stage); Err(e) }
    }
}

#[cfg(not(any(unix, windows)))]
pub fn install(_: Prepared) -> io::Result<InstallOutcome> { Err(io::Error::other("Unsupported update platform")) }

#[cfg(test)]
mod tests {
    use super::*;
    fn manifest(version: &str) -> String {
        format!("version = \"{version}\"\ndirectory = \"v{version}\"\nchecksums = \"SHA256SUMS\"\n[packages]\nlinux_readonly = \"selio-linux-x86_64-readonly.tar.gz\"\nwindows_password_edit = \"selio-windows-x86_64-password-edit.zip\"\n")
    }
    #[test]
    fn result_requires_running_expected_version() {
        assert_eq!(result_notice("ok", "0.3.1", "0.3.1"), ("Successfully updated to 0.3.1.".into(), true));
        assert!(!result_notice("ok", "0.3.1", "0.3.0").1);
        assert!(!result_notice("failed", "0.3.1", "0.3.0").1);
        assert!(!result_notice("hotkey", "0.3.1", "0.3.1").1);
        assert!(!result_notice("ok", "not-a-version", "not-a-version").1);
    }
    #[test]
    fn version_and_variant() {
        let source = "http://software.lan/selio";
        let linux = |s: &str| parse_manifest(s, source, "0.2.0", "linux-x86_64", "readonly");
        let release = linux(&manifest("0.10.0")).unwrap().unwrap();
        assert_eq!(release.base, format!("{source}/v0.10.0"));
        assert_eq!(release.package, "selio-linux-x86_64-readonly.tar.gz");
        assert!(linux(&manifest("0.2.0")).unwrap().is_none());
        assert!(linux(&manifest("0.1.9")).unwrap().is_none());
        assert!(linux(&manifest("0.03.0")).is_err());
        assert!(linux(&manifest("0.3.0").replace("v0.3.0", "../other")).is_err());
        assert!(linux(&manifest("0.3.0").replace("selio-linux-x86_64-readonly.tar.gz", "../other.tar.gz")).is_err());
        assert!(parse_manifest(&manifest("0.3.0"), source, "0.2.0", "linux-x86_64", "password-edit").is_err());
        assert!(linux(&manifest("0.3.0").replace("SHA256SUMS", "../SHA256SUMS")).is_err());
        let release = parse_manifest(&manifest("0.3.0"), source, "0.2.0", "windows-x86_64", "password-edit").unwrap().unwrap();
        assert_eq!(release.package, "selio-windows-x86_64-password-edit.zip");
    }
    #[test]
    fn checksum_requires_exact_unique_name() {
        let hash = "A".repeat(64);
        let line = format!("{hash}  selio.zip");
        assert_eq!(checksum(&line, "selio.zip").unwrap(), hash.to_lowercase());
        assert!(checksum(&format!("{line}\n{line}"), "selio.zip").is_err());
        assert!(checksum(&line, "other.zip").is_err());
        assert!(checksum("bad  selio.zip", "selio.zip").is_err());
    }
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn real_checksum_verification() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("package with spaces ż");
        let cancel = AtomicBool::new(false);
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        fs::write(&file, b"abc").unwrap();
        verify_hash(&file, expected, &cancel).unwrap();
        fs::write(&file, b"abcd").unwrap();
        let error = verify_hash(&file, expected, &cancel).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(error.to_string(), "Package checksum mismatch");
    }
    #[test]
    fn cancellation_before_launch() {
        let cancel = AtomicBool::new(true);
        let mut cmd = command("selio-nonexistent-command");
        assert_eq!(run(&mut cmd, None, &cancel).unwrap_err().to_string(), "Update cancelled");
    }
    #[test]
    fn release_metadata_matches() {
        let r = parse_manifest(&manifest("0.3.0"), "http://software.lan/selio", "0.2.0", "linux-x86_64", "readonly").unwrap().unwrap();
        let text = "version=0.3.0\nplatform=linux-x86_64\nvariant=readonly\n";
        assert!(validate_release(text, &r, "linux-x86_64", "readonly").is_ok());
        assert!(validate_release(text, &r, "linux-x86_64", "password-edit").is_err());
        assert!(validate_release(&text.replace("0.3.0", "0.4.0"), &r, "linux-x86_64", "readonly").is_err());
    }
}
