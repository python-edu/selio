//! Bounded, privacy-preserving diagnostics. Never log raw error text.
use std::{fs, io::{self, Write}, sync::Mutex, time::{SystemTime, UNIX_EPOCH}};
const LIMIT: u64 = 64 * 1024;
static LOCK: Mutex<()> = Mutex::new(());

pub fn record(event: &'static str, kind: Option<io::ErrorKind>) {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = (|| -> io::Result<()> {
        let path = selio::config::path()?.with_file_name("selio.log");
        if let Some(parent) = path.parent() { fs::create_dir_all(parent)?; }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let line = format!("{now} | {event} | {kind:?}\n");
        let mut options = fs::OpenOptions::new();
        options.create(true).write(true);
        #[cfg(unix)] {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.append(true).open(&path)?;
        if file.metadata()?.len().saturating_add(line.len() as u64) > LIMIT { file.set_len(0)?; }
        file.write_all(line.as_bytes())
    })();
}

pub fn message(event: &'static str, error: &io::Error) -> String {
    record(event, Some(error.kind()));
    format!("{event}: {:?}", error.kind())
}
