mod gui;
mod diagnostic;
mod update;

use std::{env, io};

fn run() -> io::Result<()> {
    // Pick is a synchronous caller protocol. Never detach it or redirect
    // stdout: the invoking application is waiting for its selected paths.
    let native: Vec<_> = env::args_os().skip(1).collect();
    // Private OpenSSH helper protocol, before normal launcher dispatch.
    if let Some(guard) = env::var_os("SELIO_ASKPASS_GUARD") {
        let [prompt] = native.as_slice() else { return Err(io::Error::other("Invalid SSH authentication request")); };
        // Never answer trust/confirmation or informational requests.
        if env::var_os("SSH_ASKPASS_PROMPT").is_some_and(|p| !p.is_empty()) {
            return Err(io::Error::other("Unsupported SSH prompt"));
        }
        let deadline = env::var("SELIO_ASKPASS_DEADLINE").ok().and_then(|v| v.parse::<u64>().ok())
            .ok_or_else(|| io::Error::other("Missing authentication deadline"))?;
        return gui::open_ssh_askpass(&prompt.to_string_lossy(), guard.into(), deadline);
    }

    if native.first().is_some_and(|s| s == "pick") {
        let mut multiple = true;
        let mut rest = &native[1..];
        if rest.first().is_some_and(|s| s == "--single") { multiple = false; rest = &rest[1..]; }
        if rest.first().is_some_and(|s| s == "--") { rest = &rest[1..]; }
        let root = match rest {
            [] => env::current_dir()?,
            [root] => std::fs::canonicalize(root)?,
            _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, "Usage: selio pick [--single] [DIRECTORY]")),
        };
        if !root.is_dir() { return Err(io::Error::new(io::ErrorKind::InvalidInput, "Pick requires a directory")); }
        return gui::open_pick(root, multiple);
    }
    let mut args: Vec<String> = env::args().skip(1).collect();
    if matches!(args.as_slice(), [flag] if flag=="--daily-password-pull") {return gui::daily_password_pull();}
    if matches!(args.as_slice(), [flag] if flag=="--initialize-password-defaults") {
        #[cfg(feature="password-edit")]
        if selio::config::available("gopass") {
            let manager=selio::pass::Manager::selected()?;
            manager.initialize_password_defaults().inspect_err(|_| {
                eprintln!("Cannot verify Gopass manual-sync defaults; check Passwords / Settings / Manager");
            })?;
        }
        return Ok(());
    }
    if let [flag, text] = args.as_slice() {
        if flag == "--clipboard-owner" { return selio::clipboard::owner(text == "secret"); }
    }
    if let [flag, manager, entry] = args.as_slice() {
        if flag == "--password-copy" {
            let backend = match manager.as_str() {
                "pass" => selio::pass::Manager::Pass(selio::pass::store_path()?),
                "gopass" => selio::pass::Manager::Gopass,
                _ => return Err(io::Error::other("Unknown password manager")),
            };
            return backend.decrypt_and_copy(entry);
        }
    }
    if let [set, key, mode] = args.as_slice() {
        if set == "set" && key == "global_file_chooser" {
            return selio::config::save_global_file_chooser(mode).inspect_err(|e| eprintln!("{e}"));
        }
    }
    if let [set, key] = args.as_slice() {
        if set == "set" && key == "global_file_chooser" {
            println!("{}", selio::config::global_file_chooser()?);
            return Ok(());
        }
    }
    let foreground = args.first().is_some_and(|arg| arg == "--foreground");
    if foreground { args.remove(0); }
    let graphical = match args.as_slice() {
        [] => true,
        [mode] => matches!(mode.as_str(), "pass" | "files" | "apps" | "windows") || cfg!(windows) && mode == "pick-clipboard",
        [mode, _] => mode == "files",
        _ => false,
    };
    if graphical && !foreground {
        // Validate an explicit scope before returning control to the shell.
        if let [mode, root] = args.as_slice() {
            if mode == "files" { std::fs::canonicalize(root)?; }
        }
        let mut command = std::process::Command::new(env::current_exe()?);
        command.arg("--foreground").args(&args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // Detach from the shell's terminal and job-control session.
            // SAFETY: setsid is async-signal-safe and no allocation is needed.
            unsafe { command.pre_exec(|| {
                if libc::setsid() == -1 { return Err(io::Error::last_os_error()); }
                Ok(())
            }); }
        }
        command.spawn()?;
        return Ok(());
    }
    match args.as_slice() {
        [flag, status, version] if flag == "--update-result" && foreground => gui::open_update_result(status, version)?,
        [] => gui::open(false, None)?,
        [mode] if mode == "pass" => gui::open(true, None)?,
        [mode] if mode == "apps" => gui::open_applications()?,
        [mode] if mode == "windows" => gui::open_windows()?,
        #[cfg(windows)]
        [mode] if mode == "pick-clipboard" => gui::open_pick_clipboard()?,
        [mode] if mode == "files" => gui::open(false, Some(env::current_dir()?))?,
        [mode, root] if mode == "files" => gui::open(false, Some(std::fs::canonicalize(root)?))?,
        [mode, action] if mode == "pass" && action == "list" => {
            for entry in selio::pass::Manager::selected()?.entries()? { println!("{entry}"); }
        }
        [mode, action, query] if mode == "pass" && action == "search" => {
            let settings = selio::config::password_search_settings()?;
            let compiled = selio::search::compile(query, settings).map_err(|_| io::Error::other("Invalid search query"))?;
            let corpus = selio::search::CandidateCorpus::new(selio::pass::Manager::selected()?.entries()?);
            let cancel = std::sync::atomic::AtomicBool::new(false);
            let (mut result, _) = corpus.search(&compiled, &cancel).map_err(|_| io::Error::other("Search cancelled"))?;
            // CLI emits all matches, not only the configured GUI result limit.
            loop {
                let Some(last) = result.hits.last().map(|h| h.index) else { break; };
                for hit in &result.hits { println!("{}", hit.value); }
                if result.hits.len() >= result.total_matches || result.hits.len() < settings.limit { break; }
                let Some((next, _)) = corpus.search_page_after(&compiled, &cancel, last)
                    .map_err(|_| io::Error::other("Search cancelled"))? else { return Err(io::Error::other("Invalid search page")); };
                result = next;
            }
        }
        [mode, action, entry] if mode == "pass" && action == "copy" => {
            selio::pass::Manager::selected()?.copy(entry)?;
        }
        _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, "Usage: selio | selio pick [--single] [DIRECTORY] | selio apps | selio windows | selio files [DIRECTORY] | selio pass | selio pass list | selio pass search QUERY | selio pass copy ENTRY")),
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() { if env::var_os("SELIO_ASKPASS_GUARD").is_none() { diagnostic::record("Startup or command failed", Some(error.kind())); } std::process::exit(1); }
}
