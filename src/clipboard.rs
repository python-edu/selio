//! Native clipboard ownership, shared by paths and passwords.
use std::{io::{self, BufRead, BufReader, Read, Write}, process::{Command, Stdio}, time::{Duration, Instant}};

pub fn copy(text: &str, secret: bool) -> io::Result<()> {
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--clipboard-owner", if secret { "secret" } else { "text" }])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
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

pub fn owner(secret: bool) -> io::Result<()> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text)?;
    let mut clipboard = arboard::Clipboard::new().map_err(io::Error::other)?;
    clipboard.set_text(text.clone()).map_err(io::Error::other)?;
    println!("OK");
    io::stdout().flush()?;
    let start = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(250));
        if clipboard.get_text().ok().as_deref() != Some(text.as_str()) { break; }
        if secret && start.elapsed() >= Duration::from_secs(45) {
            clipboard.clear().map_err(io::Error::other)?;
            break;
        }
    }
    Ok(())
}

#[cfg(feature = "password-edit")]
pub fn paste() -> io::Result<String> {
    arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()).map_err(io::Error::other)
}
