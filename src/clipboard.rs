//! Native clipboard ownership, shared by paths and passwords.
use std::{io::{self, BufRead, BufReader, Read, Write}, process::{Command, Stdio}, time::{Duration, Instant}};

pub fn copy(text: &str, secret: bool) -> io::Result<()> {
    let mut command = Command::new(std::env::current_exe()?);
    command.args(["--clipboard-owner", if secret { "secret" } else { "text" }])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = command.spawn()?;
    let result = (|| {
        child.stdin.take().ok_or_else(|| io::Error::other("Clipboard input unavailable"))?.write_all(text.as_bytes())?;
        let mut reply = String::new();
        BufReader::new(child.stdout.take().ok_or_else(|| io::Error::other("Clipboard reply unavailable"))?).read_line(&mut reply)?;
        if reply.trim() == "OK" { Ok(()) } else { Err(io::Error::other("Clipboard owner failed")) }
    })();
    if result.is_err() { let _ = child.kill(); let _ = child.wait(); }
    else { std::thread::spawn(move || { let _ = child.wait(); }); }
    result
}

// A busy clipboard is not evidence that the copied text has been replaced.
fn matches_text(current: Result<String, arboard::Error>, original: &str) -> io::Result<Option<bool>> {
    match current {
        Ok(value) => Ok(Some(value == original)),
        Err(arboard::Error::ContentNotAvailable) => Ok(Some(false)),
        Err(arboard::Error::ClipboardOccupied) => Ok(None),
        Err(e) => Err(io::Error::other(e)),
    }
}

pub fn owner(secret: bool) -> io::Result<()> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text)?;
    let mut clipboard = arboard::Clipboard::new().map_err(io::Error::other)?;
    clipboard.set_text(text.clone()).map_err(io::Error::other)?;
    println!("OK");
    io::stdout().flush()?;
    // Windows stores ordinary clipboard text globally; no owner must stay
    // alive after copying a non-secret. On Linux the owner still serves it.
    #[cfg(windows)]
    if !secret { return Ok(()); }

    let start = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(250));
        match matches_text(clipboard.get_text(), &text)? {
            Some(true) => {}
            Some(false) => break,
            None => continue,
        }
        if secret && start.elapsed() >= Duration::from_secs(45) {
            match clipboard.clear() {
                Ok(()) => break,
                Err(arboard::Error::ClipboardOccupied) => continue,
                Err(e) => return Err(io::Error::other(e)),
            }
        }
    }
    Ok(())
}

pub fn paste() -> io::Result<String> {
    arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn busy_clipboard_does_not_end_secret_expiry() {
        assert_eq!(matches_text(Ok("dummy".into()), "dummy").unwrap(), Some(true));
        assert_eq!(matches_text(Ok("other".into()), "dummy").unwrap(), Some(false));
        assert_eq!(matches_text(Err(arboard::Error::ContentNotAvailable), "dummy").unwrap(), Some(false));
        assert_eq!(matches_text(Err(arboard::Error::ClipboardOccupied), "dummy").unwrap(), None);
    }
}
