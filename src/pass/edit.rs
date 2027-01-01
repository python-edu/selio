//! Operations on a single independent field. Never invoke a text editor.
use super::{entry_exists, valid_identifier, validate_entry, Manager};
use std::io::{self, Write};
use std::process::{Command, Stdio};

fn validate(id: &str) -> io::Result<()> {
    if !valid_identifier(id) || id.split('/').count() != 3
        || !id.split('/').all(super::valid_field_component)
    {
        return Err(io::Error::other("Invalid field path"));
    }
    Ok(())
}

fn check_value(id: &str, value: &str) -> io::Result<()> {
    if value.is_empty() || value.contains('\0')
        || (!id.ends_with("/notes") && value.contains(['\r', '\n']))
    {
        return Err(io::Error::other("Invalid field value"));
    }
    Ok(())
}

fn decode(id: &str, mut text: String) -> io::Result<String> {
    // A single record terminator is not part of a single-line field.
    if !id.ends_with("/notes") && text.ends_with('\n') {
        text.pop();
        if text.ends_with('\r') { text.pop(); }
    }
    check_value(id, &text)?;
    Ok(text)
}

fn manual_flags_disabled(sync: Option<bool>, push: Option<bool>) -> bool {
    sync==Some(false) && push==Some(false)
}

impl Manager {
    fn field_command(&self) -> Command {
        let mut cmd = if matches!(self,Self::Gopass) {super::local_gopass_command()}else{Command::new(self.name())};
        if let Self::Pass(root) = self { cmd.env("PASSWORD_STORE_DIR", root); }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        cmd
    }

    // Fail closed on unknown provider settings: --nosync alone must not be
    // assumed to override every version's post-commit automatic push.
    fn require_manual_sync(&self) -> io::Result<()> {
        if matches!(self, Self::Gopass) &&
            !manual_flags_disabled(self.gopass_bool("core.autosync",None).ok(),
                                   self.gopass_bool("core.autopush",None).ok()) {
            return Err(io::Error::other(super::MANUAL_SYNC_REQUIRED));
        }
        Ok(())
    }

    fn delete_command(&self, id: &str) -> Command {
        let mut cmd = self.field_command();
        // Force bypasses the backend prompt only after Selio's own confirmation.
        // Never request recursive removal, and pass exactly one identifier.
        cmd.args(["rm", "-f", "--", id]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        cmd
    }

    fn delete_entry_with(&self, id: &str, run: impl FnOnce(Command) -> io::Result<()>) -> io::Result<Vec<String>> {
        // Deletion also supports legacy paths. Reject ambiguous paths, not just
        // directory traversal. Gopass accepts patterns in some commands.
        if !valid_identifier(id) || id.contains('\\')
            || (matches!(self, Self::Gopass) && id.contains(['*', '?', '[', ']']))
            || (cfg!(windows) && id.split('/').any(|p| p.ends_with(['.', ' ']) || p.contains([':', '*', '?', '"', '<', '>', '|'])))
        {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid entry"));
        }
        match self {
            Self::Pass(root) => validate_entry(root, id)?,
            Self::Gopass if !self.entries()?.iter().any(|name| name == id) => {
                return Err(io::Error::new(io::ErrorKind::NotFound, "Unknown entry"));
            }
            Self::Gopass => {}
        }
        run(self.delete_command(id))?;
        let entries = self.entries()?;
        // Some Pass failures can still result in a zero exit status.
        if entries.iter().any(|name| name == id) {
            return Err(io::Error::other("Entry still exists"));
        }
        Ok(entries)
    }

    /// Remove one exact existing entry, then return a fresh list without decrypting.
    pub fn delete_entry(&self, id: &str) -> io::Result<Vec<String>> {
        self.require_manual_sync()?;
        self.delete_entry_with(id, |mut cmd| {
            if cmd.status()?.success() { Ok(()) } else { Err(io::Error::other("Entry deletion failed")) }
        })
    }

    pub fn read_field(&self, id: &str, cancel: &impl Fn() -> bool) -> io::Result<String> {
        validate(id)?;
        let mut cmd = self.field_command();
        cmd.arg("show");
        match self {
            Self::Pass(root) => validate_entry(root, id)?,
            Self::Gopass => {
                cmd.args(["--noparsing", "--unsafe", "--nofuzzysearch"]);
            }
        }
        cmd.args(["--", id]);
        decode(id, super::capture(cmd, cancel)?)
    }

    fn insert_command(&self, id: &str, overwrite: bool) -> Command {
        let mut cmd = self.field_command();
        cmd.arg("insert");
        // Only Pass uses -m for stdin. Gopass uses it to launch $EDITOR.
        if matches!(self, Self::Pass(_)) { cmd.arg("-m"); }
        if overwrite { cmd.arg("-f"); }
        cmd.args(["--", id]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        cmd
    }

    /// Supply the original only after the user confirms an overwrite.
    pub fn save_field(&self, id: &str, value: &str, original: Option<&str>) -> io::Result<()> {
        validate(id)?;
        check_value(id, value)?;
        self.require_manual_sync()?;
        let conflict = match original {
            Some(old) => self.read_field(id, &|| false)? != old,
            None => match self {
                Self::Pass(root) => entry_exists(root, id)?,
                Self::Gopass => self.entries()?.iter().any(|name| name.eq_ignore_ascii_case(id)),
            },
        };
        if conflict { return Err(io::Error::new(io::ErrorKind::AlreadyExists, "Field changed")); }

        let mut child = self.insert_command(id, original.is_some()).spawn()?;
        let result = child.stdin.take().ok_or_else(|| io::Error::other("Missing pipe"))
            .and_then(|mut pipe| pipe.write_all(value.as_bytes()));
        let status = child.wait()?;
        result?;
        if !status.success() { return Err(io::Error::other("Field insert failed")); }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gopass_writes_require_both_auto_flags_disabled() {
        for sync in [None,Some(true),Some(false)] {
            for push in [None,Some(true),Some(false)] {
                assert_eq!(manual_flags_disabled(sync,push),sync==Some(false)&&push==Some(false));
            }
        }
    }

    #[test]
    fn delete_arguments_are_exact_and_nonrecursive() {
        let id = "legacy/żółć with space";
        for manager in [Manager::Pass("test-store".into()), Manager::Gopass] {
            let cmd = manager.delete_command(id);
            let args = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>();
            if matches!(manager, Manager::Gopass) {
                assert_eq!(args, ["--nosync", "rm", "-f", "--", id]);
                assert!(cmd.get_envs().any(|(key,value)|key=="GIT_ALLOW_PROTOCOL" && value.is_some_and(|v|v.is_empty())));
            } else {assert_eq!(args, ["rm", "-f", "--", id]);}
        }
    }

    #[test]
    fn delete_requires_exact_file_and_checks_result() {
        let dir = tempfile::tempdir().unwrap();
        let manager = Manager::Pass(dir.path().into());
        let target = dir.path().join("old/one.gpg");
        std::fs::create_dir_all(dir.path().join("old/one")).unwrap();
        std::fs::write(&target, b"dummy").unwrap();
        std::fs::write(dir.path().join("old/one/keep.gpg"), b"dummy").unwrap();
        std::fs::write(dir.path().join("old/other.gpg"), b"dummy").unwrap();
        for id in ["old", "old/missing", "../one", "-old/one", "old/one/", "old\\one"] {
            assert!(manager.delete_entry_with(id, |_| panic!("must not run")).is_err());
        }
        for id in ["old/*", "old/one?", "old/[one]", "old/../one", "old\\one"] {
            assert!(Manager::Gopass.delete_entry_with(id, |_| panic!("must not run")).is_err());
        }
        assert!(manager.delete_entry_with("old/one", |_| Ok(())).is_err());
        assert!(target.exists());
        let entries = manager.delete_entry_with("old/one", |_| std::fs::remove_file(&target)).unwrap();
        assert_eq!(entries, ["old/one/keep", "old/other"]);
        assert!(!target.exists());
        assert!(manager.delete_entry_with("old/one", |_| panic!("must not run")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn delete_refuses_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        std::fs::write(other.path().join("secret.gpg"), b"dummy").unwrap();
        std::os::unix::fs::symlink(other.path(), dir.path().join("outside")).unwrap();
        std::os::unix::fs::symlink(other.path().join("secret.gpg"), dir.path().join("alias.gpg")).unwrap();
        let manager = Manager::Pass(dir.path().into());
        for id in ["outside/secret", "alias"] {
            assert!(manager.delete_entry_with(id, |_| panic!("must not run")).is_err());
        }
        assert!(other.path().join("secret.gpg").exists());
    }

    #[test]
    fn exact_values() {
        let id = "a/b/password";
        assert_eq!(decode(id, "  ć🦀e\u{301}  \r\n".into()).unwrap(), "  ć🦀e\u{301}  ");
        assert_eq!(decode("a/b/notes", "a\nb\n".into()).unwrap(), "a\nb\n");
        assert!(decode(id, "a\nb\n".into()).is_err());
        for v in ["", "a\0b", "a\nb", "a\r"] { assert!(check_value(id, v).is_err()); }
    }

    #[test]
    fn insert_arguments() {
        let id = "a/b/password";
        let pass = Manager::Pass("test-store".into());
        let args = |cmd: Command| cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(args(pass.insert_command(id, false)), ["insert", "-m", "--", id]);
        assert_eq!(args(Manager::Gopass.insert_command(id, true)), ["--nosync", "insert", "-f", "--", id]);
    }

    #[test]
    fn unsafe_or_stale_creation_never_runs_pass() {
        let dir = tempfile::tempdir().unwrap();
        let manager = Manager::Pass(dir.path().into());
        for id in ["../b/c", "a/b", "a/b/.git", "a/b/c/d", "a/b/c:d", "-a/b/c", "a/b/c\\d"] {
            assert!(manager.save_field(id, "x", None).is_err());
        }
        assert!(manager.save_field("a/b/c", "", None).is_err());
        assert!(!dir.path().join("a").exists());
        std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
        std::fs::write(dir.path().join("a/b/c.gpg"), []).unwrap();
        assert_eq!(manager.save_field("a/b/c", "x", None).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    }
}
