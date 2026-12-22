//! Read-only access to the standard Pass store.
use std::{fs, io, path::{Path, PathBuf}, process::Command};

pub fn store_path() -> io::Result<PathBuf> {
    if let Some(path) = std::env::var_os("PASSWORD_STORE_DIR") {
        return Ok(path.into());
    }
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".password-store"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))
}

/// Enumerate identifiers without decrypting files or following symlinks.
pub fn entries(root: &Path) -> io::Result<Vec<String>> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let name = entry.file_name().into_string().map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Non-UTF-8 entry name"))?;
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

/// Delegate clipboard handling to Pass; never capture decrypted output.
pub fn copy(root: &Path, identifier: &str) -> io::Result<()> {
    if !entries(root)?.iter().any(|entry| entry == identifier) {
        return Err(io::Error::new(io::ErrorKind::NotFound, "Unknown entry"));
    }
    let status = Command::new("pass").env("PASSWORD_STORE_DIR", root)
        .args(["show", "-c", "--", identifier]).status()?;
    if status.success() { Ok(()) } else { Err(io::Error::other("Pass copy failed")) }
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
        let result = entries(&root);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(result.unwrap(), ["shop/password", "shop/user"]);
    }
}
