//! Operations on a single independent field. Never invoke a text editor.
use super::{entry_exists, valid_identifier, validate_entry, Manager};
use std::{io::{self, Write}, path::{Path,PathBuf}, time::{Duration,Instant}};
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

// A provider may save ciphertext and stage it even when its commit fails.
// Check before the write, then verify the result under the GUI store lock.
const IDENTITY_ERROR:&str="Configure Git user name and email before editing";
const DIRTY_ERROR:&str="Finish existing local changes before editing";
const PRECHECK_ERROR:&str="Cannot verify local Git repository before editing";
const COMMIT_ERROR:&str="Change may be saved; local commit not verified. Check Repository";

pub fn commit_error_message(error:&io::Error)->Option<&'static str> {
    [IDENTITY_ERROR,DIRTY_ERROR,PRECHECK_ERROR,COMMIT_ERROR].into_iter()
        .find(|message|error.to_string()==*message)
}

struct GitEdit {
    root:PathBuf, branch:String, head:Option<String>, paths:Vec<String>, hooks:tempfile::TempDir,
}
impl GitEdit {
    fn git(&self,args:&[&str])->io::Result<String> {
        let mut cmd=Command::new("git");
        cmd.arg("-C").arg(&self.root).arg("--literal-pathspecs")
            .arg("-c").arg(format!("core.hooksPath={}",self.hooks.path().display()))
            .args(["-c","core.fsmonitor=false","-c","maintenance.auto=false"])
            .args(args).env("GIT_ALLOW_PROTOCOL","").env("GIT_NO_LAZY_FETCH","1")
            .env("GIT_TERMINAL_PROMPT","0").env_remove("GIT_ASKPASS").env_remove("SSH_ASKPASS");
        for name in ["GIT_DIR","GIT_WORK_TREE","GIT_INDEX_FILE","GIT_COMMON_DIR"] {cmd.env_remove(name);}
        let start=Instant::now();
        super::capture(cmd,&||start.elapsed()>=Duration::from_secs(15))
    }
    fn value(&self,args:&[&str])->io::Result<String> {
        let value=self.git(args)?.trim_end_matches(['\r','\n']).to_owned();
        if value.is_empty() || value.chars().any(char::is_control) {return Err(io::Error::other(PRECHECK_ERROR));}
        Ok(value)
    }
    fn status(&self)->io::Result<String> {
        self.git(&["status","--porcelain=v1","-z","--untracked-files=all","--no-renames","--ignore-submodules=none"])
    }
    fn head(&self)->io::Result<Option<String>> {
        // An unborn named branch has no HEAD but can receive its first commit.
        if let Ok(value)=self.value(&["rev-parse","--verify","HEAD"]) {
            if matches!(value.len(),40|64) && value.bytes().all(|b|b.is_ascii_hexdigit()) {return Ok(Some(value));}
            return Err(io::Error::other(PRECHECK_ERROR));
        }
        let branch=self.value(&["symbolic-ref","HEAD"])?;
        if self.git(&["for-each-ref","--format=%(refname)",&branch])?.is_empty() {Ok(None)}
        else {Err(io::Error::other(PRECHECK_ERROR))}
    }
    fn idle(&self)->io::Result<bool> {
        let dir=self.value(&["rev-parse","--absolute-git-dir"])?;
        Ok(!["MERGE_HEAD","CHERRY_PICK_HEAD","REVERT_HEAD","rebase-merge","rebase-apply","sequencer","BISECT_LOG"]
            .iter().any(|name|Path::new(&dir).join(name).exists()))
    }
    fn begin(root:PathBuf,id:&str)->io::Result<Option<Self>> {
        // Plain non-Git stores retain normal provider behavior.
        match std::fs::symlink_metadata(root.join(".git")) {
            Ok(_)=>{},
            Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(None),
            Err(_)=>return Err(io::Error::other(PRECHECK_ERROR)),
        }
        let checked=(||->io::Result<Self>{
            if id.contains('\\') || id.split('/').any(|p|p.eq_ignore_ascii_case(".git")) {
                return Err(io::Error::other(PRECHECK_ERROR));
            }
            let mut edit=Self{root,branch:String::new(),head:None,
                paths:vec![format!("{id}.gpg"),format!("{id}.age")],hooks:tempfile::tempdir()?};
            let top=edit.value(&["rev-parse","--show-toplevel"])?;
            if Path::new(&top).canonicalize()?!=edit.root.canonicalize()? {return Err(io::Error::other(PRECHECK_ERROR));}
            edit.branch=edit.value(&["symbolic-ref","HEAD"])?;
            edit.head=edit.head()?;
            if !edit.idle()? || !edit.status()?.is_empty(){return Err(io::Error::other(DIRTY_ERROR));}
            for var in ["GIT_AUTHOR_IDENT","GIT_COMMITTER_IDENT"] {
                if edit.value(&["var",var]).is_err(){return Err(io::Error::other(IDENTITY_ERROR));}
            }
            Ok(edit)
        })();
        checked.map(Some).map_err(|e|io::Error::other(commit_error_message(&e).unwrap_or(PRECHECK_ERROR)))
    }

    fn pending_path(&self,status:&str)->io::Result<Option<String>> {
        if status.is_empty(){return Ok(None);}
        let mut records=status.split_terminator('\0');
        let record=records.next().ok_or_else(||io::Error::other(COMMIT_ERROR))?;
        let path=record.get(3..).ok_or_else(||io::Error::other(COMMIT_ERROR))?;
        if records.next().is_some() || !self.paths.iter().any(|p|p==path) {
            return Err(io::Error::other(COMMIT_ERROR));
        }
        // Never stage a symlink, including one introduced by a provider.
        let mut current=self.root.clone();
        for part in path.split('/') {
            current.push(part);
            match std::fs::symlink_metadata(&current) {
                Ok(metadata) if metadata.file_type().is_symlink()=>return Err(io::Error::other(COMMIT_ERROR)),
                Ok(_)=>{},
                Err(e) if e.kind()==io::ErrorKind::NotFound=>break,
                Err(e)=>return Err(e),
            }
        }
        Ok(Some(path.to_owned()))
    }
    fn verified(&self)->io::Result<bool> {
        if self.value(&["symbolic-ref","HEAD"])?!=self.branch || !self.idle()? || !self.status()?.is_empty(){return Ok(false);}
        let Some(head)=self.head()? else {return Ok(false);};
        if self.head.as_ref()==Some(&head){return Ok(false);}
        let changed=if let Some(previous)=&self.head {
            // A provider must not replace the original branch history.
            self.git(&["merge-base","--is-ancestor",previous,&head])?;
            self.git(&["diff","--name-only","-z","--no-renames","--no-ext-diff","--no-textconv",previous,&head,"--"])?
        }else{
            self.git(&["diff-tree","--root","--no-commit-id","-r","--name-only","-z","--no-renames",&head])?
        };
        let mut paths=changed.split_terminator('\0');
        Ok(paths.next().is_some_and(|path|self.paths.iter().any(|p|p==path)) && paths.next().is_none())
    }
    fn finish(&self,message:&str)->io::Result<()> {
        let result=(||->io::Result<()> {
            if self.verified()? {return Ok(());}
            if self.value(&["symbolic-ref","HEAD"])?!=self.branch || self.head()?!=self.head || !self.idle()? {
                return Err(io::Error::other(COMMIT_ERROR));
            }
            let path=self.pending_path(&self.status()?)?.ok_or_else(||io::Error::other(COMMIT_ERROR))?;
            // Only the exact encrypted entry, never the entire index or store.
            self.git(&["add","-A","--",&path])?;
            if self.pending_path(&self.status()?)?.as_deref()!=Some(path.as_str()) || self.head()?!=self.head
                || self.value(&["symbolic-ref","HEAD"])?!=self.branch || !self.idle()? {
                return Err(io::Error::other(COMMIT_ERROR));
            }
            self.git(&["commit","--only","-m",message,"--",&path])?;
            if !self.verified()? {return Err(io::Error::other(COMMIT_ERROR));}
            Ok(())
        })();
        result.map_err(|_|io::Error::other(COMMIT_ERROR))
    }
}

impl Manager {
    fn field_command(&self) -> Command {
        let mut cmd = if matches!(self,Self::Gopass) {super::local_gopass_command()}else{Command::new(self.name())};
        if let Self::Pass(root) = self { cmd.env("PASSWORD_STORE_DIR", root).env("GIT_ALLOW_PROTOCOL",""); }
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
        let mut guard=None;
        let entries=self.delete_entry_with(id, |mut cmd| {
            guard=GitEdit::begin(self.store_root()?,id)?;
            let ok=cmd.status()?.success();
            // The caller verifies the exact entry is absent. If the provider
            // reports an error after removal, verify/commit only in a Git store.
            if ok || guard.is_some() {Ok(())} else {Err(io::Error::other("Entry deletion failed"))}
        })?;
        if let Some(edit)=guard {edit.finish(&format!("Delete {id}"))?;}
        Ok(entries)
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

        if original==Some(value) {return Ok(());}
        let guard=GitEdit::begin(self.store_root()?,id)?;
        let mut child = self.insert_command(id, original.is_some()).spawn()?;
        let result = child.stdin.take().ok_or_else(|| io::Error::other("Missing pipe"))
            .and_then(|mut pipe| pipe.write_all(value.as_bytes()));
        let status = child.wait()?;
        result?;
        if !status.success() {
            // A native commit may fail after encryption. Recover only if the
            // saved value independently matches the user's requested value.
            if guard.is_none() || !self.read_field(id,&||false).is_ok_and(|saved|saved==value) {
                return Err(io::Error::other("Field insert failed"));
            }
        }
        if let Some(edit)=guard {
            edit.finish(&format!("{} {id}",if original.is_some() {"Update"}else{"Add"}))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_git(root:&Path,args:&[&str])->String {
        let out=Command::new("git").arg("-C").arg(root).args(args).output().unwrap();
        assert!(out.status.success(),"fixture Git command failed");
        String::from_utf8(out.stdout).unwrap()
    }
    fn fixture()->tempfile::TempDir {
        let dir=tempfile::tempdir().unwrap();
        let root=dir.path();
        fixture_git(root,&["init","-b","main"]);
        fixture_git(root,&["config","user.name","Test"]);
        fixture_git(root,&["config","user.email","test@example.invalid"]);
        fixture_git(root,&["config","commit.gpgsign","false"]);
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        dir
    }
    const ID:&str="a/b/password";
    const FILE:&str="a/b/password.gpg";

    #[test]
    fn local_commit_fallback_for_first_add_staged_update_and_delete() {
        let dir=fixture(); let root=dir.path();
        let guard=||GitEdit::begin(root.to_owned(),ID).unwrap().unwrap();
        let first=guard();
        std::fs::write(root.join(FILE),b"dummy ciphertext").unwrap();
        first.finish("Add entry").unwrap();
        let update=guard();
        std::fs::write(root.join(FILE),b"updated ciphertext").unwrap();
        fixture_git(root,&["add","--",FILE]);
        update.finish("Update entry").unwrap();
        let delete=guard();
        std::fs::remove_file(root.join(FILE)).unwrap();
        delete.finish("Delete entry").unwrap();
        assert_eq!(fixture_git(root,&["rev-list","--count","HEAD"]).trim(),"3");
        assert!(fixture_git(root,&["status","--short"]).is_empty());
        assert_eq!(fixture_git(root,&["log","-1","--format=%ce"]).trim(),"test@example.invalid");
    }

    #[test]
    fn native_commit_is_not_duplicated() {
        let dir=fixture(); let root=dir.path();
        fixture_git(root,&["commit","--allow-empty","-m","base"]);
        let edit=GitEdit::begin(root.to_owned(),ID).unwrap().unwrap();
        std::fs::write(root.join(FILE),b"dummy").unwrap();
        fixture_git(root,&["add","--",FILE]);
        fixture_git(root,&["commit","-m","Native provider"]);
        let head=fixture_git(root,&["rev-parse","HEAD"]);
        edit.finish("Must not create a second commit").unwrap();
        assert_eq!(fixture_git(root,&["rev-parse","HEAD"]),head);
    }

    #[test]
    fn identity_and_unrelated_pending_changes_require_attention() {
        let dir=fixture(); let root=dir.path();
        fixture_git(root,&["commit","--allow-empty","-m","base"]);
        fixture_git(root,&["config","user.name",""]);
        fixture_git(root,&["config","user.useConfigOnly","true"]);
        assert!(GitEdit::begin(root.to_owned(),ID).is_err());
        fixture_git(root,&["config","user.name","Test"]);
        let edit=GitEdit::begin(root.to_owned(),ID).unwrap().unwrap();
        std::fs::write(root.join(FILE),b"dummy").unwrap();
        std::fs::write(root.join("other.gpg"),b"unrelated").unwrap();
        assert!(edit.finish("Must not commit").is_err());
        assert_eq!(fixture_git(root,&["rev-list","--count","HEAD"]).trim(),"1");
        assert!(GitEdit::begin(root.to_owned(),ID).is_err());
    }

    #[test]
    fn non_git_store_needs_no_commit() {
        let dir=tempfile::tempdir().unwrap();
        assert!(GitEdit::begin(dir.path().to_owned(),ID).unwrap().is_none());
    }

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
