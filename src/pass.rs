//! Access to Pass and Gopass stores.
use std::{fs, io, path::{Path, PathBuf}, process::Command};

#[cfg(feature = "password-edit")]
mod edit;
#[cfg(feature = "password-edit")]
pub use edit::commit_error_message;
#[cfg(feature = "password-edit")]
pub fn valid_field_component(name: &str) -> bool {
    !name.is_empty() && name.trim() == name && !name.starts_with('.')
        && !name.ends_with('.') && !name.chars().any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
}

pub fn store_path() -> io::Result<PathBuf> {
    if let Some(path) = std::env::var_os("PASSWORD_STORE_DIR") {
        return Ok(path.into());
    }
    crate::files::home().map(|home| home.join(".password-store"))
}

/// Enumerate identifiers without decrypting files or following symlinks.
pub fn entries(root: &Path) -> io::Result<Vec<String>> {
    entries_until(root, &|| false)
}

fn check_cancel(cancel: &impl Fn() -> bool) -> io::Result<()> {
    if cancel() { Err(io::Error::new(io::ErrorKind::Interrupted, "Cancelled")) } else { Ok(()) }
}

fn entries_until(root: &Path, cancel: &impl Fn() -> bool) -> io::Result<Vec<String>> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>, cancel: &impl Fn() -> bool) -> io::Result<()> {
        check_cancel(cancel)?;
        for entry in fs::read_dir(dir)? {
            check_cancel(cancel)?;
            let entry = entry?;
            let kind = entry.file_type()?;
            let Ok(name) = entry.file_name().into_string() else { continue; };
            if name.starts_with('.') || name.contains('\n') || name.contains('\r') { continue; }
            if kind.is_dir() {
                walk(&entry.path(), &format!("{prefix}{name}/"), out, cancel)?;
            } else if kind.is_file() {
                if let Some(stem) = name.strip_suffix(".gpg") {
                    if !stem.is_empty() { out.push(format!("{prefix}{stem}")); }
                }
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(root, "", &mut out, cancel)?;
    check_cancel(cancel)?;
    out.sort_by(|a, b| crate::natural_cmp(a, b));
    Ok(out)
}

// Validate only the selected entry, without scanning the entire store.
fn validate_entry(root: &Path, identifier: &str) -> io::Result<()> {
    if entry_exists(root, identifier)? { Ok(()) }
    else { Err(io::Error::new(io::ErrorKind::NotFound, "Unknown entry")) }
}

fn entry_exists(root: &Path, identifier: &str) -> io::Result<bool> {
    let mut parts = identifier.split('/').peekable();
    let mut path = root.to_path_buf();
    while let Some(part) = parts.next() {
        if part.is_empty() || part.starts_with('.') || part.contains(['\n', '\r']) || (cfg!(windows) && part.contains(['\\', ':'])) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid entry"));
        }
        let last = parts.peek().is_none();
        path.push(if last { format!("{part}.gpg") } else { part.to_owned() });
        let kind = match fs::symlink_metadata(&path) {
            Ok(meta) => meta.file_type(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        };
        if (last && !kind.is_file()) || (!last && !kind.is_dir()) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "Unknown entry"));
        }
    }
    Ok(true)
}

#[derive(Clone, Debug)]
pub enum Manager { Pass(PathBuf), Gopass }
// Request local-only operation. Also deny transports in any native Git
// child; this environment variable is not a sandbox for non-native backends.
fn local_gopass_command() -> Command {
    let mut cmd=Command::new("gopass");
    cmd.arg("--nosync").env("CHECKPOINT_DISABLE","1").env("GIT_ALLOW_PROTOCOL","");
    cmd
}
#[cfg(feature="password-edit")]
pub const MANUAL_SYNC_REQUIRED: &str = "Disable Gopass Automatic sync and Automatic push in Settings / Manager first";

#[cfg(feature="password-edit")]
fn disable_native_auto_sync(mut setting:impl FnMut(&str,Option<bool>)->io::Result<bool>)->io::Result<()> {
    // Disable upload first. Attempt both even if one fails; never report
    // success until the native read-back confirms both are disabled.
    let mut disable=|key: &str|->io::Result<()> {
        if matches!(setting(key,None),Ok(false)) {return Ok(());}
        if !setting(key,Some(false))? {Ok(())}
        else {Err(io::Error::other("Gopass automatic transfer remains enabled"))}
    };
    let push=disable("core.autopush");
    let sync=disable("core.autosync");
    push?;
    sync
}

impl Manager {
    pub fn selected() -> io::Result<Self> {
        let setting = crate::config::password_manager()?;
        let available = crate::config::available;
        match setting.as_str() {
            "auto" if available("gopass") => Ok(Self::Gopass),
            "auto" | "pass" if available("pass") => Ok(Self::Pass(match crate::config::password_pass_store()? { Some(path) => path, None => store_path()? })),
            "gopass" if available("gopass") => Ok(Self::Gopass),
            _ => Err(io::Error::other(format!("Password manager unavailable: {setting}"))),
        }
    }
    pub fn name(&self) -> &'static str {
        match self { Self::Pass(_) => "pass", Self::Gopass => "gopass" }
    }
    pub fn setting_label() -> io::Result<String> {
        let setting = crate::config::password_manager()?;
        Ok(if setting == "auto" {
            format!("auto ({})", Self::selected().map(|manager| manager.name()).unwrap_or("unavailable"))
        } else { setting })
    }
    /// Select an existing root through the actual provider. Never create,
    /// initialize, clone or move a password store here.
    pub fn set_existing_store(&self, root: &Path) -> io::Result<()> {
        if !root.is_absolute() || !root.is_dir() || !root.join(".git").exists() {
            return Err(io::Error::other("Choose an existing password Git repository"));
        }
        match self {
            Self::Pass(_) => crate::config::save_password_pass_store(Some(root)),
            Self::Gopass => {
                let mut cmd = local_gopass_command();
                cmd.args(["config","mounts.path"]).arg(root);
                let started = std::time::Instant::now();
                capture(cmd,&||started.elapsed() >= std::time::Duration::from_secs(8))?;
                if self.repository_root()?.canonicalize()? != root.canonicalize()? {
                    return Err(io::Error::other("Gopass did not select the requested folder; check its configuration"));
                }
                Ok(())
            }
        }
    }

    /// Full variant only: apply the safe native defaults once per Selio
    /// configuration (also after installing Gopass later). No Git transfer.
    pub fn initialize_password_defaults(&self) -> io::Result<()> {
        #[cfg(feature="password-edit")]
        if matches!(self,Self::Gopass) {
            crate::config::initialize_gopass_defaults(|| {
                self.repository_root()?; // never initialize an absent store
                disable_native_auto_sync(|key,value|self.gopass_bool(key,value))?;
                Ok(())
            })?;
        }
        Ok(())
    }

    /// Native Gopass preferences. No implicit sync when inspecting or saving.
    pub fn gopass_bool(&self, key:&str, value:Option<bool>) -> io::Result<bool> {
        if !matches!(self,Self::Gopass) || !matches!(key,"core.autosync"|"core.autopush") {
            return Err(io::Error::other("Unsupported provider setting"));
        }
        let query=|value:Option<bool>| {
            let mut cmd=local_gopass_command();
            cmd.args(["config",key]);
            if let Some(v)=value {cmd.arg(if v {"true"}else{"false"});}
            let start=std::time::Instant::now();
            capture(cmd,&||start.elapsed()>=std::time::Duration::from_secs(8))
        };
        if let Some(v)=value {query(Some(v))?;}
        let output=query(None)?;
        let text=output.trim();
        let raw=text.split_once('=').map(|(_,v)|v.trim()).unwrap_or(text);
        let result=raw.parse::<bool>().map_err(|_|io::Error::other("Provider setting not supported or unreadable"))?;
        if value.is_some_and(|expected|expected!=result) {return Err(io::Error::other("Provider did not save setting"));}
        Ok(result)
    }

    /// Return only a version token, not arbitrary command output.
    pub fn version(&self) -> Option<String> {
        let mut cmd = if matches!(self,Self::Gopass) {local_gopass_command()}else{Command::new(self.name())};
        cmd.arg("--version");
        let started = std::time::Instant::now();
        let output = capture(cmd, &|| started.elapsed() >= std::time::Duration::from_secs(3)).ok()?;
        output.split_whitespace().find_map(|token| {
            let token = token.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.');
            let number = token.strip_prefix('v').unwrap_or(token);
            let parts: Vec<_> = number.split('.').collect();
            (parts.len() >= 2 && parts.len() <= 4 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))).then(|| number.to_owned())
        })
    }

    /// Discover the exact active provider's root without listing or decrypting
    /// any additional secrets. A Git service must not guess from another store.
    pub fn repository_root(&self) -> io::Result<PathBuf> {
        let root = self.store_root()?;
        if !root.is_dir() || !root.join(".git").exists() {
            return Err(io::Error::other("Password store is not a Git repository"));
        }
        Ok(root)
    }

    fn store_root(&self) -> io::Result<PathBuf> {
        let root = match self {
            Self::Pass(root) => {
                if root.is_absolute() { root.clone() } else { std::env::current_dir()?.join(root) }
            }
            Self::Gopass => {
                let mut cmd = local_gopass_command();
                cmd.args(["config", "mounts.path"]);
                let started = std::time::Instant::now();
                let value = capture(cmd, &|| started.elapsed() >= std::time::Duration::from_secs(5))?;
                gopass_root_from_config(&value, &crate::files::home()?)?
            }
        };
        // Preserve the normal OS path for external Git (not the Windows
        // canonical extended-length prefix). The Git worker validates it.
        Ok(root)
    }
    pub fn entries(&self) -> io::Result<Vec<String>> {
        self.entries_until(&|| false)
    }
    pub fn entries_until(&self, cancel: &impl Fn() -> bool) -> io::Result<Vec<String>> {
        check_cancel(cancel)?;
        match self {
            Self::Pass(root) => entries_until(root, cancel),
            Self::Gopass => {
                let mut command = local_gopass_command();
                command.args(["list", "--flat"]);
                let text = capture(command, cancel)?;
                let mut names: Vec<_> = text.lines().filter(|s| valid_identifier(s)).map(str::to_owned).collect();
                names.sort_by(|a,b| crate::natural_cmp(a,b));
                names.dedup();
                Ok(names)
            }
        }
    }
    pub fn start_copy(&self, identifier: &str) -> io::Result<std::process::Child> {
        if !valid_identifier(identifier) { return Err(io::Error::other("Invalid entry")); }
        let mut command = Command::new(std::env::current_exe()?);
        command.args(["--password-copy", self.name(), identifier]);
        if let Self::Pass(root) = self { command.env("PASSWORD_STORE_DIR", root); }
        #[cfg(unix)]
        { use std::os::unix::process::CommandExt; command.process_group(0); }
        #[cfg(windows)]
        { use std::os::windows::process::CommandExt; command.creation_flags(0x08000000); }
        command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn()
    }
    pub fn copy(&self, identifier: &str) -> io::Result<()> {
        if self.start_copy(identifier)?.wait()?.success() { Ok(()) } else { Err(io::Error::other("Password copy failed")) }
    }
    pub fn decrypt_and_copy(&self, identifier: &str) -> io::Result<()> {
        if !valid_identifier(identifier) { return Err(io::Error::other("Invalid entry")); }
        let mut command = match self {
            Self::Pass(root) => {
                validate_entry(root, identifier)?;
                let mut cmd = Command::new("pass");
                cmd.env("PASSWORD_STORE_DIR", root).args(["show", "--", identifier]);
                cmd
            }
            Self::Gopass => {
                let mut cmd = local_gopass_command();
                // An entry may disappear during a background pull. Never
                // copy a fuzzy match for a deleted or renamed identifier.
                cmd.args(["show", "-o", "--nofuzzysearch", "--", identifier]);
                cmd
            }
        };
        #[cfg(windows)]
        { use std::os::windows::process::CommandExt; command.creation_flags(0x08000000); }
        let output = command.stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output()?;
        if !output.status.success() { return Err(io::Error::other("Password decryption failed")); }
        let text = std::str::from_utf8(&output.stdout).map_err(|_| io::Error::other("Invalid secret encoding"))?;
        let secret = text.lines().next().filter(|s| !s.is_empty()).ok_or_else(|| io::Error::other("Empty secret"))?;
        crate::clipboard::copy(secret, true)
    }

}
fn gopass_root_from_config(output: &str, home: &Path) -> io::Result<PathBuf> {
    let line = output.trim_end_matches(['\r','\n']);
    // Accept only a single path (or its known config-key prefix). Do not
    // expand shell variables, execute command text, or guess default paths.
    let value = line.strip_prefix("mounts.path = ").unwrap_or(line);
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(io::Error::other("Invalid Gopass store path"));
    }
    let path = if let Some(relative) = value.strip_prefix("~/") {
        home.join(relative)
    } else if cfg!(windows) && value.starts_with("~\\") {
        home.join(&value[2..])
    } else if value == "~" {
        home.to_owned()
    } else {
        PathBuf::from(value)
    };
    if !path.is_absolute() { return Err(io::Error::other("Gopass did not return an absolute store path")); }
    Ok(path)
}

fn capture(mut command: Command, cancel: &impl Fn() -> bool) -> io::Result<String> {
    command
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped());
    #[cfg(unix)]
    { use std::os::unix::process::CommandExt; command.process_group(0); }
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; command.creation_flags(0x08000000); }
    let mut child = command.spawn()?;
    let mut stdout = child.stdout.take().expect("piped stdout");
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut text = String::new();
        stdout.read_to_string(&mut text)?;
        Ok::<_, io::Error>(text)
    });
    let status = loop {
        if cancel() {
            stop_child(&mut child);
            let _ = reader.join();
            return Err(io::Error::new(io::ErrorKind::Interrupted, "Cancelled"));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(25)),
            Err(error) => { stop_child(&mut child); let _ = reader.join(); return Err(error); }
        }
    };
    let text = reader.join().map_err(|_| io::Error::other("Password reader stopped"))??;
    if !status.success() { return Err(io::Error::other("Password command failed")); }
    check_cancel(cancel)?;
    Ok(text)
}

pub fn stop_child(child: &mut std::process::Child) {
    if !matches!(child.try_wait(), Ok(Some(_))) {
        #[cfg(unix)]
        unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL); }
        let _ = child.kill();
        let _ = child.wait();
    }
}
fn valid_identifier(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('-') && !name.chars().any(char::is_control)
        && name.split('/').all(|p| !p.is_empty() && p != "." && p != "..")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gopass_root_config_parsing() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let expected = home.join("password store");
        assert_eq!(gopass_root_from_config("~/password store\n", home).unwrap(), expected);
        assert_eq!(gopass_root_from_config(&format!("mounts.path = {}\r\n", expected.display()), home).unwrap(), expected);
        assert_eq!(gopass_root_from_config(&format!("{}\n", expected.display()), home).unwrap(), expected);
        for invalid in ["", "relative/path", "one\ntwo", "$HOME/.password-store", "mounts.path = "] {
            assert!(gopass_root_from_config(invalid,home).is_err());
        }
    }

    #[test]
    fn pass_root_discovery_requires_git_marker() {
        let dir = tempfile::tempdir().unwrap();
        let manager = Manager::Pass(dir.path().to_owned());
        assert!(manager.repository_root().is_err());
        fs::create_dir(dir.path().join(".git")).unwrap();
        assert_eq!(manager.repository_root().unwrap(), dir.path());
    }

    #[test]
    fn cancelled_listing() {
        let root = tempfile::tempdir().unwrap();
        let manager = Manager::Pass(root.path().to_owned());
        assert_eq!(manager.entries_until(&|| true).unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert!(manager.entries().unwrap().is_empty());
    }
    #[test]
    fn list_without_decryption() {
        let root = std::env::temp_dir().join(format!("selio-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("shop")).unwrap();
        fs::create_dir(root.join(".git")).unwrap();
        for name in ["shop/password.gpg", "shop/user.gpg", ".git/hidden.gpg", "README"] {
            fs::write(root.join(name), b"not a real secret").unwrap();
        }
        assert!(validate_entry(&root, "shop/password").is_ok());
        assert!(validate_entry(&root, "shop/missing").is_err());
        assert!(validate_entry(&root, "../outside").is_err());
        assert!(validate_entry(&root, "/shop/password").is_err());
        assert!(validate_entry(&root, ".git/hidden").is_err());
        let result = entries(&root);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(result.unwrap(), ["shop/password", "shop/user"]);
    }
}

#[cfg(all(test,feature="password-edit"))]
#[test]
fn native_defaults_disable_both_gopass_settings_and_fail_closed() {
    let mut writes=Vec::new();
    disable_native_auto_sync(|key,value| {
        if let Some(flag)=value {writes.push((key.to_owned(),flag));Ok(flag)} else {Ok(true)}
    }).unwrap();
    assert_eq!(writes,vec![("core.autopush".to_owned(),false),("core.autosync".to_owned(),false)]);
    assert!(disable_native_auto_sync(|_,_|Ok(true)).is_err());
    disable_native_auto_sync(|_,value| {assert!(value.is_none());Ok(false)}).unwrap();
}
