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

impl Manager {
    fn field_command(&self) -> Command {
        let mut cmd = Command::new(self.name());
        if let Self::Pass(root) = self { cmd.env("PASSWORD_STORE_DIR", root); }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        cmd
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
        assert_eq!(args(Manager::Gopass.insert_command(id, true)), ["insert", "-f", "--", id]);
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
