//! Password repository audit, safe downloads and explicit uploads. Never decrypt.
use super::{Page, Picker};
use std::{io::{self, Read, Seek, SeekFrom}, path::{Path, PathBuf}, process::{Command, Stdio}, thread::{self, JoinHandle}, time::{Duration, Instant, SystemTime}};

const TIMEOUT: Duration = Duration::from_secs(15);
const MANUAL_TIMEOUT: Duration = Duration::from_secs(120);
const AUTH_REJECTED: &str = "SSH authentication rejected (check agent and key access)";
const AUTH_REQUIRED: &str = "SSH authentication needed — choose Check now or Pull";
const AUTH_FAILED: &str = "SSH authentication failed or was cancelled";



#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) enum AuditAction { Overview, Details, Check }
impl AuditAction {
    pub(super) fn label(self) -> &'static str {
        match self { Self::Overview => "Overview", Self::Details => "Details", Self::Check => "Check now" }
    }
}
pub(super) fn audit_buttons(font: &super::render::ScaledFont) -> Vec<(AuditAction,std::ops::Range<usize>)> {
    let px = |n: f32| (n*font.scale).round() as usize;
    let mut x = px(20.0);
    [AuditAction::Overview,AuditAction::Details,AuditAction::Check].into_iter().map(|action| {
        let start = x;
        let width = super::render::text_width(font,action.label())+px(20.0);
        x += width+px(8.0);
        (action,start..start+width)
    }).collect()
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Setting { Manager, Folder, GopassSync, GopassPush }
impl Setting {
    pub(super) fn label(self) -> &'static str { match self {
        Self::Manager=>"Password manager",Self::Folder=>"Store folder",Self::GopassSync=>"Automatic sync",Self::GopassPush=>"Automatic push",
    } }
    fn instruction(self) -> &'static str { match self {
        Self::Manager=>"Choose an installed manager (auto detects one)",
        Self::Folder=>"Enter existing folder (saves provider setting; auto for Pass)",
        Self::GopassSync=>"Change Gopass automatic synchronization (also outside Selio)",
        Self::GopassPush=>"Change Gopass automatic upload (also outside Selio)",
    } }
}
#[derive(Clone,Copy,PartialEq,Eq,Default)]
pub(super) enum SettingsGroup { #[default] Selio, Manager }
impl SettingsGroup {
    pub(super) const ALL:[Self;2]=[Self::Selio,Self::Manager];
    pub(super) fn label(self)->&'static str { match self {Self::Selio=>"Selio",Self::Manager=>"Manager"} }
}
pub(super) fn settings_tab_positions(font:&super::render::ScaledFont)->Vec<(SettingsGroup,usize,usize)> {
    let px=|n:f32|(n*font.scale).round() as usize;
    let mut x=px(20.0);
    SettingsGroup::ALL.into_iter().map(|tab| {let width=super::render::text_width_at(font,tab.label(),16.0);let start=x;x+=width+px(20.0);(tab,start,width)}).collect()
}
const AUTO_CHECK: &str = "Automatic pull";
pub(super) struct Return {
    page: Page, query: String, entries: Vec<String>, selected: usize,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) previous: Option<Return>,
    root: Option<PathBuf>,
    job: Option<JoinHandle<Audit>>,
    job_force: bool,
    job_pull: bool,
    job_pull_confirmed: bool,
    pull_confirmation: Option<PullPlan>,
    pull_notice: Option<(String,bool)>,
    job_push: bool,
    push_confirmation: Option<PushPlan>,
    discovery_pull: bool,
    manual_pull_queued: bool,
    manual_lifetime: Option<tempfile::NamedTempFile>,
    prompt_center: Option<(i32,i32)>,
    manual_queued: bool,
    manager: Option<selio::pass::Manager>,
    entry_count: Option<usize>,
    audit: Option<Audit>,
    pub(super) details: bool,
    pub(super) scroll: usize,
    discovery: Option<JoinHandle<io::Result<PathBuf>>>,
    discovery_check: bool,
    discovery_force: bool,
    initialized: bool,
    local_refresh_pending: bool,
    checked: Option<SystemTime>,
    attempted: Option<SystemTime>,
    successful: Option<SystemTime>,
    auto_check: Option<(bool,u64)>,
    pub(super) edit: Option<Setting>,
    pub(super) settings_group:SettingsGroup,
    setting_job: Option<JoinHandle<io::Result<()>>>,
    setting_reload: bool,
}

fn failure(text: &str) -> io::Error { io::Error::other(text) }

// Use an anonymous temporary file to bound memory and avoid pipe deadlocks.
// No Git stdout/stderr is logged or shown unfiltered.
fn git(root: &Path, args: &[&str]) -> io::Result<String> {
    git_run(root,args,None,None)
}
// Only retain a validated hostname and IP address, never the SSH user or URL.
fn direct_endpoint(host: &str, ip: &str) -> Option<String> {
    let ip=ip.parse::<std::net::IpAddr>().ok()?;
    if host.is_empty() || host.starts_with('-') || !host.bytes().all(|b|b.is_ascii_alphanumeric()||b".-_:".contains(&b)) {return None;}
    Some(format!("{host} ({ip})"))
}
fn cached_endpoint(value: &str) -> Option<String> {
    let (host,ip)=value.split_once(" (")?;
    direct_endpoint(host,ip.strip_suffix(')')?)
}

#[derive(Default)]
struct SshTrace { endpoint: Option<String>, reason: Option<&'static str> }
fn ssh_trace(stderr: &str) -> SshTrace {
    let lower=stderr.to_ascii_lowercase();
    let reason = if lower.contains("permission denied") || lower.contains("no supported authentication methods available") {Some(AUTH_REJECTED)}
        else if lower.contains("host key verification failed") || lower.contains("remote host identification has changed") {Some("SSH host key verification failed")}
        else if lower.contains("could not resolve hostname") || lower.contains("name or service not known") {Some("Cannot resolve server hostname")}
        else if lower.contains("connection refused") {Some("Server refused SSH connection")}
        else if lower.contains("timed out") {Some("SSH connection timed out")}
        else if lower.contains("no route to host") || lower.contains("network is unreachable") {Some("Server network unreachable")}
        else if lower.contains("repository not found") || lower.contains("does not appear to be a git repository") {Some("Remote repository unavailable")}
        else if lower.contains("transport") && lower.contains("not allowed") {Some("Remote transport is not supported (SSH required)")}
        else {None};
    // Only display a validated direct SSH endpoint, never raw SSH debug output.
    let endpoint = if lower.contains("proxy command") || lower.contains("proxycommand") || lower.contains("proxyjump") {None} else {
        stderr.lines().find_map(|line| {
            let tail=line.split_once("Connecting to ")?.1;
            let (host,tail)=tail.split_once(" [")?;
            let (ip,_)=tail.split_once(']')?;
            direct_endpoint(host,ip)
        })
    };
    SshTrace {endpoint,reason}
}
// Preserve the configured OpenSSH executable (including Windows' native
// ssh-agent). Git normally chooses GIT_SSH_COMMAND, core.sshCommand, GIT_SSH,
// then ssh. Keep Selio's policy options separate from user shell syntax.
const SSH_CONFIG_ERROR:&str="Unsupported SSH command — configure an OpenSSH executable; put options in SSH config";
fn ssh_executable(value:&str, shell_command:bool)->Option<String> {
    let value=value.trim();
    if value.is_empty() || value.chars().any(char::is_control) {return None;}
    // An executable-only path is supported, including quoted paths containing
    // spaces. Do not execute shell fragments, wrappers or custom arguments:
    // they could bypass the explicit/manual authentication policy.
    let parsed=if shell_command {
        let parts=shlex::split(value)?;
        if parts.len()!=1 {return None;}
        parts.into_iter().next()?
    } else {value.to_owned()};
    let name=parsed.rsplit(['/', '\\']).next()?;
    if !name.eq_ignore_ascii_case("ssh") && !name.eq_ignore_ascii_case("ssh.exe") {return None;}
    // Git for Windows interprets GIT_SSH_COMMAND using its POSIX shell.
    // Forward slashes also work for the native Windows executable.
    #[cfg(windows)]
    let parsed=parsed.replace('\\',"/");
    Some(parsed)
}
fn configured_ssh(root:&Path)->io::Result<String> {
    let (value,shell_command)=if let Some(value)=std::env::var_os("GIT_SSH_COMMAND") {
        (value.into_string().map_err(|_|failure(SSH_CONFIG_ERROR))?,true)
    } else if let Ok(value)=git(root,&["config","--get","core.sshCommand"]) {
        (single_value(value).ok_or_else(||failure(SSH_CONFIG_ERROR))?,true)
    } else if let Some(value)=std::env::var_os("GIT_SSH") {
        (value.into_string().map_err(|_|failure(SSH_CONFIG_ERROR))?,false)
    } else {("ssh".into(),false)};
    ssh_executable(&value,shell_command).ok_or_else(||failure(SSH_CONFIG_ERROR))
}
// Authentication mode is selected only by an explicit Repository action.
fn ssh_command(executable:&str, verbose: bool, manual: bool) -> io::Result<String> {
    let executable=shlex::try_quote(executable).map_err(|_|failure(SSH_CONFIG_ERROR))?;
    Ok(format!("{executable}{} -o BatchMode={} -o StrictHostKeyChecking=yes -o ConnectTimeout=5 -o ServerAliveInterval=5 -o ServerAliveCountMax=1 -o NumberOfPasswordPrompts=1",
        if verbose {" -v"}else{""},if manual {"no"}else{"yes"}))
}
fn git_run(root: &Path, args: &[&str], mut trace: Option<&mut SshTrace>, prompt: Option<&Path>) -> io::Result<String> {
    let mut output = tempfile::tempfile()?;
    let mut stderr = tempfile::tempfile()?;
    let verbose = trace.is_some();
    // Only network operations resolve configured SSH. Local git config reads
    // must not recurse, or add another Git process to every local audit call.
    let executable=if verbose {
        match configured_ssh(root) {
            Ok(executable)=>executable,
            Err(error)=>{
                if let Some(trace)=trace.as_deref_mut(){trace.reason=Some(SSH_CONFIG_ERROR);}
                return Err(error);
            }
        }
    } else {"ssh".into()};
    let hooks=tempfile::tempdir()?;
    let hooks_config=format!("core.hooksPath={}",hooks.path().display());
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(root).args(["-c", "core.fsmonitor=false", "-c", &hooks_config, "-c", "maintenance.auto=false", "-c", "protocol.allow=never", "-c", "protocol.ssh.allow=always"])
        .args(args).env("GIT_OPTIONAL_LOCKS", "0").env("GIT_TERMINAL_PROMPT","0")
        // Local and scheduled checks cannot launch an askpass dialog.
        .env("GIT_SSH_COMMAND",ssh_command(&executable,verbose,prompt.is_some())?)
        .env_remove("GIT_ASKPASS").env_remove("SSH_ASKPASS").env_remove("SELIO_ASKPASS_GUARD").env_remove("SELIO_ASKPASS_DEADLINE").env_remove("SSH_ASKPASS_PROMPT")
        .env("SSH_ASKPASS_REQUIRE","never")
        .env("GIT_SSH_VARIANT", "ssh").env("GIT_ALLOW_PROTOCOL", "ssh").env("GIT_NO_LAZY_FETCH","1")
        .env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE").env_remove("GIT_COMMON_DIR")
        .stdin(Stdio::null()).stderr(Stdio::from(stderr.try_clone()?)).stdout(Stdio::from(output.try_clone()?));
    let timeout=if let Some(guard)=prompt {
        if !guard.is_file() {return Err(failure("Manual check cancelled"));}
        let deadline=SystemTime::now().checked_add(MANUAL_TIMEOUT).and_then(|t|t.duration_since(std::time::UNIX_EPOCH).ok())
            .ok_or_else(||failure("Cannot set authentication deadline"))?.as_secs();
        cmd.env("SSH_ASKPASS",std::env::current_exe()?)
            .env("SSH_ASKPASS_REQUIRE","force").env("SELIO_ASKPASS_GUARD",guard)
            .env("SELIO_ASKPASS_DEADLINE",deadline.to_string());
        MANUAL_TIMEOUT
    } else {TIMEOUT};
    #[cfg(unix)]
    { use std::os::unix::process::CommandExt; cmd.process_group(0); }
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; cmd.creation_flags(0x08000000); }
    let mut child = cmd.spawn().map_err(|_| failure("Git is unavailable"))?;
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() < timeout && prompt.map_or(true,Path::is_file) => thread::sleep(Duration::from_millis(40)),
            _ => { selio::pass::stop_child(&mut child); break None; }
        }
    };
    if let Some(trace)=trace {
        let mut bytes=Vec::new();
        if stderr.seek(SeekFrom::Start(0)).is_ok() {let _=stderr.take(262144).read_to_end(&mut bytes);}
        *trace=ssh_trace(&String::from_utf8_lossy(&bytes));
        if trace.reason.is_none() {
            trace.reason=match status.as_ref() {
                None=>Some("Server check timed out or stopped"),
                Some(code) if code.code()==Some(2)=>Some("Configured branch was not found on server"),
                Some(code) if !code.success()=>Some("SSH/Git check failed (reason not identified)"),
                _=>None,
            };
        }
    }
    if !status.is_some_and(|s|s.success()) {return Err(failure("Git check failed or timed out"));}
    output.seek(SeekFrom::Start(0))?;
    let mut text = String::new();
    output.take(1_048_577).read_to_string(&mut text)?;
    if text.len() > 1_048_576 { return Err(failure("Git output is too large")); }
    Ok(text)
}

fn oid(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
fn remote_oid<'a>(output: &'a str, reference: &str) -> io::Result<&'a str> {
    let mut matches = output.lines().filter_map(|line| line.split_once('\t'))
        .filter(|(hash, name)| *name == reference && oid(hash));
    let (hash, _) = matches.next().ok_or_else(|| failure("Server branch not found"))?;
    if matches.next().is_some() { return Err(failure("Ambiguous server branch")); }
    Ok(hash)
}

fn exact_root(root: &Path) -> io::Result<()> {
    if !root.is_absolute() || !root.join(".git").exists() { return Err(failure("Choose the exact folder containing .git")); }
    let top = git(root,&["rev-parse","--show-toplevel"])?;
    if Path::new(top.trim_end_matches(['\r','\n'])).canonicalize()? != root.canonicalize()? {
        return Err(failure("Choose the exact repository folder"));
    }
    Ok(())
}

#[derive(Default)]
struct Audit {
    version: Option<String>,
    auto_sync:Option<bool>,
    auto_push:Option<bool>,
    branch: Option<String>,
    remote: Option<String>,
    server_host: Option<String>,
    remote_url: Option<String>,
    push_url: Option<String>,
    target_key: Option<String>,
    push_notice: Option<(String,bool)>,
    pull_notice: Option<(String,bool)>,
    pull_plan: Option<PullPlan>,
    upload_changes: Option<UploadChanges>,
    pull_warning: Option<String>,
    pulled: bool,
    refreshed_entries: Option<Vec<String>>,
    endpoint: Option<String>,
    attempted: bool,
    cached: bool,
    historical_counts: bool,
    cache_error: bool,
    attempt_time: Option<SystemTime>,
    success_time: Option<SystemTime>,
    local_author: Option<String>,
    local_email: Option<String>,
    remote_branch: Option<String>,
    local: Option<String>,
    server: Option<String>,
    pending: Option<usize>,
    counts: Option<(u64,u64)>,
    author: Option<String>,
    email: Option<String>,
    last_commit_date: Option<SystemTime>,
    last_author: Option<String>,
    error: Option<String>,
}

fn commit_time(value:&str)->Option<SystemTime> {
    let seconds=value.parse::<i64>().ok()?;
    if seconds>=0 {std::time::UNIX_EPOCH.checked_add(Duration::from_secs(seconds as u64))}
    else {std::time::UNIX_EPOCH.checked_sub(Duration::from_secs(seconds.unsigned_abs()))}
}

impl Audit {
    fn commit_rows(&self)->Vec<(&'static str,String)> {
        let name=|v:&Option<String>|v.clone().unwrap_or_else(||"Not available".into());
        let date=|v:Option<SystemTime>|v.map(super::download_date::timestamp_seconds).unwrap_or_else(||"Not available".into());
        vec![
            ("Last commit author",name(&self.last_author)),
            ("Last commit date",date(self.last_commit_date)),
        ]
    }
}

fn gopass_setting_label(value:Option<bool>)->String {
    match value {
        Some(true)=>"Enabled (Gopass)",
        Some(false)=>"Disabled (Gopass)",
        None=>"Not verified (Gopass)",
    }.into()
}

fn single_value(value: String) -> Option<String> {
    let value = value.trim_end_matches(['\r','\n']);
    if value.is_empty() || value.chars().any(char::is_control) || value.len() > 4096 { None }
    else { Some(value.to_owned()) }
}

// Show only the host/SSH alias, never a URL, user info or repository path.
fn ssh_host(url: &str) -> Option<String> {
    let authority = if let Some(rest) = url.strip_prefix("ssh://") {
        rest.split('/').next()?
    } else {
        if url.contains("://") { return None; }
        url.split_once(':')?.0
    };
    let host_port = authority.rsplit('@').next()?;
    let host = if let Some(rest) = host_port.strip_prefix('[') { rest.split_once(']')?.0 }
        else { host_port.split(':').next()? };
    (!host.is_empty() && !host.starts_with('-') && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_:".contains(&b)))
        .then(|| host.to_owned())
}

fn local_value(root: &Path, args: &[&str]) -> Option<String> {
    git(root, args).ok().and_then(single_value)
}

impl Audit {
    fn comparison(&self) -> &'static str {
        match (&self.local,&self.server,self.counts) {
            (Some(local),Some(server),_) if local == server => "Commits match",
            (_,Some(_),Some((a,b))) if a > 0 && b > 0 => "Both sides have changes",
            (_,Some(_),Some((a,0))) if a > 0 => "Local changes to upload",
            (_,Some(_),Some((0,b))) if b > 0 => "Server changes to download",
            (_,Some(_),_) => "Local and server commits differ",
            _ => "Unknown — server not checked successfully",
        }
    }
}

// One local snapshot (not a history). The key changes when store or upstream changes.
#[derive(Default)]
struct RemoteSnapshot {
    daily_date: Option<String>,
    // Last attempt is independent from the last successful comparison.
    attempt: Option<SystemTime>, check_error: Option<String>, auth_required: bool,
    success: Option<SystemTime>, server: Option<String>, endpoint: Option<String>,
    local: Option<String>, counts: Option<(u64,u64)>, pull_warning: Option<String>,
}
impl RemoteSnapshot {
    fn begin_attempt(&mut self, now:SystemTime, daily_date:Option<String>) {
        if let Some(date)=daily_date {self.daily_date=Some(date);}
        self.attempt=Some(now);
        self.auth_required=false;
        self.check_error=Some("Download/check interrupted".into());
        // Retain last successful remote commit, counts, endpoint and warning.
    }
    fn finish_success(&mut self, now:SystemTime, local:String, server:String, counts:(u64,u64), endpoint:Option<String>, warning:Option<String>) {
        self.success=Some(now);
        self.local=Some(local);
        self.server=Some(server);
        self.counts=Some(counts);
        self.endpoint=endpoint;
        self.pull_warning=warning;
        self.check_error=None;
        self.auth_required=false;
    }
    fn finish_failure(&mut self, reason:String, auth_required:bool) {
        self.check_error=Some(reason);
        self.auth_required=auth_required;
    }
}
fn snapshot_key(root: &Path, url: &str, reference: &str) -> String {
    use std::hash::{Hash,Hasher};
    let mut h=std::collections::hash_map::DefaultHasher::new();
    root.canonicalize().unwrap_or_else(|_|root.to_owned()).hash(&mut h);
    url.hash(&mut h); reference.hash(&mut h);
    format!("{:016x}",h.finish())
}
fn snapshot_path() -> io::Result<PathBuf> {
    Ok(selio::config::path()?.with_file_name("password-check.toml"))
}
fn parse_snapshot(text: &str, key: &str) -> RemoteSnapshot {
    let Ok(doc)=text.parse::<toml_edit::DocumentMut>() else {return RemoteSnapshot::default();};
    if doc.get("key").and_then(|v|v.as_str())!=Some(key) {return RemoteSnapshot::default();}
    let time=|k:&str|doc.get(k).and_then(|v|v.as_integer()).and_then(|n|u64::try_from(n).ok())
        .and_then(|n|std::time::UNIX_EPOCH.checked_add(Duration::from_secs(n)))
        .filter(|t|*t<=SystemTime::now());
    let attempt=time("attempt");
    let success=time("success").filter(|s|attempt.is_some_and(|a|*s<=a));
    let server=doc.get("server").and_then(|v|v.as_str()).filter(|v|oid(v)).map(str::to_owned);
    // Schema 1 stored only the most recent attempt; schema 2 retains the
    // last successful comparison even when a newer attempt failed.
    let current_schema=doc.get("schema").and_then(|v|v.as_integer())==Some(2);
    let server=if success.is_some() && (current_schema || success==attempt) {server}else{None};
    let endpoint=server.as_ref().and_then(|_|doc.get("endpoint").and_then(|v|v.as_str()).and_then(cached_endpoint));
    let auth_required=attempt.is_some() && doc.get("auth_required").and_then(|v|v.as_bool())==Some(true);
    let local=server.as_ref().and_then(|_|doc.get("local").and_then(|v|v.as_str()).filter(|v|oid(v)).map(str::to_owned));
    let count=|key:&str|doc.get(key).and_then(|v|v.as_integer()).and_then(|v|u64::try_from(v).ok());
    let counts=local.as_ref().and_then(|_|Some((count("commits_to_upload")?,count("commits_to_download")?)));
    let daily_date=doc.get("daily_date").and_then(|v|v.as_str()).filter(|v|v.len()==10 && v.bytes().all(|b|b.is_ascii_digit()||b==b'-')).map(str::to_owned);
    let pull_warning=doc.get("pull_warning").and_then(|v|v.as_str()).and_then(|v|single_value(v.to_owned()));
    let check_error=doc.get("check_error").and_then(|v|v.as_str()).and_then(|v|single_value(v.to_owned()));
    RemoteSnapshot {daily_date,pull_warning,check_error,attempt,success,server,endpoint,auth_required,local,counts}
}
fn read_snapshot(key:&str) -> RemoteSnapshot {
    snapshot_path().ok().and_then(|p|std::fs::read_to_string(p).ok()).map(|s|parse_snapshot(&s,key)).unwrap_or_default()
}
fn snapshot_text(key:&str,s:&RemoteSnapshot)->String {
    let mut doc=toml_edit::DocumentMut::new();
    doc["key"]=toml_edit::value(key);
    doc["schema"]=toml_edit::value(2_i64);
    if let Some(date)=&s.daily_date {doc["daily_date"]=toml_edit::value(date.as_str());}
    if let Some(warning)=&s.pull_warning {doc["pull_warning"]=toml_edit::value(warning.as_str());}
    if let Some(error)=&s.check_error {doc["check_error"]=toml_edit::value(error.as_str());}
    for (k,t) in [("attempt",s.attempt),("success",s.success)] {
        if let Some(n)=t.and_then(|t|t.duration_since(std::time::UNIX_EPOCH).ok()).and_then(|d|i64::try_from(d.as_secs()).ok()) {doc[k]=toml_edit::value(n);}
    }
    if let Some(server)=&s.server {
        doc["server"]=toml_edit::value(server.as_str());
        if let Some(endpoint)=s.endpoint.as_deref().and_then(cached_endpoint) {doc["endpoint"]=toml_edit::value(endpoint);}
    }
    if let Some(local)=&s.local {doc["local"]=toml_edit::value(local.as_str());}
    if let Some((up,down))=s.counts {
        if let (Ok(up),Ok(down))=(i64::try_from(up),i64::try_from(down)) {
            doc["commits_to_upload"]=toml_edit::value(up);
            doc["commits_to_download"]=toml_edit::value(down);
        }
    }
    if s.auth_required {doc["auth_required"]=toml_edit::value(true);}
    doc.to_string()
}
fn write_snapshot(key:&str,s:&RemoteSnapshot) -> io::Result<()> {
    use std::io::Write;
    let path=snapshot_path()?;
    let parent=path.parent().ok_or_else(||failure("No config directory"))?;
    std::fs::create_dir_all(parent)?;
    let mut tmp=tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(snapshot_text(key,s).as_bytes())?;
    tmp.persist(path).map_err(|e|e.error)?;
    Ok(())
}
fn local_day(time:SystemTime)->Option<String> {
    let label=super::download_date::timestamp_seconds(time);
    label.split_once(' ').map(|(day,_)|day.to_owned())
}

// Selio transfers and local mutations share a cross-process lock. The operating system
// releases it on exit, including a crashed process.
fn transfer_lock_file() -> io::Result<std::fs::File> {
    let path=snapshot_path()?.with_file_name("password-transfer.lock");
    std::fs::create_dir_all(path.parent().ok_or_else(||failure("No config directory"))?)?;
    std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)
}
fn transfer_lock() -> io::Result<std::fs::File> {
    let file=transfer_lock_file()?;
    file.lock()?;
    Ok(file)
}

#[cfg(feature="password-edit")]
pub(super) const STORE_BUSY: &str = "Password repository is busy; try again after synchronization";

// A write must not race a pull started by another Selio window. Do not
// block an editor or silently retry an operation the user already confirmed.
#[cfg(feature="password-edit")]
pub(super) fn store_write_lock() -> io::Result<std::fs::File> {
    let file=transfer_lock_file()?;
    file.try_lock().map_err(|_|failure(STORE_BUSY))?;
    Ok(file)
}

// The automatic schedule is per Selio installation and calendar day.
// Checking the day does not need Gopass, Git, SSH or repository discovery.
// A manual check/pull is still available after switching repositories.
fn daily_claimed(text: &str, today: &str) -> bool {
    let Ok(doc)=text.parse::<toml_edit::DocumentMut>() else {return false;};
    let Some(key)=doc.get("key").and_then(|v|v.as_str()).filter(|v|!v.is_empty()) else {return false;};
    let snapshot=parse_snapshot(text,key);
    // A date alone is not evidence that a transfer was attempted. Missing
    // or truncated state must be recovered by a fresh automatic check.
    snapshot.attempt.is_some() && snapshot.daily_date.as_deref()==Some(today)
}
fn daily_claimed_at(path:&Path,today:&str) -> bool {
    std::fs::read_to_string(path).ok().is_some_and(|text|daily_claimed(&text,today))
}
fn daily_claimed_now() -> bool {
    let Some(today)=local_day(SystemTime::now()) else {return false;};
    snapshot_path().ok().is_some_and(|path|daily_claimed_at(&path,&today))
}

pub(super) fn daily_worker_needed() -> bool {
    if !daily_claimed_now() {return true;}
    // If another Selio process is still transferring, let the helper wait
    // for it in the background so this window also reloads after completion.
    let Ok(file)=transfer_lock_file() else {return true;};
    if file.try_lock().is_err() {return true;}
    // The state could have been removed or replaced since the first read.
    !daily_claimed_now()
}

#[derive(Clone,Copy,PartialEq,Eq)]
enum Operation { Cached, Check, PullPreview, Pull, Daily, Push }

/// Net file differences between the confirmed central commit and local HEAD.
/// Inspect only names and Git status, never the contents of encrypted entries.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
struct UploadChanges { changed:usize, added:usize, deleted:usize, other:usize }

impl UploadChanges {
    fn parse(output:&str)->Option<Self> {
        if output.is_empty() {return Some(Self::default());}
        let mut fields=output.strip_suffix('\0')?.split('\0');
        let mut result=Self::default();
        while let Some(status)=fields.next() {
            let path=fields.next()?;
            if path.is_empty() || !matches!(status,"A"|"M"|"D"|"T") {return None;}
            // Pass and Gopass encrypted entries; other repository files
            // (including recipient/configuration files) are counted separately.
            let entry=path.rsplit('/').next().is_some_and(|name|
                name.strip_suffix(".gpg").or_else(||name.strip_suffix(".age"))
                    .is_some_and(|stem|!stem.is_empty() && !stem.starts_with('.')))
                && !path.split('/').any(|part|part.starts_with('.'));
            if !entry {result.other+=1;continue;}
            match status {
                "A"=>result.added+=1,
                "D"=>result.deleted+=1,
                _=>result.changed+=1,
            }
        }
        Some(result)
    }
    fn lines(self)->Vec<String> {
        let mut rows=Vec::new();
        for (count,label) in [(self.changed,"changed"),(self.added,"new"),(self.deleted,"deleted")] {
            if count!=0 {rows.push(format!("{count} {label} {}",if count==1 {"entry"}else{"entries"}));}
        }
        if self.other!=0 {
            rows.push(format!("{} other repository {}",self.other,if self.other==1 {"file"}else{"files"}));
        }
        if rows.is_empty() {rows.push("Commit history only (no file differences)".into());}
        rows
    }
}
fn upload_changes(root:&Path,server:&str,local:&str)->Option<UploadChanges> {
    if !oid(server) || !oid(local) {return None;}
    if server==local {return Some(UploadChanges::default());}
    // NUL-separated paths handle spaces and newlines without ambiguity.
    // Disable rename detection so a moved entry counts as removal + addition.
    let output=git(root,&["diff","--name-status","-z","--no-renames","--no-ext-diff",
        "--no-textconv","--ignore-submodules=none",server,local,"--"]).ok()?;
    UploadChanges::parse(&output)
}

// Bind confirmation to the exact local and central commits and destination.
// A concurrent branch/remote/HEAD change invalidates the consent.
#[derive(Clone,Debug)]
struct PushPlan { key:String, branch:String, local:String, server:String, changes:UploadChanges }
impl PushPlan {
    fn matches(&self,key:&str,branch:&str,local:&str)->bool {
        self.key==key && self.branch==branch && self.local==local
    }
    fn matches_server(&self,server:&str)->bool {self.server==server}
}
// Approval binds the proposed download to the exact repository and tips.
#[derive(Clone,Debug)]
struct PullPlan {
    key:String, branch:String, local:String, server:String,
    ahead:u64, behind:u64, changes:UploadChanges,
}
impl PullPlan {
    fn matches(&self,key:&str,branch:&str,local:&str,server:&str)->bool {
        self.key==key && self.branch==branch && self.local==local && self.server==server
    }
    fn lines(&self)->Vec<String> {
        let mut lines=vec![format!("{} {} to download",self.behind,if self.behind==1 {"commit"}else{"commits"})];
        if self.ahead>0 {
            lines.push(format!("{} local {} retained (merge)",self.ahead,if self.ahead==1 {"commit"}else{"commits"}));
        }
        lines.extend(self.changes.lines());
        lines
    }
}

// Preview changes on the server side only; do not compare a divergent
// local tip directly to the server (that would count local edits as removals).
fn preview_pull(root:&Path,key:&str,branch:&str,local:&str,server:&str)->io::Result<Option<PullPlan>> {
    let (ahead,behind)=count_changes(root,local,server).ok_or_else(||failure("Cannot compare commit history"))?;
    if behind==0 {return Ok(None);}
    if !clean_for_pull(root,branch,local) {
        return Err(failure("Finish local changes before downloading"));
    }
    let base=if ahead==0 {local.to_owned()}else{
        local_value(root,&["merge-base","--all",local,server]).filter(|v|oid(v))
            .ok_or_else(||failure("Download skipped: no unique common ancestor"))?
    };
    let changes=upload_changes(root,&base,server).ok_or_else(||failure("Cannot count server changes"))?;
    Ok(Some(PullPlan{key:key.into(),branch:branch.into(),local:local.into(),server:server.into(),ahead,behind,changes}))
}

fn confirmed_download(root:&Path,key:&str,branch:&str,local:&str,server:&str,plan:Option<&PullPlan>)->io::Result<String> {
    let plan=plan.filter(|p|p.matches(key,branch,local,server) && p.behind>0
        && count_changes(root,local,server)==Some((p.ahead,p.behind)))
        .ok_or_else(||failure("Repository changed; review a new Pull before downloading"))?;
    if !apply_download(root,branch,local,server,Operation::Pull)? {
        return Err(failure("Download did not apply the confirmed commits"));
    }
    Ok(format!("Downloaded {} {}{}",plan.behind,if plan.behind==1 {"commit"}else{"commits"},
        if plan.ahead>0 {" (merged histories)"}else{""}))
}

fn inspect(root: &Path, manager: Option<selio::pass::Manager>, operation:Operation, prompt:Option<&Path>, push:Option<&PushPlan>, pull:Option<&PullPlan>) -> Audit {
    let mut report = Audit { version: manager.as_ref().and_then(|m| m.version()), ..Default::default() };
    if let Some(m)=manager.as_ref().filter(|m|matches!(m,selio::pass::Manager::Gopass)) {
        report.auto_sync=m.gopass_bool("core.autosync",None).ok();
        report.auto_push=m.gopass_bool("core.autopush",None).ok();
    }
    if let Err(e) = inspect_git(root, &mut report, operation,prompt,push,pull) { report.error = Some(e.to_string()); }
    if report.pulled {report.refreshed_entries=manager.as_ref().and_then(|m|m.entries().ok()); if report.refreshed_entries.is_none(){report.pull_warning=Some("Downloaded; reopen Passwords to reload entries".into());}}
    report
}

// Run only in the short-lived startup helper, with no GUI or authentication prompt.
pub(super) fn daily_pull() -> io::Result<()> {
    if !selio::config::password_check_settings()?.0 {return Ok(());}
    let _lock=transfer_lock()?;
    // Check again under the lock: concurrent starts must not pull twice.
    if daily_claimed_now() {return Ok(());}
    let Ok(manager)=selio::pass::Manager::selected() else {return Ok(());};
    let Ok(root)=manager.repository_root() else {return Ok(());};
    let mut report=Audit::default();
    let _=inspect_git(&root,&mut report,Operation::Daily,None,None,None);
    Ok(())
}

fn display_remote(url:&str)->Option<String> {
    let url=single_value(url.to_owned())?;
    if let Some((scheme,rest))=url.split_once("://") {
        let (authority,path)=rest.split_once('/').unwrap_or((rest,""));
        let host=authority.rsplit('@').next()?;
        // Never show URL credentials, query strings or fragments.
        let path=path.split(['?','#']).next()?;
        return Some(format!("{scheme}://{host}/{path}"));
    }
    let (authority,path)=url.split_once(':')?;
    let host=authority.rsplit('@').next()?;
    Some(format!("{host}:{}",path.split(['?','#']).next()?))
}

fn same_push_destination(fetch:&str,push_urls:&str)->bool {
    ssh_host(fetch).is_some() && {
        let mut urls=push_urls.lines();
        urls.next()==Some(fetch) && urls.next().is_none()
    }
}
fn push_args<'a>(remote:&'a str,refspec:&'a str)->Vec<&'a str> {
    vec!["push","--porcelain","--no-force","--no-mirror","--no-follow-tags",
        "--recurse-submodules=no","--no-verify","--",remote,refspec]
}

fn count_changes(root:&Path, local:&str, server:&str)->Option<(u64,u64)> {
    if local==server {return Some((0,0));}
    let range=format!("{local}...{server}");
    let out=git(root,&["rev-list","--left-right","--count",&range]).ok()?;
    let mut n=out.split_whitespace().map(str::parse::<u64>);
    let pair=(n.next()?.ok()?,n.next()?.ok()?);
    n.next().is_none().then_some(pair)
}

fn clean_for_pull(root:&Path, branch:&str, local:&str)->bool {
    if local_value(root,&["symbolic-ref","--short","HEAD"]).as_deref()!=Some(branch)
        || local_value(root,&["rev-parse","HEAD"]).as_deref()!=Some(local) {return false;}
    if !git(root,&["status","--porcelain","--untracked-files=all","--ignore-submodules=none"]).is_ok_and(|s|s.is_empty()) {return false;}
    for name in ["MERGE_HEAD","CHERRY_PICK_HEAD","REVERT_HEAD","rebase-merge","rebase-apply","sequencer","BISECT_LOG"] {
        let Some(path)=local_value(root,&["rev-parse","--git-path",name]) else {return false;};
        if root.join(path).exists() {return false;}
    }
    true
}

fn fast_forward(root:&Path,branch:&str,local:&str,server:&str)->io::Result<()> {
    if !clean_for_pull(root,branch,local) {
        return Err(failure("Local changes or Git operation in progress"));
    }
    if count_changes(root,local,server).is_none_or(|(ahead,_)|ahead!=0) {
        return Err(failure("Local and server branches cannot be fast-forwarded"));
    }
    git(root,&["-c","merge.autostash=false","-c","submodule.recurse=false","merge","--ff-only","--no-autostash","--no-overwrite-ignore","--no-edit",server])?;
    if local_value(root,&["rev-parse","HEAD"]).as_deref()!=Some(server) {return Err(failure("Download did not reach expected server commit"));}
    Ok(())
}

// Compare committed paths only, never inspect or merge password plaintext.
fn changed_paths(root:&Path,from:&str,to:&str)->io::Result<std::collections::HashSet<String>> {
    let output=git(root,&["diff","--name-only","-z","--no-renames","--no-ext-diff",
        "--no-textconv","--ignore-submodules=none",from,to,"--"])?;
    Ok(output.split_terminator('\0').map(str::to_owned).collect())
}

// Only abort a merge started here, while the original branch and HEAD still
// match. Never reset, stash or discard other changes to recover a failure.
fn merge_in_progress(root:&Path,branch:&str,local:&str,server:&str)->bool {
    local_value(root,&["symbolic-ref","--short","HEAD"]).as_deref()==Some(branch)
        && local_value(root,&["rev-parse","HEAD"]).as_deref()==Some(local)
        && local_value(root,&["rev-parse","--verify","MERGE_HEAD"]).as_deref()==Some(server)
}

fn stopped_merge(root:&Path,branch:&str,local:&str,server:&str,message:&str)->io::Error {
    if merge_in_progress(root,branch,local,server) {
        let _=git(root,&["-c","merge.autostash=false","-c","rerere.enabled=false","merge","--abort"]);
    }
    if clean_for_pull(root,branch,local) {failure(message)}
    else {failure("Download stopped: Git state changed or merge could not be aborted; check Repository")}
}

fn merge_download(root:&Path,branch:&str,local:&str,server:&str)->io::Result<()> {
    if !clean_for_pull(root,branch,local) {
        return Err(failure("Download skipped: local changes or Git operation in progress"));
    }
    // A single common ancestor gives an unambiguous comparison. Do not join
    // unrelated or criss-crossed histories automatically.
    let base=local_value(root,&["merge-base","--all",local,server]).filter(|v|oid(v))
        .ok_or_else(||failure("Download skipped: no unique common ancestor"))?;
    let local_paths=changed_paths(root,&base,local)?;
    let server_paths=changed_paths(root,&base,server)?;
    // Even if Git could merge an encrypted file as text or a custom driver
    // would choose one side, never combine different edits of the same path.
    if !local_paths.is_disjoint(&server_paths) {
        let different=changed_paths(root,local,server)?;
        if local_paths.intersection(&server_paths).any(|p|different.contains(p)) {
            return Err(failure("Download stopped: conflicting repository files changed on both sides"));
        }
    }
    for ident in ["GIT_AUTHOR_IDENT","GIT_COMMITTER_IDENT"] {
        if local_value(root,&["var",ident]).is_none() {
            return Err(failure("Configure Git user name and email before merging"));
        }
    }
    if !clean_for_pull(root,branch,local) {
        return Err(failure("Download skipped: local changes or Git operation in progress"));
    }
    // Let Git perform the merge, but do not commit until the resulting tree
    // has been checked against BOTH original histories. Disable rerere and
    // rename detection so no prior resolution or inferred rename can replace
    // an independently committed encrypted entry.
    if git(root,&["-c","merge.autostash=false","-c","submodule.recurse=false",
        "-c","rerere.enabled=false","-c","merge.renames=false","merge","-s","ort","-Xno-renames",
        "--no-ff","--no-squash","--no-commit","--no-autostash","--no-overwrite-ignore",
        "--no-rerere-autoupdate","--no-edit","--no-stat",server]).is_err() {
        let conflict=git(root,&["ls-files","--unmerged"]).is_ok_and(|v|!v.is_empty());
        return Err(stopped_merge(root,branch,local,server,if conflict {
            "Download stopped: merge conflict; local history preserved"
        } else {"Download stopped: Git merge failed; local history preserved"}));
    }
    let tree=(||->Option<String>{
        if !merge_in_progress(root,branch,local,server) {return None;}
        let tree=local_value(root,&["write-tree"]).filter(|v|oid(v))?;
        let from_local=changed_paths(root,local,&tree).ok()?;
        let from_server=changed_paths(root,server,&tree).ok()?;
        // Each side may gain only changes from the other side. Neither side
        // may lose any of its changes, even with custom Git merge settings.
        if from_local.is_subset(&server_paths) && from_local.is_disjoint(&local_paths)
            && from_server.is_subset(&local_paths) && from_server.is_disjoint(&server_paths) {
            Some(tree)
        } else {None}
    })();
    let Some(tree)=tree else {
        return Err(stopped_merge(root,branch,local,server,"Download stopped: merge would not preserve both histories"));
    };
    if !merge_in_progress(root,branch,local,server)
        || local_value(root,&["write-tree"]).as_deref()!=Some(tree.as_str())
        || git(root,&["diff","--quiet","--no-ext-diff","--ignore-submodules=none","--"]).is_err()
        || git(root,&["-c","rerere.enabled=false","commit","--no-edit"]).is_err() {
        return Err(stopped_merge(root,branch,local,server,"Download stopped: merge commit failed; local history preserved"));
    }
    let head=local_value(root,&["rev-parse","HEAD"]).filter(|v|oid(v))
        .ok_or_else(||failure("Merge commit could not be verified; check Repository"))?;
    let parents=local_value(root,&["rev-list","--parents","-n","1",&head]);
    let expected=format!("{head} {local} {server}");
    if parents.as_deref()!=Some(expected.as_str())
        || local_value(root,&["rev-parse","HEAD^{tree}"]).as_deref()!=Some(tree.as_str())
        || !clean_for_pull(root,branch,&head) {
        return Err(failure("Merge commit could not be verified; check Repository"));
    }
    Ok(())
}

fn apply_download(root:&Path,branch:&str,local:&str,server:&str,operation:Operation)->io::Result<bool> {
    match count_changes(root,local,server) {
        Some((_,0))=>Ok(false),
        Some((0,_))=>{
            fast_forward(root,branch,local,server)
                .map_err(|_|failure("Download not applied: local edits or Git error"))?;
            Ok(true)
        }
        Some(_)=> {
            if operation!=Operation::Pull {
                return Err(failure("Automatic download skipped: use Pull to merge divergent histories"));
            }
            merge_download(root,branch,local,server)?;
            Ok(true)
        }
        None=>Err(failure("Download skipped: cannot compare commit history")),
    }
}

// Keep successful local metadata even if the SSH check fails. Never infer
// agreement from the cached remote-tracking ref or a failed connection.
fn inspect_git(root: &Path, report: &mut Audit, operation:Operation, prompt:Option<&Path>, push:Option<&PushPlan>, pull:Option<&PullPlan>) -> io::Result<()> {
    // The daily helper already holds the transfer lock before discovery.
    let _lock=if matches!(operation,Operation::Check|Operation::PullPreview|Operation::Pull|Operation::Push) {Some(transfer_lock()?)}else{None};
    exact_root(root)?;
    report.local_author = local_value(root,&["config","--local","--get","user.name"]);
    report.local_email = local_value(root,&["config","--local","--get","user.email"]);
    report.author = local_value(root,&["config","--get","user.name"]);
    report.email = local_value(root,&["config","--get","user.email"]);
    if let Ok(working) = git(root,&["status","--porcelain","--untracked-files=normal","--ignore-submodules=all"]) {
        report.pending = Some(working.lines().count());
    }
    let local = local_value(root,&["rev-parse","HEAD"]).filter(|v| oid(v)).ok_or_else(||failure("Repository has no readable commit"))?;
    report.local = Some(local.clone());
    let branch = local_value(root,&["symbolic-ref","--short","HEAD"]).ok_or_else(|| failure("No active Git branch"))?;
    report.branch = Some(branch.clone());
    let remote = local_value(root,&["config","--get",&format!("branch.{branch}.remote")])
        .ok_or_else(|| failure("No server configured for the current Git branch"))?;
    if remote == "." || remote.starts_with('-') || !remote.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b)) {
        return Err(failure("Invalid Git remote name"));
    }
    let url = git(root,&["remote","get-url",&remote])?;
    report.remote = Some(remote.clone());
    report.remote_url=display_remote(url.trim());
    report.push_url=local_value(root,&["remote","get-url","--push",&remote]).filter(|v|v!=url.trim()).and_then(|v|display_remote(&v));
    report.server_host = single_value(url.clone()).and_then(|v| ssh_host(&v));
    let reference = local_value(root,&["config","--get",&format!("branch.{branch}.merge")])
        .filter(|s| s.starts_with("refs/heads/")).ok_or_else(||failure("No server branch configured"))?;
    report.remote_branch = Some(reference.trim_start_matches("refs/heads/").to_owned());
    let key=snapshot_key(root,url.trim(),&reference);
    report.target_key=Some(key.clone());
    let mut operation=operation;
    if operation==Operation::Push {
        // Never allow a read-only build, implicit action, or mismatched
        // destination to reach a Git push command. Preserve the last check
        // even when an upload is rejected before contacting the server.
        let refusal=if !cfg!(feature="password-edit") || prompt.is_none() ||
            !push.is_some_and(|p|p.matches(&key,&branch,&local)) {
            Some("Upload confirmation expired; verify the repository and try again")
        } else if !git(root,&["remote","get-url","--push","--all",&remote])
            .is_ok_and(|urls|same_push_destination(url.trim(),&urls)) {
            Some("Upload requires one SSH push URL matching the download URL")
        } else {None};
        if let Some(message)=refusal {
            report.push_notice=Some((message.into(),false));
            operation=Operation::Cached;
        }
    }
    if operation==Operation::Pull && (prompt.is_none() ||
        !pull.is_some_and(|p|p.key==key && p.branch==branch && p.local==local)) {
        report.pull_notice=Some(("Repository changed; review a new Pull before downloading".into(),false));
        operation=Operation::Cached;
    }
    let mut saved=read_snapshot(&key);
    report.attempt_time=saved.attempt; report.success_time=saved.success;
    report.pull_warning=saved.pull_warning.clone();
    let today=local_day(SystemTime::now());
    let due=operation==Operation::Daily && today.is_some() && (saved.attempt.is_none() || saved.daily_date!=today);
    let network=due || matches!(operation,Operation::Check|Operation::PullPreview|Operation::Pull|Operation::Push);
    let mut local=local;
    if network {
        report.attempted=true;
        let now=SystemTime::now();
        saved.begin_attempt(now,if due {today}else{None});
        // Claim the day before network access. Never erase the previous
        // successful comparison, even if the process is interrupted.
        write_snapshot(&key,&saved)?;
        report.attempt_time=Some(now);
        let mut trace=SshTrace::default();
        let refspec=format!("+{reference}:refs/selio/password-check");
        let result=git_run(root,&["fetch","--no-tags","--no-recurse-submodules","--no-write-fetch-head","--refmap=","--",&remote,&refspec],Some(&mut trace),prompt);
        let auth_required=result.is_err() && trace.reason==Some(AUTH_REJECTED);
        let reason=if auth_required {if prompt.is_some() {AUTH_FAILED}else{AUTH_REQUIRED}}else{trace.reason.unwrap_or("Server check could not start")};
        let fetched=result.map_err(|_|failure(reason)).and_then(|_| {
            local_value(root,&["rev-parse","--verify","refs/selio/password-check^{commit}"]).filter(|v|oid(v)).ok_or_else(||failure("Cannot read downloaded server commit"))
        });
        match fetched {
            Err(e)=>{
                if operation==Operation::Push {
                    report.push_notice=Some(("Upload not started: server check failed".into(),false));
                }
                if matches!(operation,Operation::PullPreview|Operation::Pull) {
                    report.pull_notice=Some(("Download not started: server check failed".into(),false));
                }
                saved.finish_failure(e.to_string(),auth_required);
            }
            Ok(mut hash)=>{
                let mut observed_at=SystemTime::now();
                let mut warning=None;
                if operation==Operation::Push {
                    let result=match count_changes(root,&local,&hash) {
                        Some((0,0))=>Ok("Nothing to upload"),
                        _ if !push.is_some_and(|plan|plan.matches_server(&hash))=>
                            Err("Server changed; review the new status and try again"),
                        Some((_,0)) if clean_for_pull(root,&branch,&local)=>{
                            // Re-check the push URL immediately before handing
                            // the confirmed commit to Git. Git does not force.
                            let destination=git(root,&["remote","get-url","--push","--all",&remote]);
                            if !destination.is_ok_and(|v|same_push_destination(url.trim(),&v)) {
                                Err("Upload destination changed; try again")
                            } else {
                                let refspec=format!("{local}:{reference}");
                                let args=push_args(&remote,&refspec);
                                let mut push_trace=SshTrace::default();
                                match git_run(root,&args,Some(&mut push_trace),prompt) {
                                    Ok(_)=>{
                                        // A successful explicit push verifies
                                        // that this commit was accepted by the server.
                                        hash=local.clone();
                                        observed_at=SystemTime::now();
                                        Ok("Upload succeeded")
                                    }
                                    Err(_)=>Err("Upload failed or could not be verified; use Check now")
                                }
                            }
                        }
                        Some((_,0))=>Err("Upload skipped: local edits or Git operation in progress"),
                        Some(_)=>Err("Upload skipped: download server changes first"),
                        None=>Err("Upload skipped: cannot compare commit history"),
                    };
                    report.push_notice=Some(match result {Ok(message)=>(message.into(),true),Err(message)=>(message.into(),false)});
                }
                if operation==Operation::PullPreview {
                    match preview_pull(root,&key,&branch,&local,&hash) {
                        Ok(Some(plan))=>report.pull_plan=Some(plan),
                        Ok(None)=>report.pull_notice=Some(("No commits to download".into(),true)),
                        Err(error)=>report.pull_notice=Some((error.to_string(),false)),
                    }
                } else if operation==Operation::Pull {
                    // Re-fetch under the transfer lock; the user must never
                    // apply a different server tip than the one they approved.
                    match confirmed_download(root,&key,&branch,&local,&hash,pull) {
                        Ok(message)=>{report.pulled=true;report.pull_notice=Some((message,true));}
                        Err(error)=>{report.pull_notice=Some((error.to_string(),false));}
                    }
                } else if operation==Operation::Daily {
                    warning=match apply_download(root,&branch,&local,&hash,operation) {
                        Ok(applied)=>{report.pulled=applied;None}
                        Err(error)=>Some(error.to_string()),
                    };
                }
                // Compare the actual post-operation local HEAD with the
                // freshly fetched commit. Only publish a complete snapshot.
                let head=local_value(root,&["rev-parse","HEAD"]).filter(|v|oid(v));
                match head.and_then(|head|count_changes(root,&head,&hash).map(|counts|(head,counts))) {
                    Some((head,counts))=>{
                        saved.finish_success(if operation==Operation::Push {observed_at}else{SystemTime::now()},head.clone(),hash,counts,trace.endpoint,warning);
                        // The attempt timestamp is the completion timestamp
                        // for a completed success; the daily claim is unchanged.
                        saved.attempt=saved.success;
                        local=head;
                    }
                    None=>saved.finish_failure("Cannot compare complete commit history".into(),false),
                }
            }
        }
        report.cache_error=write_snapshot(&key,&saved).is_err();
    }
    report.attempt_time=saved.attempt;
    report.success_time=saved.success;
    report.pull_warning=saved.pull_warning.clone();
    report.error=if saved.auth_required {saved.check_error.clone().or_else(||Some(AUTH_REQUIRED.into()))}
        else {saved.check_error.clone().or_else(||{
            (saved.attempt.is_some() && (saved.success!=saved.attempt || saved.server.is_none())).then(||"Previous server check failed; use Check now".into())
        })};
    report.cached=!network || report.error.is_some();
    report.endpoint=saved.endpoint;
    if let Some(head)=local_value(root,&["rev-parse","HEAD"]).filter(|v|oid(v)) {
        local=head;
    }
    report.local=Some(local.clone());
    if let Ok(working)=git(root,&["status","--porcelain","--untracked-files=normal","--ignore-submodules=all"]) {
        report.pending=Some(working.lines().count());
    }
    let Some(server)=saved.server else {return Ok(());};
    report.server=Some(server.clone());
    report.counts=count_changes(root,&local,&server);
    if cfg!(feature="password-edit") && report.counts.is_some_and(|(ahead,behind)|ahead>0 && behind==0) {
        report.upload_changes=upload_changes(root,&server,&local);
    }
    if report.counts.is_none() {
        // If a cached object disappeared, the stored counts are still a
        // historical observation, never a new comparison of current HEAD.
        report.counts=saved.counts;
        report.historical_counts=report.counts.is_some();
    }
    report.last_author=local_value(root,&["log","-1","--format=%an",&server]);
    report.last_commit_date=local_value(root,&["log","-1","--format=%ct",&server]).as_deref().and_then(commit_time);

    Ok(())
}

impl State {
    pub(super) fn configured(&self) -> bool { self.root.is_some() }

    pub(super) fn set_provider(&mut self, manager: &selio::pass::Manager, count: usize) {
        self.manager = Some(manager.clone());
        self.entry_count = Some(count);
    }

    #[cfg(feature="password-edit")]
    pub(super) fn local_store_changed(&mut self, count:usize) {
        self.entry_count=Some(count);
        self.local_refresh_pending=true;
    }

    pub(super) fn manual_pull_busy(&self)->bool {self.job_pull || self.discovery_pull || self.manual_pull_queued}
    pub(super) fn manual_transfer_busy(&self)->bool {self.manual_pull_busy() || self.job_push}
    pub(super) fn push_busy(&self)->bool {self.job_push}
    pub(super) fn confirming_push(&self)->bool {self.push_confirmation.is_some()}
    pub(super) fn confirming_pull(&self)->bool {self.pull_confirmation.is_some()}
    pub(super) fn pull_notice(&self)->Option<(&str,bool)> {
        self.pull_notice.as_ref().map(|(message,ok)|(message.as_str(),*ok))
    }
    pub(super) fn pull_progress(&self)->&'static str {
        if self.job_pull_confirmed {"Downloading…"}else if self.manual_pull_busy() {"Checking server…"}else{"Enter to check changes"}
    }
    pub(super) fn pull_change_lines(&self)->Vec<String> {
        self.pull_confirmation.as_ref().map(PullPlan::lines).unwrap_or_default()
    }
    fn cancel_pull(&mut self) {
        self.pull_confirmation=None;
        self.pull_notice=Some(("Download cancelled".into(),false));
        self.scroll=0;
    }
    pub(super) fn push_notice(&self)->Option<(&str,bool)> {
        self.audit.as_ref()?.push_notice.as_ref().map(|(message,ok)|(message.as_str(),*ok))
    }
    pub(super) fn push_change_lines(&self)->Vec<String> {
        self.push_confirmation.as_ref().map(|plan|plan.changes.lines()).unwrap_or_default()
    }
    fn prepare_push(&mut self)->Result<(),&'static str> {
        if !cfg!(feature="password-edit") {return Err("Upload unavailable in read-only build");}
        if self.checking() || self.setting_busy() || self.confirming_pull() {return Err("Wait for the current check");}
        let a=self.audit.as_ref().ok_or("Check the repository first")?;
        let key=a.target_key.clone().ok_or("No configured server; check Repository")?;
        let local=a.local.clone().ok_or("No local commit to upload")?;
        let branch=a.branch.clone().ok_or("No active branch")?;
        let server=a.server.clone().ok_or("Check the server first in Repository")?;
        match a.counts.filter(|_|!a.historical_counts) {
            Some((0,0))=>return Err("Nothing to upload"),
            Some((_,behind)) if behind>0=>return Err("Download server changes first"),
            Some((_,0))=>{},
            _=>return Err("Check the server first in Repository"),
        }
        if a.pending!=Some(0) {return Err("Finish local edits before uploading");}
        let changes=a.upload_changes.ok_or("Cannot count changes; check the repository again")?;
        self.push_confirmation=Some(PushPlan{key,local,branch,server,changes});
        Ok(())
    }
    pub(super) fn checking(&self) -> bool { self.discovery.is_some() || self.job.is_some() }
    fn time_label(t: Option<SystemTime>) -> String {
        t.map(super::download_date::timestamp_seconds).unwrap_or_else(||"Not checked yet".into())
    }
    #[allow(dead_code)]
    fn checked_label(&self) -> String {
        if self.checking() { "Checking now…".into() }
        else if let Some(t) = self.checked {
            super::download_date::timestamp_seconds(t)
        } else { "Not checked yet".into() }
    }

    pub(super) fn status(&self) -> String {
        if self.discovery.is_some() { "Detecting password store…".into() }
        else if self.job.is_some() { "Checking password repository…".into() }
        else if let Some(audit) = &self.audit {
            let comparison=if audit.historical_counts {"Previous comparison"} else {audit.comparison()};
            format!("{}  |  {}{}", comparison, Self::time_label(self.successful), if audit.error.is_some() {" · Check failed"}else{""})
        }
        else { "Password repository not detected".into() }
    }

    // A check may finish within the same minute or report identical commits.
    // Always give both Repository views immediate and persistent feedback.
    pub(super) fn check_feedback(&self) -> (String,bool) {
        if self.manual_queued || self.manual_pull_queued {return ("Request queued…".into(),false);}
        if self.discovery.is_some() {return ("Detecting store…".into(),false);}
        if self.job.is_some() {return (if self.job_push {"Uploading…".into()}else if self.job_pull {self.pull_progress().into()}else{"Checking…".into()},false);}
        let Some(a)=self.audit.as_ref() else {return ("Not checked yet".into(),false);};
        if a.error.is_some() {return ("Check failed".into(),false);}
        if a.pull_warning.is_some() {return ("Download skipped".into(),false);}
        if a.server.is_some() {return if a.cached {("Last known state".into(),false)}else{("Check succeeded".into(),true)};}
        ("Not checked yet".into(),false)
    }

    pub(super) fn current_check_error(&self) -> Option<&str> {
        if self.checking() {None} else {self.audit.as_ref()?.error.as_deref()}
    }

    // One explicit request upgrades discovery, or queues one fresh remote read
    // behind a local/cached/automatic audit. Repeated presses during a manual
    // check do not queue additional network operations.
    fn request_manual_check(&mut self, manager: Option<selio::pass::Manager>) -> Result<(), &'static str> {
        if self.job_push {return Err("Wait for upload to finish");}
        if self.confirming_pull() {return Err("Confirm or cancel Pull first");}
        if self.setting_busy() {return Err("Wait for the setting to finish saving");}
        if self.discovery.is_some() {
            self.discovery_check=true;
            self.discovery_force=true;
        } else if self.job.is_some() {
            if !self.job_force && !self.job_pull {self.manual_queued=true;}
        } else if self.root.is_some() {
            self.start(true,true);
        } else if let Some(manager)=manager {
            self.discovery_check=true;
            self.discovery_force=true;
            self.discovery=Some(thread::spawn(move || manager.repository_root()));
        } else {
            return Err("Password manager not detected — check Settings");
        }
        Ok(())
    }

    fn request_manual_pull(&mut self, manager:Option<selio::pass::Manager>)->Result<(), &'static str> {
        if self.job_push || self.confirming_push() {return Err("Wait for upload to finish");}
        if self.confirming_pull() {return Err("Confirm or cancel Pull first");}
        if self.setting_busy() {return Err("Wait for the setting to finish saving");}
        if self.manual_pull_busy() {return Ok(());}
        self.pull_notice=None;
        self.scroll=0;
        if self.discovery.is_some() {self.discovery_check=true;self.discovery_force=true;self.discovery_pull=true;}
        else if self.job.is_some() {if !self.job_pull {self.manual_pull_queued=true;}}
        else if self.root.is_some() {self.job_pull=true;self.start(true,true);}
        else if let Some(manager)=manager {
            self.discovery_check=true;self.discovery_force=true;self.discovery_pull=true;
            self.discovery=Some(thread::spawn(move||manager.repository_root()));
        } else {return Err("Password manager not detected — check Settings");}
        Ok(())
    }

    pub(super) fn switch_view(&mut self, details: bool) {
        self.details=details;
        self.scroll=0;
    }

    pub(super) fn rows(&self) -> Vec<(&'static str,String)> {
        let empty = Audit::default();
        let a = self.audit.as_ref().unwrap_or(&empty);
        let value = |s: &Option<String>| s.clone().unwrap_or_else(|| "Not available".into());
        let manager = self.manager.as_ref().map(|m| m.name()).unwrap_or("Unknown");
        let store = self.root.as_ref().map(|p| selio::files::display_path(p)).unwrap_or_else(|| "Not detected".into());
        let server = a.endpoint.as_ref().map(|e|if a.cached {format!("{e} — last check")}else{e.clone()})
            .or_else(||a.server_host.as_ref().map(|h|if a.cached && a.server.is_some() {format!("{h} (IP not recorded; use Check now)")}else{format!("{h} (IP not verified)")}))
            .unwrap_or_else(||"Not configured or not detected".into());
        let identity=|local:&Option<String>, effective:&Option<String>| match (local,effective) {
            (Some(l),Some(e)) if l!=e=>format!("{l} (effective: {e})"),
            (Some(l),_)=>l.clone(),
            (None,Some(e))=>format!("{e} (inherited)"),
            _=>"Not configured".into(),
        };
        if self.details {
            let mut rows=vec![
                ("Local password repository",String::new()),
                ("Git user name",identity(&a.local_author,&a.author)),
                ("Git user email",identity(&a.local_email,&a.email)),
                ("Local branch",value(&a.branch)),
                ("Access mode",if cfg!(feature="password-edit") {"Read and edit".into()} else {"Read only".into()}),
                ("Remote password repository",String::new()),
                ("Server",server),
                ("Remote URL",value(&a.remote_url)),
            ];
            if let Some(url)=&a.push_url {rows.push(("Push URL",url.clone()));}
            rows.push(("Remote branch",format!("{}/{}",value(&a.remote),value(&a.remote_branch))));
            rows.push(("Last commit",value(&a.server)));
            rows.extend(a.commit_rows());
            rows
        } else {
            let mut rows=vec![
                ("Password manager",format!("{manager}{}",a.version.as_ref().map(|v|format!(" {v}")).unwrap_or_default())),
                ("Local repository",store),
                ("Password entries",self.entry_count.map(|n|n.to_string()).unwrap_or_else(||"Unknown".into())),
            ];
            rows.extend(self.rows_overview());
            rows
        }
    }

    pub(super) fn check_settings(&self) -> (bool,u64) { self.auto_check.unwrap_or((true,1440)) }
    pub(super) fn setting_readonly(label: &str) -> bool {
        matches!(label,"Pull frequency"|"Encryption"|"Local branch"|"Read authentication"|"Write authentication"|"Automatic Pull / Push") ||
            (!cfg!(feature="password-edit") && matches!(label,"Git user name"|"Git user email"|"Automatic sync"|"Automatic push"))
    }
    pub(super) fn setting_busy(&self) -> bool { self.setting_job.is_some() }
    pub(super) fn choosing_manager(&self) -> bool { self.edit==Some(Setting::Manager) }
    pub(super) fn choosing_provider_bool(&self)->bool {matches!(self.edit,Some(Setting::GopassSync|Setting::GopassPush))}
    pub(super) fn edit_instruction(&self) -> &'static str { self.edit.map(|s|s.instruction()).unwrap_or("Enter value") }

    pub(super) fn sync_summary(&self) -> Vec<(&'static str,String)> {
        self.rows_overview()
    }
    fn rows_overview(&self) -> Vec<(&'static str,String)> {
        let a=self.audit.as_ref();
        let count=|download:bool| {
            if self.checking() && a.is_none() {return "Checking…".into();}
            let Some(a)=a else {return "Unknown".into();};
            let Some((up,down))=a.counts else {return "Unknown".into();};
            let n=if download{down}else{up};
            n.to_string()
        };
        let mut rows=vec![("Commits to download",count(true)),("Commits to upload",count(false)),
            ("Last check",Self::time_label(self.successful))];
        if let Some(err)=a.and_then(|v|v.error.as_ref()) {
            if let Some((_,date))=rows.last_mut(){date.push_str(" · Check failed");}
            rows.push(("Check error",err.clone()));
        }
        if a.is_some_and(|v|v.historical_counts) {rows.push(("Warning","Counts are from the last check; current history unavailable".into()));}
        if let Some(n)=a.and_then(|v|v.pending).filter(|n|*n>0) {rows.push(("Warning",format!("{n} uncommitted local changes")));}
        if let Some(warning)=a.and_then(|v|v.pull_warning.as_ref()){rows.push(("Warning",warning.clone()));}
        if a.is_some_and(|v|v.cache_error){rows.push(("Warning","Cannot save last check".into()));}
        rows
    }

    fn settings_entries(&self)->Vec<String> {
        let rows: &[&str]=match self.settings_group {
            SettingsGroup::Selio=>&["Password manager",AUTO_CHECK,"Pull frequency"],
            SettingsGroup::Manager if matches!(self.manager.as_ref(),Some(selio::pass::Manager::Gopass))=>&["Store folder","Encryption","Automatic sync","Automatic push"],
            SettingsGroup::Manager=>&["Store folder","Encryption"],
        };
        rows.iter().map(|s|(*s).to_owned()).collect()
    }
    pub(super) fn settings_values(&self) -> std::collections::HashMap<String,String> {
        let a = self.audit.as_ref();
        let manager = selio::config::password_manager().unwrap_or_else(|_|"Invalid".into());
        let manager = if manager=="auto" {format!("Auto ({})",self.manager.as_ref().map(|m|m.name()).unwrap_or("unknown"))} else {manager};
        let (enabled,_)=self.check_settings();
        [
            ("Password manager",manager),
            ("Store folder",self.root.as_ref().map(|p|selio::files::display_path(p)).unwrap_or_else(||"Not detected".into())),
            ("Encryption","Provider configuration".into()),
            (AUTO_CHECK,if enabled {"Enabled".into()} else {"Disabled".into()}),
            ("Pull frequency","Once a day at startup".into()),
            ("Automatic sync",gopass_setting_label(a.and_then(|v|v.auto_sync))),
            ("Automatic push",gopass_setting_label(a.and_then(|v|v.auto_push))),
        ].into_iter().map(|(k,v)|(k.to_owned(),v)).collect()
    }

    pub(super) fn deadline(&self) -> Option<Instant> { if self.job.is_some() || self.discovery.is_some() || self.setting_busy() { Some(Instant::now()+Duration::from_millis(80)) } else { None } }

    fn start(&mut self, check_server: bool, force:bool) {
        if self.job.is_some() || self.discovery.is_some() { return; }
        let Some(root) = self.root.clone() else { return; };
        let manager = self.manager.clone();
        self.job_force=force;
        self.job_pull_confirmed=self.job_pull && self.confirming_pull();
        let operation=if self.job_push {Operation::Push}else if self.job_pull_confirmed {Operation::Pull}
            else if self.job_pull {Operation::PullPreview}else if check_server && force {Operation::Check}else{Operation::Cached};
        // The temporary file is a liveness token with optional window coordinates, never a secret.
        // Dropping the State on exit or changing stores invalidates the prompt.
        self.manual_lifetime=if force {
            match tempfile::NamedTempFile::new() {
                Ok(mut guard)=>{
                    if let Some((x,y))=self.prompt_center {
                        use std::io::Write;
                        let _=write!(guard,"{x} {y}");
                    }
                    Some(guard)
                },
                Err(_)=>{
                    self.audit=Some(Audit {error:Some("Cannot start manual authentication".into()),..Default::default()});
                    self.checked=Some(SystemTime::now());
                    if self.job_pull {self.pull_notice=Some(("Cannot start manual authentication".into(),false));}
                    self.job_force=false; self.job_pull=false; self.job_pull_confirmed=false;
                    self.job_push=false; self.push_confirmation=None; self.pull_confirmation=None;
                    return;
                }
            }
        } else {None};
        let prompt=self.manual_lifetime.as_ref().map(|g|g.path().to_owned());
        let push=if self.job_push {self.push_confirmation.take()}else{None};
        let pull=if self.job_pull_confirmed {self.pull_confirmation.take()}else{None};
        self.job = Some(thread::spawn(move || inspect(&root, manager, operation,prompt.as_deref(),push.as_ref(),pull.as_ref())));
    }

    fn poll(&mut self) -> bool {
        if self.discovery.as_ref().is_some_and(|job| job.is_finished()) {
            match self.discovery.take().unwrap().join() {
                Ok(Ok(root)) => {
                    self.root = Some(root);
                    self.job_pull=std::mem::take(&mut self.discovery_pull);
                    self.start(self.discovery_check,self.discovery_force);
                }
                _ => {
                    if self.discovery_pull {self.pull_notice=Some(("Cannot detect password Git repository".into(),false));}
                    self.audit=Some(Audit {error:Some("Cannot detect password Git repository — check Settings".into()),..Default::default()});
                    self.checked=Some(SystemTime::now());
                }
            }
            self.discovery_force=false;self.discovery_pull=false;
            return true;
        }
        if self.job.as_ref().is_some_and(|job| job.is_finished()) {
            let result = self.job.take().unwrap().join();
            self.manual_lifetime=None;
            let mut audit=result.unwrap_or_else(|_| Audit { error: Some("Status check stopped".into()), ..Default::default() });
            if self.job_pull {
                self.scroll=0;
                // Failed/stale comparisons never open the confirmation view.
                self.pull_confirmation=if audit.error.is_none() && !audit.cache_error {audit.pull_plan.take()}else{None};
                self.pull_notice=audit.pull_notice.take().or_else(|| {
                    if self.pull_confirmation.is_some() {None}
                    else {Some((audit.error.clone().unwrap_or_else(||"Download could not be verified".into()),false))}
                });
            }
            self.audit=Some(audit);
            self.checked = Some(SystemTime::now());
            self.attempted=self.audit.as_ref().and_then(|a|a.attempt_time);
            self.successful=self.audit.as_ref().and_then(|a|a.success_time);
            self.job_force=false;
            self.job_pull=false;
            self.job_pull_confirmed=false;
            self.job_push=false;
            if self.confirming_pull() {self.manual_queued=false;self.manual_pull_queued=false;}
            if std::mem::take(&mut self.manual_pull_queued) {self.manual_queued=false;self.job_pull=true;self.start(true,true);}
            else if std::mem::take(&mut self.manual_queued) {self.start(true,true);}
            return true;
        }

        false
    }
}

impl Picker {
    fn initialize_sync(&mut self) {
        if self.sync.auto_check.is_none() {
            self.sync.auto_check = Some(selio::config::password_check_settings().unwrap_or((false,1440)));
        }
        if self.sync.initialized || self.daily_pull.is_some() || self.password_list.is_some() || self.manager.is_none() { return; }
        self.sync.initialized = true;
        if let Some(manager) = self.manager.clone() {
            self.sync.discovery_check=false;
            self.sync.discovery = Some(thread::spawn(move || manager.repository_root()));
        }
    }

    pub(super) fn open_password_subpage(&mut self, page: Page) {
        if self.password_list.is_some() || self.sync.setting_busy() { return; }
        if self.sync.previous.is_none() {
            self.sync.previous = Some(Return {page:self.page,query:self.query.as_str().to_owned(),entries:std::mem::take(&mut self.entries),selected:self.selected});
        }
        self.initialize_sync();
        self.show_password_subpage(page);
    }
    fn show_password_subpage(&mut self,page:Page) {
        self.reset_page(page);
        self.sync.scroll=0;
        self.sync.details=false;
        self.sync.edit=None;
        if page==Page::PasswordSettings {
            self.entries=self.sync.settings_entries();
        }
        self.refresh();
    }

    pub(super) fn select_settings_group(&mut self, group:SettingsGroup) {
        if self.sync.setting_busy() || self.sync.settings_group==group {return;}
        self.sync.settings_group=group;
        self.show_password_subpage(Page::PasswordSettings);
    }
    pub(super) fn cycle_settings_group(&mut self, _right:bool) {
        let i=SettingsGroup::ALL.iter().position(|g|*g==self.sync.settings_group).unwrap_or(0);
        self.select_settings_group(SettingsGroup::ALL[(i+1)%SettingsGroup::ALL.len()]);
    }
    pub(super) fn close_sync(&mut self) {
        if self.sync.manual_transfer_busy() || self.sync.setting_busy() { return; }
        if self.page == Page::SyncSetup { self.show_password_subpage(Page::PasswordSettings); return; }
        let Some(previous)=self.sync.previous.take() else { self.menu(); return; };
        self.reset_page(previous.page);
        self.entries=previous.entries;
        #[cfg(feature="password-edit")]
        if previous.page==Page::Manage {
            // A manual pull may have changed the entries while management
            // was suspended. Rebuild the scope rather than restoring stale rows.
            self.manage_refresh();
        }
        if previous.page==Page::Passwords {
            self.search_settings=selio::config::password_search_settings().ok();
        }
        self.query.set(previous.query);
        self.refresh(); self.selected=previous.selected; self.adjust();
    }

    pub(super) fn activate_password_setting(&mut self) {
        if self.sync.setting_busy() { return; }
        if self.page==Page::SyncSetup {
            let Some(setting)=self.sync.edit else { return; };
            let value=if setting==Setting::Manager || self.sync.choosing_provider_bool() {self.cached.get(self.selected).cloned().unwrap_or_default()} else {self.query.as_str().trim().to_owned()};
            if value.is_empty() || value.chars().any(char::is_control) {self.error="Enter a valid value".into();return;}
            match setting {
                Setting::Manager => {
                    let value=value.to_ascii_lowercase();
                    if !matches!(value.as_str(),"auto"|"pass"|"gopass") || (value!="auto" && !selio::config::available(&value)) {
                        self.error="Choose auto, or an installed pass / gopass".into(); return;
                    }
                    match selio::config::save_password_manager(&value) {Ok(())=>self.load(),Err(_)=>self.error="Cannot save manager".into()}
                }
                Setting::GopassSync|Setting::GopassPush=>{
                    if !cfg!(feature="password-edit") {self.error="Unavailable in read-only build".into();return;}
                    if self.sync.checking(){self.error="Wait for the current check".into();return;}
                    let flag=match value.as_str() {"Enabled"=>true,"Disabled"=>false,_=>{self.error="Choose Enabled or Disabled".into();return;}};
                    let Some(manager)=self.manager.clone() else {return;};
                    let key=if setting==Setting::GopassSync {"core.autosync"}else{"core.autopush"};
                    self.sync.setting_reload=false;
                    self.sync.setting_job=Some(thread::spawn(move||manager.gopass_bool(key,Some(flag)).map(|_|())));
                    self.error="Saving native Gopass configuration…".into();
                }
                Setting::Folder => {
                    if self.sync.checking(){self.error="Wait for the current check".into();return;}
                    let Some(manager)=self.manager.clone() else {self.error="Select an installed manager first".into();return;};
                    if value.eq_ignore_ascii_case("auto") && matches!(&manager,selio::pass::Manager::Pass(_)) {
                        match selio::config::save_password_pass_store(None){Ok(())=>self.load(),Err(_)=>self.error="Cannot save store setting".into()}
                        return;
                    }
                    let root=PathBuf::from(value);
                    if !root.is_absolute() || !root.join(".git").exists(){self.error="Enter the existing password repository folder".into();return;}
                    self.sync.setting_reload=true;
                    self.sync.setting_job=Some(thread::spawn(move || { exact_root(&root)?; manager.set_existing_store(&root) }));
                    self.error="Saving provider configuration…".into();
                }

            }
            return;
        }
        let Some(entry)=self.cached.get(self.selected).cloned() else {return;};
        if entry==AUTO_CHECK {
            let (enabled,_minutes)=self.sync.check_settings();
            if selio::config::save_password_check_settings(!enabled,1440).is_err(){self.error="Cannot save setting".into();return;}
            self.sync.auto_check=Some((!enabled,1440));
            self.error.clear(); return;
        }
        let setting=[Setting::Manager,Setting::Folder,Setting::GopassSync,Setting::GopassPush].into_iter().find(|s|s.label()==entry);
        let Some(setting)=setting else {self.error="Inherited from provider, Git or SSH configuration; not editable here yet".into();return;};
        if matches!(setting,Setting::GopassSync|Setting::GopassPush) && !cfg!(feature="password-edit"){self.error="Unavailable in read-only build".into();return;}
        let current=match setting {
            Setting::Manager=>selio::config::password_manager().unwrap_or("auto".into()),
            Setting::Folder=>self.sync.root.as_ref().map(|p|selio::files::display_path(p)).unwrap_or_default(),
            Setting::GopassSync=>self.sync.audit.as_ref().and_then(|a|a.auto_sync).map(|v|v.to_string()).unwrap_or_default(),
            Setting::GopassPush=>self.sync.audit.as_ref().and_then(|a|a.auto_push).map(|v|v.to_string()).unwrap_or_default(),
        };
        self.reset_page(Page::SyncSetup);
        self.sync.edit=Some(setting);
        if setting==Setting::Manager {
            self.entries=["auto","pass","gopass"].into_iter().filter(|v|*v=="auto"||selio::config::available(v)).map(str::to_owned).collect();
            self.refresh();
            self.selected=self.cached.iter().position(|v|v==&current).unwrap_or(0);
            self.adjust();
        } else if self.sync.choosing_provider_bool() {
            self.entries=vec!["Disabled".into(),"Enabled".into()];
            self.refresh();
            // The generic list sorts alphabetically. Find the current value by name.
            let name=if current=="true" {"Enabled"}else{"Disabled"};
            self.selected=self.cached.iter().position(|v|v==name).unwrap_or(0);
            self.adjust();
        } else {self.query.set(current);self.refresh();}
    }

    fn capture_prompt_center(&mut self) {
        self.sync.prompt_center=self.window.as_ref().and_then(|window| {
            let origin=window.outer_position().ok()?;
            let size=window.outer_size();
            Some((origin.x.saturating_add((size.width/2) as i32),origin.y.saturating_add((size.height/2) as i32)))
        });
    }

    pub(super) fn sync_action(&mut self, action: AuditAction) {
        match action {
            AuditAction::Overview | AuditAction::Details => {
                self.sync.details=action==AuditAction::Details;
                self.sync.scroll=0;
            }
            AuditAction::Check => {
                self.capture_prompt_center();
                self.error.clear();
                self.sync.scroll=0;
                if let Err(message)=self.sync.request_manual_check(self.manager.clone()) {
                    self.error=message.into();
                }
            }
        }
    }

    pub(super) fn prepare_push(&mut self) {
        self.error.clear();
        if let Err(message)=self.sync.prepare_push() {self.error=message.into();}
    }
    pub(super) fn cancel_push(&mut self) {
        self.sync.push_confirmation=None;
        self.error.clear();
    }
    pub(super) fn confirm_push(&mut self) {
        self.capture_prompt_center();
        if self.sync.confirming_push() && !self.sync.checking() && self.sync.root.is_some() {
            self.sync.job_push=true;
            self.sync.start(true,true);
        } else {self.cancel_push();}
    }

    pub(super) fn cancel_pull(&mut self) {
        self.sync.cancel_pull();
        self.error.clear();
    }
    pub(super) fn confirm_pull(&mut self) {
        self.capture_prompt_center();
        if self.sync.confirming_pull() && !self.sync.checking() && self.sync.root.is_some() {
            self.sync.job_pull=true;
            self.sync.start(true,true);
        } else {self.cancel_pull();}
    }

    pub(super) fn manual_pull(&mut self) {
        self.capture_prompt_center();
        self.error.clear();
        if let Err(message)=self.sync.request_manual_pull(self.manager.clone()) {self.error=message.into();}
    }

    pub(super) fn poll_sync(&mut self) {
        if self.sync.setting_job.as_ref().is_some_and(|job|job.is_finished()) {
            let result=self.sync.setting_job.take().unwrap().join();
            match result {
                Ok(Ok(())) if self.sync.setting_reload=>self.load(),
                Ok(Ok(()))=>{self.sync.attempted=None; self.sync.successful=None; self.show_password_subpage(Page::PasswordSettings);self.sync.start(self.sync.check_settings().0,false);}
                _=>{
                    if self.sync.setting_reload {self.load();}
                    self.error="Could not save setting; verify configuration".into();
                }
            }
            if let Some(w)=&self.window {w.request_redraw();}
            return;
        }
        if self.sync.setting_busy(){return;}
        if super::password_tabs_visible(self.page) {
            let was_configured=self.sync.configured();
            self.initialize_sync();
            let changed=self.sync.poll() || was_configured!=self.sync.configured();
            // The provider may have created a commit during an edit. Refresh
            // the local comparison after an earlier audit has finished, but
            // do not fetch or change the last successful server-check date.
            if self.sync.local_refresh_pending && self.sync.root.is_some() && !self.sync.checking() && !self.sync.confirming_pull() {
                self.sync.local_refresh_pending=false;
                self.sync.start(false,false);
            }
            if changed {
                if let Some(entries)=self.sync.audit.as_mut().and_then(|a|a.refreshed_entries.take()) {
                    self.sync.entry_count=Some(entries.len());
                    if let Some(previous)=self.sync.previous.as_mut() {
                        if previous.page==Page::Passwords {previous.entries=entries;}
                        else {
                            #[cfg(feature="password-edit")]
                            if previous.page==Page::Manage {self.management.paths=entries;}
                        }
                    } else if self.page==Page::Passwords {self.entries=entries;self.refresh();}
                }
                if let Some(w)=&self.window {w.request_redraw();}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commit_date_uses_local_time_and_is_the_only_commit_date() {
        let time=commit_time("1798738009").unwrap();
        assert_eq!(commit_time("-1"),std::time::UNIX_EPOCH.checked_sub(Duration::from_secs(1)));
        assert!(commit_time("invalid").is_none());
        let audit=Audit {
            last_author:Some("Test Committer".into()),
            last_commit_date:Some(time),..Default::default()
        };
        let rows=audit.commit_rows();
        assert_eq!(rows.len(),2);
        assert_eq!(rows[0],("Last commit author","Test Committer".into()));
        assert_eq!(rows[1],("Last commit date",super::super::download_date::timestamp_seconds(time)));
        assert_eq!(rows[1].1.len(),19);
    }
    #[test]
    fn automatic_settings_label_native_gopass_owner() {
        assert_eq!(gopass_setting_label(Some(true)),"Enabled (Gopass)");
        assert_eq!(gopass_setting_label(Some(false)),"Disabled (Gopass)");
        assert_eq!(gopass_setting_label(None),"Not verified (Gopass)");
    }
    #[test]
    fn only_manual_ssh_allows_prompts_and_host_checks_are_strict() {
        let auto=ssh_command("ssh",true,false).unwrap();
        let manual=ssh_command("ssh",true,true).unwrap();
        assert!(auto.contains("BatchMode=yes") && !auto.contains("BatchMode=no"));
        assert!(manual.contains("BatchMode=no"));
        assert!(auto.contains("StrictHostKeyChecking=yes") && manual.contains("StrictHostKeyChecking=yes"));
        assert!(manual.contains("NumberOfPasswordPrompts=1"));
        assert_eq!(ssh_trace("Permission denied (publickey,password).").reason,Some(AUTH_REJECTED));
        assert_ne!(ssh_trace("Connection refused").reason,Some(AUTH_REJECTED));
        let snapshot=parse_snapshot("key = \"root\"\nattempt = 100\nauth_required = true\n","root");
        assert!(snapshot.auth_required && snapshot.server.is_none());
        assert!(!parse_snapshot("key = \"different\"\nattempt = 100\nauth_required = true\n","root").auth_required);
    }
    #[test]
    fn ssh_client_path_is_preserved_and_shell_fragments_are_rejected() {
        for path in ["ssh","C:/Windows/System32/OpenSSH/ssh.exe","'C:/Program Files/OpenSSH/ssh.exe'"] {
            let client=ssh_executable(path,true).unwrap();
            let command=ssh_command(&client,true,false).unwrap();
            let args=shlex::split(&command).unwrap();
            assert_eq!(args[0],client);
            assert!(args.contains(&"BatchMode=yes".into()));
        }
        for command in ["plink","ssh -o BatchMode=no","ssh; other","ssh && other","ssh\nother",""] {
            assert!(ssh_executable(command,true).is_none());
        }
    }
    #[test]
    fn ssh_diagnostics_are_sanitized() {
        let trace=ssh_trace("debug1: Connecting to debserver.lan [192.0.2.10] port 22.\nprivate@debserver: Permission denied (publickey).");
        assert_eq!(trace.endpoint.as_deref(),Some("debserver.lan (192.0.2.10)"));
        assert_eq!(trace.reason,Some(AUTH_REJECTED));
        assert!(ssh_trace("debug1: Connecting to invalid host [not-an-ip] port 22.").endpoint.is_none());
        assert!(ssh_trace("debug1: Executing proxy command: ssh jump\ndebug1: Connecting to jump [192.0.2.20] port 22.").endpoint.is_none());
    }
    #[test]
    fn manual_check_upgrades_discovery_and_queues_once_behind_automatic_job() {
        let mut state=State::default();
        state.discovery=Some(thread::spawn(||Err(failure("test"))));
        state.request_manual_check(None).unwrap();
        assert!(state.discovery_check && state.discovery_force);
        assert!(state.check_feedback().0.contains("Detecting"));
        state.discovery.take().unwrap().join().unwrap().unwrap_err();

        state.job=Some(thread::spawn(Audit::default));
        state.request_manual_check(None).unwrap();
        state.request_manual_check(None).unwrap();
        assert!(state.manual_queued);
        assert!(state.check_feedback().0.contains("queued"));
        state.job.take().unwrap().join().unwrap();

        // A running explicit check already fulfills subsequent presses.
        state.manual_queued=false;
        state.job_force=true;
        state.job=Some(thread::spawn(Audit::default));
        state.request_manual_check(None).unwrap();
        assert!(!state.manual_queued);
        assert!(state.check_feedback().0.contains("Checking"));
        state.job.take().unwrap().join().unwrap();
        assert!(state.request_manual_check(None).is_err());
    }
    #[test]
    fn queued_manual_check_starts_after_previous_worker_finishes() {
        let folder=tempfile::tempdir().unwrap();
        let mut state=State {root:Some(folder.path().into()),..Default::default()};
        state.job=Some(thread::spawn(Audit::default));
        state.request_manual_check(None).unwrap();
        let deadline=Instant::now()+Duration::from_secs(2);
        while !state.job.as_ref().unwrap().is_finished() && Instant::now()<deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(state.poll());
        assert!(!state.manual_queued && state.job_force && state.job.is_some());
        // No Git repository in the temporary directory: the worker stops
        // locally, without running a remote command.
        let result=state.job.take().unwrap().join().unwrap();
        assert!(result.error.is_some() && !result.attempted);
    }

    #[test]
    fn completed_check_feedback_is_visible_in_both_views() {
        let mut state=State::default();
        state.checked=Some(SystemTime::now());
        state.attempted=state.checked;
        state.successful=state.checked;
        state.audit=Some(Audit {attempted:true,server:Some("a".repeat(40)),..Default::default()});
        let (label,success)=state.check_feedback();
        assert!(success && label.starts_with("Check succeeded"));
        state.switch_view(true);
        assert_eq!(state.check_feedback(),(label,true));
        state.audit.as_mut().unwrap().error=Some("Server unavailable".into());
        assert!(state.check_feedback().0.starts_with("Check failed"));
        assert_eq!(state.current_check_error(),Some("Server unavailable"));
    }

    #[test]
    fn cached_endpoint_requires_matching_successful_snapshot() {
        let hash="a".repeat(40);
        let source=format!("key = \"root\"\nattempt = 100\nsuccess = 100\nserver = \"{hash}\"\nendpoint = \"server.lan (192.0.2.10)\"\n");
        let saved=parse_snapshot(&source,"root");
        assert_eq!(saved.endpoint.as_deref(),Some("server.lan (192.0.2.10)"));
        assert!(parse_snapshot(&source,"different").endpoint.is_none());
        assert!(parse_snapshot(&source.replace("attempt = 100","attempt = 101"),"root").endpoint.is_none());
        assert!(parse_snapshot(&source.replace("192.0.2.10","invalid"),"root").endpoint.is_none());
        assert!(cached_endpoint("user@server.lan (192.0.2.10)").is_none());
        assert!(cached_endpoint("server.lan (192.0.2.10) trailing").is_none());
        let mut state=State::default();
        state.details=true;
        state.audit=Some(Audit {cached:true,server:Some(hash),endpoint:saved.endpoint,..Default::default()});
        assert!(state.rows().iter().any(|(label,value)|*label=="Server" && value=="server.lan (192.0.2.10) — last check"));
        assert!(!state.rows().iter().any(|(label,_)|*label=="Pull / Push"));
    }
    #[test]
    fn failed_attempt_preserves_last_good_snapshot() {
        let local="a".repeat(40);
        let server="b".repeat(40);
        let t=std::time::UNIX_EPOCH+Duration::from_secs(100);
        let now=t+Duration::from_secs(60);
        let mut s=RemoteSnapshot::default();
        s.finish_success(t,local.clone(),server.clone(),(2,3),Some("server.lan (192.0.2.10)".into()),None);
        s.begin_attempt(now,Some("2027-01-01".into()));
        s.finish_failure("SSH authentication needed".into(),true);
        assert_eq!(s.success,Some(t));
        assert_eq!(s.server.as_deref(),Some(server.as_str()));
        assert_eq!(s.counts,Some((2,3)));
        assert_eq!(s.attempt,Some(now));
        let input=snapshot_text("root",&s);
        let saved=parse_snapshot(&input,"root");
        assert!(saved.auth_required);
        assert_eq!(saved.daily_date.as_deref(),Some("2027-01-01"));
        assert_eq!(saved.success,Some(t));
        assert_eq!(saved.endpoint.as_deref(),Some("server.lan (192.0.2.10)"));
        assert_eq!(saved.counts,Some((2,3)));
        assert_eq!(saved.server.as_deref(),Some(server.as_str()));
        assert!(parse_snapshot(&input,"other").server.is_none());
        let state=State {successful:saved.success,audit:Some(Audit {cached:true,counts:saved.counts,error:saved.check_error,..Default::default()}),..Default::default()};
        let rows=state.sync_summary();
        assert!(rows.contains(&("Commits to download","3".into())));
        assert!(rows.contains(&("Commits to upload","2".into())));
        assert!(rows.iter().any(|(label,value)|*label=="Last check" && value.ends_with("Check failed")));
        // A later successful manual check replaces the snapshot, clearing
        // the problem but preserving the already claimed automatic day.
        let mut saved=parse_snapshot(&input,"root");
        saved.begin_attempt(now+Duration::from_secs(60),None);
        saved.finish_success(now+Duration::from_secs(60),local.clone(),local,(0,0),None,None);
        let fresh=parse_snapshot(&snapshot_text("root",&saved),"root");
        assert!(fresh.check_error.is_none() && !fresh.auth_required);
        assert_eq!(fresh.counts,Some((0,0)));
        assert_eq!(fresh.daily_date.as_deref(),Some("2027-01-01"));
    }

    #[test]
    fn settings_tabs_separate_owners_and_follow_manager() {
        let mut state=State::default();
        assert_eq!(SettingsGroup::ALL.map(SettingsGroup::label),["Selio","Manager"]);
        assert!(state.settings_entries().contains(&AUTO_CHECK.to_owned()));
        state.settings_group=SettingsGroup::Manager;
        assert!(!state.settings_entries().contains(&"Automatic sync".to_owned()));
        state.manager=Some(selio::pass::Manager::Gopass);
        assert!(state.settings_entries().contains(&"Automatic sync".to_owned()));
        assert!(!state.settings_entries().contains(&"Git user email".to_owned()));
    }
    #[test]
    fn repository_views_switch_immediately() {
        let mut state=State::default(); state.scroll=5;
        state.switch_view(true); assert!(state.details); assert_eq!(state.scroll,0);
        state.switch_view(false); assert!(!state.details);
    }
    #[test]
    fn details_do_not_repeat_overview_fields() {
        let mut state=State::default();
        let overview=state.rows(); state.switch_view(true);
        assert!(state.rows().iter().all(|(label,_)|!overview.iter().any(|(other,_)|other==label)));
    }
    #[test]
    fn daily_schedule_uses_last_attempt() {
        let now=SystemTime::now();
        assert_eq!(local_day(now).unwrap().len(),10);
        let date=local_day(now).unwrap();
        let saved=parse_snapshot(&format!("key = \"root\"\ndaily_date = \"{date}\""),"root");
        assert_eq!(saved.daily_date.as_deref(),Some(date.as_str()));
        assert!(parse_snapshot("key = \"other\"","root").daily_date.is_none());
    }
    #[test]
    fn daily_fast_path_requires_a_recorded_attempt() {
        let saved="key = 'existing-store'\ndaily_date = '2027-01-01'\nattempt = 100";
        assert!(daily_claimed(saved,"2027-01-01"));
        assert!(!daily_claimed(saved,"2027-01-02"));
        assert!(!daily_claimed("key = 'existing-store'","2027-01-01"));
        assert!(!daily_claimed("daily_date = [","2027-01-01"));
        assert!(!daily_claimed("key = 'existing-store'\ndaily_date = '2027-01-01'","2027-01-01"));
    }
    #[test]
    fn upload_summary_counts_net_entries_and_other_files() {
        let diff="M\0group/one.gpg\0M\0group/two.gpg\0A\0group/new entry.age\0D\0old/a.gpg\0D\0old/b.gpg\0M\0.gpg-id\0";
        let changes=UploadChanges::parse(diff).unwrap();
        assert_eq!(changes,UploadChanges{changed:2,added:1,deleted:2,other:1});
        assert_eq!(changes.lines(),["2 changed entries","1 new entry","2 deleted entries","1 other repository file"]);
        assert!(UploadChanges::parse("M\0").is_none());
        assert!(UploadChanges::parse("R100\0a.gpg\0b.gpg\0").is_none());
        assert_eq!(UploadChanges::parse("").unwrap().lines(),["Commit history only (no file differences)"]);
    }
    #[test]
    fn upload_summary_uses_committed_trees_not_working_directory() {
        let dir=tempfile::tempdir().unwrap();
        let root=dir.path();
        let run=|args:&[&str]|{
            let result=Command::new("git").arg("-C").arg(root).args(args).output().unwrap();
            assert!(result.status.success(),"fixture Git command failed");
        };
        run(&["init","-b","main"]);
        run(&["config","user.name","Test"]);run(&["config","user.email","test@example.invalid"]);
        run(&["config","commit.gpgsign","false"]);
        for name in ["changed.gpg","deleted.gpg",".gpg-id"] {std::fs::write(root.join(name),b"dummy").unwrap();}
        run(&["add","."]);run(&["commit","-m","base"]);
        let server=local_value(root,&["rev-parse","HEAD"]).unwrap();
        std::fs::write(root.join("changed.gpg"),b"updated").unwrap();
        std::fs::remove_file(root.join("deleted.gpg")).unwrap();
        std::fs::write(root.join("new entry.gpg"),b"dummy").unwrap();
        std::fs::write(root.join(".gpg-id"),b"new recipient").unwrap();
        run(&["add","-A"]);run(&["commit","-m","update"]);
        let local=local_value(root,&["rev-parse","HEAD"]).unwrap();
        std::fs::write(root.join("uncommitted.gpg"),b"not in commit").unwrap();
        assert_eq!(upload_changes(root,&server,&local),Some(UploadChanges{changed:1,added:1,deleted:1,other:1}));
    }
    #[test]
    fn upload_plan_and_arguments_are_explicit_and_never_force() {
        let local="a".repeat(40);
        let server="b".repeat(40);
        let plan=PushPlan{key:"repo".into(),branch:"main".into(),local:local.clone(),
            server:server.clone(),changes:UploadChanges::default()};
        assert!(plan.matches_server(&server));
        assert!(!plan.matches_server(&local));
        assert!(plan.matches("repo","main",&local));
        assert!(!plan.matches("other","main",&local));
        assert!(!plan.matches("repo","dev",&local));
        assert!(!plan.matches("repo","main",&"b".repeat(40)));
        let url="git@server.example:store.git";
        assert!(same_push_destination(url,&format!("{url}\n")));
        assert!(!same_push_destination(url,&format!("{url}\n{url}")));
        assert!(!same_push_destination(url,"git@other.example:store.git"));
        let spec=format!("{local}:refs/heads/main");
        let args=push_args("origin",&spec);
        assert!(args.contains(&"--no-force") && args.contains(&"--no-mirror"));
        assert_eq!(&args[args.len()-3..],["--","origin",spec.as_str()]);
    }
    #[test]
    fn explicit_upload_args_reject_non_fast_forward_on_disposable_remote() {
        let dir=tempfile::tempdir().unwrap();
        let server=dir.path().join("server");
        let client=dir.path().join("client");
        std::fs::create_dir(&server).unwrap();
        std::fs::create_dir(&client).unwrap();
        let command=|root:&Path,args:&[&str]|{
            Command::new("git").arg("-C").arg(root).args(args).output().unwrap()
        };
        let setup=|root:&Path,args:&[&str]|assert!(command(root,args).status.success(),"fixture Git command failed");
        setup(&server,&["init","--bare","--initial-branch=main"]);
        setup(&client,&["init","--initial-branch=main"]);
        setup(&client,&["config","user.name","Test"]);
        setup(&client,&["config","user.email","test@example.invalid"]);
        setup(&client,&["config","commit.gpgsign","false"]);
        setup(&client,&["remote","add","origin",server.to_str().unwrap()]);
        setup(&client,&["commit","--allow-empty","-m","base"]);
        let base=local_value(&client,&["rev-parse","HEAD"]).unwrap();
        let spec=format!("{base}:refs/heads/main");
        setup(&client,&push_args("origin",&spec));
        setup(&client,&["commit","--allow-empty","-m","next"]);
        let next=local_value(&client,&["rev-parse","HEAD"]).unwrap();
        let spec=format!("{next}:refs/heads/main");
        setup(&client,&push_args("origin",&spec));
        let old_spec=format!("{base}:refs/heads/main");
        assert!(!command(&client,&push_args("origin",&old_spec)).status.success());
        assert_eq!(local_value(&server,&["rev-parse","refs/heads/main"]).as_deref(),Some(next.as_str()));
    }
    #[test]
    fn upload_confirmation_is_explicit_and_feature_gated() {
        let mut state=State {audit:Some(Audit {
            target_key:Some("repo".into()),branch:Some("main".into()),
            local:Some("a".repeat(40)),server:Some("b".repeat(40)),
            counts:Some((1,0)),pending:Some(0),
            upload_changes:Some(UploadChanges{changed:2,added:1,deleted:2,other:0}),
            ..Default::default()
        }),..Default::default()};
        assert!(!state.confirming_push());
        assert_eq!(state.prepare_push().is_ok(),cfg!(feature="password-edit"));
        assert_eq!(state.confirming_push(),cfg!(feature="password-edit"));
        if cfg!(feature="password-edit") {
            assert_eq!(state.push_change_lines(),["2 changed entries","1 new entry","2 deleted entries"]);
        }
        // Preparing consent must never start a transfer.
        assert!(!state.manual_transfer_busy() && state.job.is_none());
        state.push_confirmation=None;
        state.audit.as_mut().unwrap().historical_counts=true;
        assert!(state.prepare_push().is_err());
        assert!(!state.confirming_push());
        state.audit.as_mut().unwrap().historical_counts=false;
        state.audit.as_mut().unwrap().counts=Some((1,1));
        assert!(state.prepare_push().is_err());
        assert!(!state.confirming_push());
    }
    #[test]
    fn deleted_or_damaged_snapshot_allows_fresh_daily_attempt() {
        let dir=tempfile::tempdir().unwrap();
        let path=dir.path().join("password-check.toml");
        let today="2027-01-01";
        assert!(!daily_claimed_at(&path,today));
        let mut state=RemoteSnapshot::default();
        state.begin_attempt(std::time::UNIX_EPOCH+Duration::from_secs(100),Some(today.into()));
        std::fs::write(&path,snapshot_text("test",&state)).unwrap();
        assert!(daily_claimed_at(&path,today));
        std::fs::remove_file(&path).unwrap();
        assert!(!daily_claimed_at(&path,today));
        std::fs::write(&path,"key = 'test'\ndaily_date = '2027-01-01'").unwrap();
        assert!(!daily_claimed_at(&path,today));
    }
    #[test]
    fn numeric_counts_are_plain_even_when_the_comparison_is_cached() {
        let state=State {audit:Some(Audit {cached:true,counts:Some((1,0)),historical_counts:true,..Default::default()}),..Default::default()};
        let rows=state.sync_summary();
        assert!(rows.contains(&("Commits to download","0".into())));
        assert!(rows.contains(&("Commits to upload","1".into())));
        assert!(rows.iter().any(|(label,value)|*label=="Warning" && value.contains("current history unavailable")));
    }
    #[test]
    fn host_does_not_expose_user_or_path() {
        assert_eq!(ssh_host("ssh://user:token@server.example:22/path").as_deref(),Some("server.example"));
        assert_eq!(ssh_host("git@debserver:repo.git").as_deref(),Some("debserver"));
        assert!(ssh_host("https://user:secret@example.com/repo").is_none());
    }
    #[test]
    fn audit_never_claims_sync_when_connection_unknown() {
        let mut a = Audit { local: Some("a".repeat(40)), ..Default::default() };
        assert!(a.comparison().starts_with("Unknown"));
        a.server = Some("b".repeat(40));
        a.counts = Some((1,2));
        assert_eq!(a.comparison(),"Both sides have changes");
        a.counts = None;
        assert_eq!(a.comparison(),"Local and server commits differ");
        a.server = a.local.clone();
        assert_eq!(a.comparison(),"Commits match");
        assert!(single_value("one\ntwo".into()).is_none());
    }
    #[test]
    fn overview_retains_local_information_after_failed_server_check() {
        let state = State {
            entry_count: Some(12),
            audit: Some(Audit { pending: Some(2), branch: Some("main".into()),
                error: Some("Offline".into()), ..Default::default() }),
            ..Default::default()
        };
        let rows = state.rows();
        assert!(rows.contains(&("Password entries","12".into())));
        assert!(rows.contains(&("Warning","2 uncommitted local changes".into())));
        assert!(rows.contains(&("Check error","Offline".into())));
        assert!(rows.contains(&("Commits to download","Unknown".into())));
        assert!(!rows.iter().any(|(label,_)| *label=="Commit status"));
    }
    #[test]
    fn fast_forward_only_clean_store() {
        let dir=tempfile::tempdir().unwrap();
        let root=dir.path();
        let setup=|args:&[&str]|{
            let result=Command::new("git").arg("-C").arg(root).args(args).output().unwrap();
            assert!(result.status.success(),"fixture Git command failed");
        };
        setup(&["init","-b","main"]);
        setup(&["config","user.name","Test"]);
        setup(&["config","user.email","test@example.invalid"]);
        setup(&["config","commit.gpgsign","false"]);
        std::fs::write(root.join("example.gpg"),"not a real password").unwrap();
        setup(&["add","example.gpg"]);setup(&["commit","-m","base"]);
        let base=local_value(root,&["rev-parse","HEAD"]).unwrap();
        setup(&["switch","-c","incoming"]);
        std::fs::write(root.join("example.gpg"),"updated dummy data").unwrap();
        setup(&["commit","-am","incoming"]);
        let incoming=local_value(root,&["rev-parse","HEAD"]).unwrap();
        setup(&["switch","main"]);
        assert_eq!(count_changes(root,&base,&incoming),Some((0,1)));
        std::fs::write(root.join("untracked.gpg"),"local dummy").unwrap();
        assert!(fast_forward(root,"main",&base,&incoming).is_err());
        assert_eq!(local_value(root,&["rev-parse","HEAD"]).as_deref(),Some(base.as_str()));
        std::fs::remove_file(root.join("untracked.gpg")).unwrap();
        assert!(fast_forward(root,"main",&base,&incoming).is_ok());
        assert_eq!(local_value(root,&["rev-parse","HEAD"]).as_deref(),Some(incoming.as_str()));
        setup(&["switch","-c","local-only",&base]);
        std::fs::write(root.join("example.gpg"),"different dummy data").unwrap();
        setup(&["commit","-am","local only"]);
        let local=local_value(root,&["rev-parse","HEAD"]).unwrap();
        assert_eq!(count_changes(root,&local,&incoming),Some((1,1)));
        assert!(fast_forward(root,"local-only",&local,&incoming).is_err());
        assert_eq!(local_value(root,&["rev-parse","HEAD"]).as_deref(),Some(local.as_str()));
    }

    // Real Git fixtures with dummy ciphertext; no provider, SSH or credentials.
    fn merge_fixture() -> tempfile::TempDir {
        let dir=tempfile::tempdir().unwrap();
        let root=dir.path();
        merge_setup(root,&["init","-b","main"]);
        merge_setup(root,&["config","user.name","Test"]);
        merge_setup(root,&["config","user.email","test@example.invalid"]);
        merge_setup(root,&["config","commit.gpgsign","false"]);
        std::fs::write(root.join("shared.gpg"),"base ciphertext").unwrap();
        merge_setup(root,&["add","--","shared.gpg"]);
        merge_setup(root,&["commit","-m","base"]);
        merge_setup(root,&["branch","incoming"]);
        dir
    }
    fn merge_setup(root:&Path,args:&[&str]) {
        let out=Command::new("git").arg("-C").arg(root).args(args).output().unwrap();
        assert!(out.status.success(),"fixture Git command failed: {:?}",args);
    }
    fn merge_commit(root:&Path,path:&str,data:&str,author:&str)->String {
        std::fs::write(root.join(path),data).unwrap();
        merge_setup(root,&["add","--",path]);
        merge_setup(root,&["commit","-m","dummy edit","--author",author]);
        local_value(root,&["rev-parse","HEAD"]).unwrap()
    }

    #[test]
    fn pull_preview_requires_explicit_confirmation_and_reports_result() {
        let dir=merge_fixture();
        let root=dir.path();
        let local=local_value(root,&["rev-parse","HEAD"]).unwrap();
        merge_setup(root,&["switch","incoming"]);
        let server=merge_commit(root,"remote.gpg","remote ciphertext","Server <server@example.invalid>");
        merge_setup(root,&["switch","main"]);
        let plan=preview_pull(root,"repo","main",&local,&server).unwrap().unwrap();
        assert_eq!(plan.lines(),["1 commit to download","1 new entry"]);
        assert!(clean_for_pull(root,"main",&local));
        assert!(!root.join("remote.gpg").exists());
        assert!(confirmed_download(root,"repo","main",&local,&server,None).is_err());
        assert!(clean_for_pull(root,"main",&local));
        assert_eq!(confirmed_download(root,"repo","main",&local,&server,Some(&plan)).unwrap(),"Downloaded 1 commit");
        assert!(clean_for_pull(root,"main",&server));
        assert!(preview_pull(root,"repo","main",&server,&server).unwrap().is_none());
        assert_eq!(std::fs::read_to_string(root.join("remote.gpg")).unwrap(),"remote ciphertext");
    }

    #[test]
    fn pull_confirmation_refuses_changed_tips_destination_and_dirty_tree() {
        let dir=merge_fixture();
        let root=dir.path();
        let local=merge_commit(root,"local.gpg","local ciphertext","Local <local@example.invalid>");
        merge_setup(root,&["switch","incoming"]);
        let server=merge_commit(root,"remote.gpg","remote ciphertext","Server <server@example.invalid>");
        merge_setup(root,&["switch","main"]);
        let plan=preview_pull(root,"repo","main",&local,&server).unwrap().unwrap();
        assert_eq!(plan.lines(),["1 commit to download","1 local commit retained (merge)","1 new entry"]);
        assert!(clean_for_pull(root,"main",&local));
        assert!(confirmed_download(root,"other","main",&local,&server,Some(&plan)).is_err());

        merge_setup(root,&["switch","incoming"]);
        let newer=merge_commit(root,"remote.gpg","another ciphertext","Server <server@example.invalid>");
        merge_setup(root,&["switch","main"]);
        assert!(confirmed_download(root,"repo","main",&local,&newer,Some(&plan)).is_err());
        assert!(clean_for_pull(root,"main",&local));
        std::fs::write(root.join("untracked.gpg"),"local dummy").unwrap();
        assert!(confirmed_download(root,"repo","main",&local,&server,Some(&plan)).is_err());
        assert!(root.join("untracked.gpg").exists());
        std::fs::remove_file(root.join("untracked.gpg")).unwrap();
        let newer_local=merge_commit(root,"local.gpg","another local ciphertext","Local <local@example.invalid>");
        assert!(confirmed_download(root,"repo","main",&newer_local,&server,Some(&plan)).is_err());
        assert!(clean_for_pull(root,"main",&newer_local));
        assert!(!root.join("remote.gpg").exists());
    }

    #[test]
    fn completed_preview_only_opens_confirmation_and_cancel_never_starts_transfer() {
        let plan=PullPlan{key:"repo".into(),branch:"main".into(),local:"a".repeat(40),
            server:"b".repeat(40),ahead:0,behind:2,changes:UploadChanges{added:1,..Default::default()}};
        let mut state=State {job_pull:true,job:Some(thread::spawn(move ||Audit{
            pull_plan:Some(plan),..Default::default()
        })),..Default::default()};
        let deadline=Instant::now()+Duration::from_secs(2);
        while !state.job.as_ref().unwrap().is_finished() && Instant::now()<deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(state.poll());
        assert!(state.confirming_pull());
        assert_eq!(state.pull_change_lines(),["2 commits to download","1 new entry"]);
        assert!(state.job.is_none() && !state.manual_transfer_busy());
        assert!(state.request_manual_pull(None).is_err());
        state.cancel_pull();
        assert!(!state.confirming_pull() && state.job.is_none());
        assert_eq!(state.pull_notice(),Some(("Download cancelled",false)));
    }

    #[test]
    fn failed_preview_never_opens_confirmation() {
        let plan=PullPlan{key:"repo".into(),branch:"main".into(),local:"a".repeat(40),
            server:"b".repeat(40),ahead:0,behind:2,changes:Default::default()};
        let mut state=State {job_pull:true,job:Some(thread::spawn(move ||Audit{
            pull_plan:Some(plan),error:Some("Check failed".into()),..Default::default()
        })),..Default::default()};
        let deadline=Instant::now()+Duration::from_secs(2);
        while !state.job.as_ref().unwrap().is_finished() && Instant::now()<deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(state.poll());
        assert!(!state.confirming_pull() && state.job.is_none());
        assert_eq!(state.pull_notice(),Some(("Check failed",false)));
    }

    #[test]
    fn manual_pull_merges_divergence_but_daily_pull_does_not() {
        let dir=merge_fixture();
        let root=dir.path();
        let local=merge_commit(root,"local.gpg","local ciphertext","Local <local@example.invalid>");
        merge_setup(root,&["switch","incoming"]);
        for n in 1..=19 {
            merge_commit(root,"remote.gpg",&format!("remote ciphertext {n}"),"Server <server@example.invalid>");
        }
        let server=local_value(root,&["rev-parse","HEAD"]).unwrap();
        merge_setup(root,&["switch","main"]);
        assert_eq!(count_changes(root,&local,&server),Some((1,19)));
        assert!(apply_download(root,"main",&local,&server,Operation::Daily).is_err());
        assert!(clean_for_pull(root,"main",&local));
        let plan=preview_pull(root,"repo","main",&local,&server).unwrap().unwrap();
        assert!(clean_for_pull(root,"main",&local));
        assert_eq!(confirmed_download(root,"repo","main",&local,&server,Some(&plan)).unwrap(),"Downloaded 19 commits (merged histories)");
        let head=local_value(root,&["rev-parse","HEAD"]).unwrap();
        assert_eq!(local_value(root,&["rev-list","--parents","-n","1",&head]).unwrap(),format!("{head} {local} {server}"));
        assert_eq!(count_changes(root,&head,&server),Some((2,0)));
        assert_eq!(local_value(root,&["rev-parse","incoming"]).as_deref(),Some(server.as_str()));
        assert_eq!(local_value(root,&["show","-s","--format=%an",&local]).as_deref(),Some("Local"));
        assert_eq!(local_value(root,&["show","-s","--format=%an",&server]).as_deref(),Some("Server"));
        assert_eq!(std::fs::read_to_string(root.join("local.gpg")).unwrap(),"local ciphertext");
        assert_eq!(std::fs::read_to_string(root.join("remote.gpg")).unwrap(),"remote ciphertext 19");
        assert!(clean_for_pull(root,"main",&head));
        assert!(!apply_download(root,"main",&head,&server,Operation::Pull).unwrap());
    }

    #[test]
    fn divergent_pull_rejects_dirty_tree_missing_identity_and_overlapping_edits() {
        let dir=merge_fixture();
        let root=dir.path();
        let local=merge_commit(root,"shared.gpg","local ciphertext","Local <local@example.invalid>");
        merge_setup(root,&["switch","incoming"]);
        let server=merge_commit(root,"shared.gpg","server ciphertext","Server <server@example.invalid>");
        merge_setup(root,&["switch","main"]);
        std::fs::write(root.join("untracked.gpg"),"untracked ciphertext").unwrap();
        assert!(apply_download(root,"main",&local,&server,Operation::Pull).unwrap_err().to_string().contains("local changes"));
        assert_eq!(std::fs::read_to_string(root.join("untracked.gpg")).unwrap(),"untracked ciphertext");
        std::fs::remove_file(root.join("untracked.gpg")).unwrap();
        assert!(apply_download(root,"main",&local,&server,Operation::Pull).unwrap_err().to_string().contains("conflicting"));
        assert!(clean_for_pull(root,"main",&local));
        assert_eq!(std::fs::read_to_string(root.join("shared.gpg")).unwrap(),"local ciphertext");
        assert_eq!(local_value(root,&["rev-parse","incoming"]).as_deref(),Some(server.as_str()));

        // Make disjoint histories and require identity before the merge.
        merge_setup(root,&["switch","incoming"]);
        merge_setup(root,&["revert","--no-edit",&server]);
        let server=merge_commit(root,"remote.gpg","remote ciphertext","Server <server@example.invalid>");
        merge_setup(root,&["switch","main"]);
        merge_setup(root,&["config","user.name",""]);
        merge_setup(root,&["config","user.useConfigOnly","true"]);
        assert!(apply_download(root,"main",&local,&server,Operation::Pull).unwrap_err().to_string().contains("Git user name"));
        assert!(clean_for_pull(root,"main",&local));
    }

    #[test]
    fn conflicting_file_directory_merge_is_aborted() {
        let dir=merge_fixture();
        let root=dir.path();
        let local=merge_commit(root,"collision.gpg","local ciphertext","Local <local@example.invalid>");
        merge_setup(root,&["switch","incoming"]);
        std::fs::create_dir(root.join("collision.gpg")).unwrap();
        let server=merge_commit(root,"collision.gpg/entry.gpg","incoming ciphertext","Server <server@example.invalid>");
        merge_setup(root,&["switch","main"]);
        assert!(apply_download(root,"main",&local,&server,Operation::Pull).unwrap_err().to_string().contains("conflict"));
        assert!(clean_for_pull(root,"main",&local));
        assert_eq!(std::fs::read_to_string(root.join("collision.gpg")).unwrap(),"local ciphertext");
        assert_eq!(local_value(root,&["rev-parse","incoming"]).as_deref(),Some(server.as_str()));
    }

    #[test]
    fn failed_merge_commit_is_aborted() {
        let dir=merge_fixture();
        let root=dir.path();
        let local=merge_commit(root,"local.gpg","local ciphertext","Local <local@example.invalid>");
        merge_setup(root,&["switch","incoming"]);
        let server=merge_commit(root,"remote.gpg","remote ciphertext","Server <server@example.invalid>");
        merge_setup(root,&["switch","main"]);
        merge_setup(root,&["config","commit.gpgsign","true"]);
        merge_setup(root,&["config","gpg.format","openpgp"]);
        merge_setup(root,&["config","gpg.program","selio-nonexistent-test-signer"]);
        assert!(apply_download(root,"main",&local,&server,Operation::Pull).is_err());
        assert!(clean_for_pull(root,"main",&local));
        assert_eq!(std::fs::read_to_string(root.join("local.gpg")).unwrap(),"local ciphertext");
        assert!(!root.join("remote.gpg").exists());
    }

    #[test]
    fn divergent_pull_rejects_unrelated_histories() {
        let dir=merge_fixture();
        let root=dir.path();
        let local=local_value(root,&["rev-parse","HEAD"]).unwrap();
        merge_setup(root,&["switch","--orphan","unrelated"]);
        let server=merge_commit(root,"remote.gpg","remote ciphertext","Server <server@example.invalid>");
        merge_setup(root,&["switch","main"]);
        assert!(apply_download(root,"main",&local,&server,Operation::Pull).unwrap_err().to_string().contains("common ancestor"));
        assert!(clean_for_pull(root,"main",&local));
    }

    #[test]
    fn identical_changes_on_both_sides_can_merge() {
        let dir=merge_fixture();
        let root=dir.path();
        let local=merge_commit(root,"shared.gpg","same ciphertext","Local <local@example.invalid>");
        merge_setup(root,&["switch","incoming"]);
        let server=merge_commit(root,"shared.gpg","same ciphertext","Server <server@example.invalid>");
        merge_setup(root,&["switch","main"]);
        assert!(apply_download(root,"main",&local,&server,Operation::Pull).unwrap());
        let head=local_value(root,&["rev-parse","HEAD"]).unwrap();
        assert_eq!(count_changes(root,&head,&server),Some((2,0)));
        assert_eq!(std::fs::read_to_string(root.join("shared.gpg")).unwrap(),"same ciphertext");
        assert!(clean_for_pull(root,"main",&head));
    }

    #[test]
    fn overview_only_one_date_and_remote_metadata_in_details() {
        let mut state=State::default();
        state.audit=Some(Audit {pending:Some(0),last_author:Some("Remote Author".into()),..Default::default()});
        let rows=state.rows();
        assert_eq!(rows.iter().filter(|(k,_)|k.starts_with("Last")).count(),1);
        assert!(!rows.iter().any(|(k,_)|*k=="Warning"));
        state.switch_view(true);
        let rows=state.rows();
        let remote=rows.iter().position(|(k,_)|*k=="Remote password repository").unwrap();
        assert!(rows[..remote].iter().all(|(k,_)|!k.starts_with("Last")));
        assert!(rows[remote..].contains(&("Last commit author","Remote Author".into())));
        assert_eq!(display_remote("ssh://user:token@host/repo?secret=hidden").as_deref(),Some("ssh://host/repo"));
    }
    #[test]
    fn exact_remote_branch_and_hash() {
        let hash = "a".repeat(40);
        let output = format!("{hash}\trefs/heads/main\n");
        assert_eq!(remote_oid(&output,"refs/heads/main").unwrap(),hash);
        assert!(remote_oid(&output,"refs/heads/dev").is_err());
        assert!(remote_oid("bad\trefs/heads/main\n","refs/heads/main").is_err());
        assert!(remote_oid(&(output.clone()+&output),"refs/heads/main").is_err());
    }
}
