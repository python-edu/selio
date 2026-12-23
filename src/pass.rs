//! Read-only access to Pass and Gopass stores.
use std::{fs, io, path::{Path, PathBuf}, process::Command};

pub fn store_path() -> io::Result<PathBuf> {
    if let Some(path) = std::env::var_os("PASSWORD_STORE_DIR") {
        return Ok(path.into());
    }
    crate::files::home().map(|home| home.join(".password-store"))
}

/// Enumerate identifiers without decrypting files or following symlinks.
pub fn entries(root: &Path) -> io::Result<Vec<String>> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let Ok(name) = entry.file_name().into_string() else { continue; };
            if name.starts_with('.') || name.contains('\n') || name.contains('\r') { continue; }
            if kind.is_dir() {
                walk(&entry.path(), &format!("{prefix}{name}/"), out)?;
            } else if kind.is_file() {
                if let Some(stem) = name.strip_suffix(".gpg") {
                    if !stem.is_empty() { out.push(format!("{prefix}{stem}")); }
                }
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(root, "", &mut out)?;
    out.sort_by(|a, b| crate::natural_cmp(a, b));
    Ok(out)
}

// Validate only the selected entry, without scanning the entire store.
fn validate_entry(root: &Path, identifier: &str) -> io::Result<()> {
    let mut parts = identifier.split('/').peekable();
    let mut path = root.to_path_buf();
    while let Some(part) = parts.next() {
        if part.is_empty() || part.starts_with('.') || part.contains(['\n', '\r']) || (cfg!(windows) && part.contains(['\\', ':'])) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid entry"));
        }
        let last = parts.peek().is_none();
        path.push(if last { format!("{part}.gpg") } else { part.to_owned() });
        let kind = fs::symlink_metadata(&path)?.file_type();
        if (last && !kind.is_file()) || (!last && !kind.is_dir()) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "Unknown entry"));
        }
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub enum Manager { Pass(PathBuf), Gopass }
impl Manager {
    pub fn selected() -> io::Result<Self> {
        let setting = crate::config::password_manager()?;
        let available = crate::config::available;
        match setting.as_str() {
            "auto" if available("gopass") => Ok(Self::Gopass),
            "auto" | "pass" if available("pass") => Ok(Self::Pass(store_path()?)),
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
    pub fn entries(&self) -> io::Result<Vec<String>> {
        match self {
            Self::Pass(root) => entries(root),
            Self::Gopass => {
                let output = Command::new("gopass").args(["list", "--flat"]).output()?;
                if !output.status.success() { return Err(io::Error::other("Gopass list failed")); }
                let text = String::from_utf8(output.stdout).map_err(io::Error::other)?;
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
                let mut cmd = Command::new("gopass");
                cmd.args(["show", "-o", "--", identifier]);
                cmd
            }
        };
        let output = command.stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output()?;
        if !output.status.success() { return Err(io::Error::other("Password decryption failed")); }
        let text = std::str::from_utf8(&output.stdout).map_err(|_| io::Error::other("Invalid secret encoding"))?;
        let secret = text.lines().next().filter(|s| !s.is_empty()).ok_or_else(|| io::Error::other("Empty secret"))?;
        crate::clipboard::copy(secret, true)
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
