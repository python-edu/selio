//! Discover installed application launchers, not arbitrary binaries or scripts.
//! Launch through a platform adapter; never interpret search text as a command.
use std::{collections::{HashMap, HashSet}, fs, io, path::{Path, PathBuf}};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone)]
pub struct Application {
    pub name: String,
    pub label: String,
    path: PathBuf,
    id: String,
    #[cfg(windows)]
    packaged: bool,
}

impl Application {
    fn new(name: String, path: PathBuf, id: String) -> Self {
        let name = short_name(&name);
        Self { label: name.clone(), name, path, id, #[cfg(windows)] packaged: false }
    }

    /// The caller can wait in a worker; no command is constructed from user input.
    pub fn launch(&self) -> io::Result<()> {
        #[cfg(windows)]
        if self.packaged { return platform::launch(&self.path); }
        if !self.path.is_file() { return Err(io::Error::other("Application entry no longer exists")); }
        platform::launch(&self.path)
    }
}

/// Prefer recognizable application names, never show a launcher ID or path.
pub(crate) fn short_name(raw: &str) -> String {
    let clean = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean: String = clean.chars().filter(|c| !c.is_control()).collect();
    let bare = clean.strip_suffix(".exe").or_else(|| clean.strip_suffix(".EXE")).unwrap_or(&clean);
    let known = match bare.to_ascii_lowercase().as_str() {
        "google-chrome" | "chrome" | "google chrome" | "com.google.chrome" => "Google Chrome",
        "chromium" | "chromium-browser" | "org.chromium.chromium" => "Chromium",
        "brave" | "brave-browser" | "com.brave.browser" => "Brave",
        "firefox" | "firefox-esr" | "org.mozilla.firefox" => "Firefox",
        "msedge" | "microsoft edge" => "Microsoft Edge",
        "googledrivefs" | "google-drive" | "google drive" | "dysk google" | "com.google.drive" => "Google Drive",
        "proton-mail" | "proton mail" => "Proton Mail",
        "kitty" => "Kitty",
        "windowsterminal" | "wt" | "windows terminal" | "terminal" => "Terminal",
        "powershell" | "pwsh" => "PowerShell",
        "cmd" => "Command Prompt",
        "explorer" => "File Explorer",
        "winword" => "Word",
        "excel" => "Excel",
        "powerpnt" => "PowerPoint",
        "outlook" => "Outlook",
        "notepad" => "Notepad",
        "code" | "visual studio code" => "Visual Studio Code",
        "org.gnome.nautilus" => "Files",
        "org.gnome.terminal" => "Terminal",
        _ => bare,
    };
    compact(known, 48)
}

pub(crate) fn compact(text: &str, max: usize) -> String {
    let mut parts = text.graphemes(true);
    let prefix: String = parts.by_ref().take(max).collect();
    if parts.next().is_some() { format!("{prefix}…") } else { prefix }
}

fn finish(mut apps: Vec<Application>) -> Vec<Application> {
    apps.retain(|app| !app.name.is_empty());
    apps.sort_by(|a,b| crate::natural_cmp(&a.name.to_lowercase(), &b.name.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
    let mut totals = HashMap::new();
    for app in &apps { *totals.entry(app.name.to_lowercase()).or_insert(0usize) += 1; }
    let mut seen = HashMap::new();
    for app in &mut apps {
        let key = app.name.to_lowercase();
        if totals[&key] > 1 {
            let number = seen.entry(key).or_insert(0usize);
            *number += 1;
            app.label = format!("{} ({})", app.name, number);
        }
    }
    apps
}

// Bound traversal to the application directories. Follow file symlinks (e.g.
// Flatpak exports), not directory links/junctions which can escape or cycle.
fn paths(root: &Path, cancelled: &impl Fn() -> bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if cancelled() { break; }
        let Ok(entries) = fs::read_dir(dir) else { continue; };
        for entry in entries.flatten() {
            if cancelled() { break; }
            let Ok(kind) = entry.file_type() else { continue; };
            let path = entry.path();
            if kind.is_dir() {
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    // Directory reparse points include junctions.
                    if entry.metadata().is_ok_and(|m| m.file_attributes() & 0x400 != 0) { continue; }
                }
                stack.push(path);
            } else if kind.is_file() || (kind.is_symlink() && path.is_file()) { out.push(path); }
        }
    }
    out.sort();
    out
}

pub fn discover(cancelled: &impl Fn() -> bool) -> io::Result<Vec<Application>> {
    platform::discover(cancelled).map(finish)
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::{env, process::{Command, Stdio}};

    fn absolute_env(key: &str) -> Option<PathBuf> {
        env::var_os(key).map(PathBuf::from).filter(|p| p.is_absolute())
    }

    fn roots() -> Vec<PathBuf> {
        let home = crate::files::home().ok();
        let data = absolute_env("XDG_DATA_HOME").or_else(|| home.as_ref().map(|p| p.join(".local/share")));
        let mut roots: Vec<_> = data.into_iter().collect();
        let dirs = env::var_os("XDG_DATA_DIRS").filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        roots.extend(env::split_paths(&dirs).filter(|p| p.is_absolute()));
        // Exported launchers are sometimes absent from a minimal WM's XDG_DATA_DIRS.
        // Explicit XDG directories still take precedence.
        if let Some(home) = home { roots.push(home.join(".local/share/flatpak/exports/share")); }
        roots.extend(["/var/lib/flatpak/exports/share", "/var/lib/snapd/desktop"].map(PathBuf::from));
        let mut seen = HashSet::new();
        roots.into_iter().filter(|p| seen.insert(p.clone())).map(|p| p.join("applications")).collect()
    }

    #[cfg(test)]
    fn locale_keys(locale: &str) -> Vec<String> {
        // lang_COUNTRY.ENCODING@MODIFIER -> lang_COUNTRY@MODIFIER, etc.
        let (base, modifier) = locale.split_once('@').map_or((locale, None), |(a,b)| (a,Some(b)));
        let base = base.split('.').next().unwrap_or("");
        let lang = base.split('_').next().unwrap_or("");
        if lang.is_empty() || lang == "C" || lang == "POSIX" { return vec![]; }
        let mut keys = Vec::new();
        if let Some(m) = modifier { keys.push(format!("{base}@{m}")); }
        keys.push(base.to_owned());
        if let Some(m) = modifier { if base != lang { keys.push(format!("{lang}@{m}")); } }
        if base != lang { keys.push(lang.to_owned()); }
        keys
    }

    // Desktop Entry string escaping, not shell escaping.
    fn unescape(value: &str) -> Option<String> {
        let mut out = String::new();
        let mut chars = value.chars();
        while let Some(c) = chars.next() {
            out.push(if c == '\\' { match chars.next()? {
                's' => ' ', 'n' => '\n', 't' => '\t', 'r' => '\r', '\\' => '\\',
                _ => return None,
            } } else { c });
        }
        Some(out)
    }

    fn parse(text: &str, languages: &[String], desktops: &[&str], available: &impl Fn(&str) -> bool) -> Option<String> {
        let mut group = false;
        let mut fields = HashMap::new();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') { group = line == "[Desktop Entry]"; continue; }
            if group && !line.starts_with('#') {
                if let Some((key,value)) = line.split_once('=') { fields.insert(key.trim(), value.trim()); }
            }
        }
        let get = |key: &str| fields.get(key).copied();
        if get("Type") != Some("Application") || get("Hidden") == Some("true") || get("NoDisplay") == Some("true") { return None; }
        let only = get("OnlyShowIn");
        let not = get("NotShowIn");
        let visible = desktops.iter().find_map(|desktop| {
            // The specification disallows the same desktop in both lists.
            // If an entry nevertheless contains both, deny that desktop.
            if not.is_some_and(|list| list.split(';').any(|d| d == *desktop)) { Some(false) }
            else if only.is_some_and(|list| list.split(';').any(|d| d == *desktop)) { Some(true) }
            else { None }
        }).unwrap_or(only.is_none());
        if !visible { return None; }
        if let Some(exec) = get("TryExec") { if !unescape(exec).is_some_and(|p| available(&p)) { return None; } }
        if get("DBusActivatable") != Some("true") && !get("Exec").is_some_and(|s| !s.is_empty()) { return None; }
        // Name is required; localized labels are optional.
        let base = get("Name")?;
        let name = languages.iter().find_map(|locale| fields.get(format!("Name[{locale}]").as_str()).copied()).unwrap_or(base);
        let name = unescape(name)?;
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        (!name.is_empty() && !name.chars().any(char::is_control)).then_some(name)
    }

    fn discover_in(roots: &[PathBuf], languages: &[String], desktops: &[&str], available: &impl Fn(&str) -> bool, cancelled: &impl Fn() -> bool) -> Vec<Application> {
        let mut seen = HashSet::new();
        let mut apps = Vec::new();
        for root in roots {
            for path in paths(root, cancelled) {
                if cancelled() { return apps; }
                if path.extension().and_then(|s| s.to_str()) != Some("desktop") { continue; }
                let Some(id) = path.strip_prefix(root).ok().and_then(|p| p.to_str()).map(|s| s.replace('/', "-")) else { continue; };
                // The first ID wins even if Hidden/NoDisplay or invalid.
                if !seen.insert(id.clone()) { continue; }
                let Ok(meta) = path.metadata() else { continue; };
                if meta.len() > 1024 * 1024 { continue; }
                let Ok(text) = fs::read_to_string(&path) else { continue; };
                if let Some(name) = parse(&text, languages, desktops, available) {
                    apps.push(Application::new(name, path, id));
                }
            }
        }
        apps
    }

    pub(super) fn discover(cancelled: &impl Fn() -> bool) -> io::Result<Vec<Application>> {
        let desktop = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let desktops: Vec<_> = desktop.split(':').filter(|s| !s.is_empty()).collect();
        Ok(discover_in(&roots(), &[], &desktops, &crate::config::available, cancelled))
    }

    pub(super) fn launch(path: &Path) -> io::Result<()> {
        // GIO applies the desktop-entry Exec/field-code, Terminal and D-Bus
        // semantics. It is not tied to a window manager or compositor.
        let status = Command::new("gio").arg("launch").arg(path)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()
            .map_err(|e| if e.kind() == io::ErrorKind::NotFound { io::Error::other("Application launcher gio is missing (libglib2.0-bin on Debian)") }
                else { io::Error::other("Cannot start application launcher") })?;
        if status.success() { Ok(()) } else { Err(io::Error::other("System application launch failed")) }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn desktop_metadata_and_locale() {
            let locale = locale_keys("pl_PL.UTF-8@variant");
            assert_eq!(locale, ["pl_PL@variant", "pl_PL", "pl@variant", "pl"]);
            let text = "[Desktop Entry]\nType=Application\nName=English\nName[pl]=Polski\\sEdytor\nExec=editor %U\nTryExec=editor\nOnlyShowIn=i3;GNOME;\n[Desktop Action Other]\nName=Wrong\n";
            assert_eq!(parse(text,&locale,&["i3"],&|p| p == "editor").as_deref(), Some("Polski Edytor"));
            assert!(parse(text,&locale,&["KDE"],&|_| true).is_none());
            assert!(parse(text,&locale,&["i3"],&|_| false).is_none());
            for flag in ["Hidden=true", "NoDisplay=true", "NotShowIn=i3;"] {
                let t = text.replace("[Desktop Action Other]", &format!("{flag}\n[Desktop Action Other]"));
                assert!(parse(&t,&locale,&["i3"],&|_| true).is_none());
            }
        }
        #[test]
        fn desktop_visibility_respects_session_order() {
            let text = "[Desktop Entry]\nType=Application\nName=Example\nExec=editor\nOnlyShowIn=i3;\nNotShowIn=KDE;\n";
            assert!(parse(text,&[],&["i3","KDE"],&|_| true).is_some());
            assert!(parse(text,&[],&["KDE","i3"],&|_| true).is_none());
            let conflict = text.replace("NotShowIn=KDE;", "NotShowIn=i3;");
            assert!(parse(&conflict,&[],&["i3"],&|_| true).is_none());
        }
        #[test]
        fn precedence_and_stable_identity() {
            let dir = tempfile::tempdir().unwrap();
            let user = dir.path().join("user");
            let system = dir.path().join("system");
            fs::create_dir_all(user.join("nested")).unwrap();
            fs::create_dir_all(&system).unwrap();
            let entry = |name| format!("[Desktop Entry]\nType=Application\nName={name}\nExec=editor\n");
            fs::write(user.join("nested/editor.desktop"), entry("User editor")).unwrap();
            fs::write(system.join("nested-editor.desktop"), entry("System editor")).unwrap();
            fs::write(user.join("hidden.desktop"), "[Desktop Entry]\nHidden=true\n").unwrap();
            fs::write(system.join("hidden.desktop"), entry("Hidden system")).unwrap();
            fs::write(system.join("another.desktop"), entry("User editor")).unwrap();
            let apps = finish(discover_in(&[user,system],&[],&[],&|_| true,&|| false));
            assert_eq!(apps.len(),2);
            assert!(apps.iter().all(|app| app.name == "User editor"));
            assert_ne!(apps[0].label,apps[1].label);
            assert!(apps.iter().any(|app| app.id == "nested-editor.desktop"));
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{env, ffi::c_void, os::windows::{ffi::OsStrExt, process::CommandExt}, process::{Command, Stdio}};

    fn discover_in(roots: &[PathBuf], cancelled: &impl Fn() -> bool) -> Vec<Application> {
        let mut apps = Vec::new();
        let mut seen = HashSet::new();
        for root in roots {
            if !root.is_absolute() { continue; }
            for path in paths(root, cancelled) {
                if cancelled() { return apps; }
                if !path.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("lnk")) { continue; }
                let Some(id) = path.strip_prefix(root).ok().and_then(|p| p.to_str()) else { continue; };
                let id = id.to_owned();
                if !seen.insert(id.to_lowercase()) { continue; }
                let Some(name) = path.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty() && !s.chars().any(char::is_control)) else { continue; };
                apps.push(Application::new(name.to_owned(), path, id));
            }
        }
        apps
    }

    pub(super) fn discover(cancelled: &impl Fn() -> bool) -> io::Result<Vec<Application>> {
        let roots: Vec<_> = ["APPDATA", "PROGRAMDATA"].into_iter().filter_map(env::var_os)
            .map(|p| PathBuf::from(p).join("Microsoft/Windows/Start Menu/Programs")).collect();
        let mut apps = discover_in(&roots, cancelled);
        if !cancelled() {
            apps.extend(packaged_apps(cancelled));
        }
        Ok(apps)
    }

    // Get-StartApps includes packaged applications without a .lnk file. Only
    // accept package-family!application identities, never arbitrary commands.
    fn parse_packaged(text: &str) -> Vec<Application> {
        let mut seen = HashSet::new();
        text.lines().filter_map(|line| {
            let (id, name) = line.split_once('\t')?;
            let (family, app) = id.split_once('!')?;
            if !family.contains('_') || family.is_empty() || app.is_empty()
                || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-!".contains(&b))
                || app.contains('!') || !seen.insert(id.to_ascii_lowercase()) { return None; }
            let name = name.trim();
            if name.is_empty() || name.chars().any(char::is_control) { return None; }
            let mut item = Application::new(name.to_owned(), PathBuf::from(format!(r"shell:AppsFolder\{id}")), id.to_owned());
            item.packaged = true;
            Some(item)
        }).collect()
    }

    fn packaged_apps(cancelled: &impl Fn() -> bool) -> Vec<Application> {
        let Some(root) = env::var_os("SystemRoot").map(PathBuf::from).filter(|p| p.is_absolute()) else { return vec![]; };
        let exe = root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        // A fixed script, no query or output ever evaluated as PowerShell.
        let script = r#"$ErrorActionPreference = 'Stop'; [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); Get-StartApps | ForEach-Object { if ($_.AppID -like '*!*') { [Console]::WriteLine(('{0}' + [char]9 + '{1}') -f $_.AppID, $_.Name) } }"#;
        let Ok(output) = Command::new(exe).args(["-NoProfile", "-NonInteractive", "-Command", script])
            .creation_flags(0x08000000).stdin(Stdio::null()).stderr(Stdio::null()).output() else { return vec![]; };
        if cancelled() || !output.status.success() { return vec![]; }
        let Ok(text) = String::from_utf8(output.stdout) else { return vec![]; };
        parse_packaged(&text)
    }

    #[cfg(test)]
    #[test]
    fn packaged_identity_is_not_a_command() {
        let apps = parse_packaged("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App\tTerminal\nMicrosoft.WindowsTerminal_8wekyb3d8bbwe!App\tDuplicate\ncmd.exe\tCommand\nA_B!App;bad\tBad\n");
        assert_eq!(apps.len(), 1);
        assert!(apps[0].packaged);
        assert_eq!(apps[0].name, "Terminal");
        assert_eq!(apps[0].path, PathBuf::from(r"shell:AppsFolder\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"));
    }

    #[cfg(test)]
    #[test]
    fn start_menu_shortcut_precedence_and_filter() {
        let temp = tempfile::tempdir().unwrap();
        let user = temp.path().join("user");
        let system = temp.path().join("system");
        fs::create_dir_all(user.join("Group")).unwrap();
        fs::create_dir_all(system.join("group")).unwrap();
        fs::write(user.join("Group/Editor.lnk"), "").unwrap();
        fs::write(system.join("group/editor.LNK"), "").unwrap();
        fs::write(system.join("other.lnk"), "").unwrap();
        fs::write(system.join("not-an-app.exe"), "").unwrap();
        let apps = discover_in(&[user.clone(), system], &|| false);
        assert_eq!(apps.len(), 2);
        assert!(apps.iter().any(|app| app.path == user.join("Group/Editor.lnk")));
    }

    pub(super) fn launch(path: &Path) -> io::Result<()> {
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(hwnd: *mut c_void, operation: *const u16, file: *const u16,
                parameters: *const u16, directory: *const u16, show: i32) -> isize;
        }
        #[link(name = "ole32")]
        extern "system" {
            fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
            fn CoUninitialize();
        }
        let file: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let open: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
        let null = std::ptr::null();
        // This runs on a dedicated worker, initialize COM STA for Shell extensions.
        let hr = unsafe { CoInitializeEx(std::ptr::null_mut(), 2) };
        if hr < 0 { return Err(io::Error::other("Cannot initialize application launcher")); }
        let result = unsafe { ShellExecuteW(std::ptr::null_mut(), open.as_ptr(), file.as_ptr(), null, null, 1) };
        unsafe { CoUninitialize(); }
        if result > 32 { Ok(()) } else { Err(io::Error::other("System application launch failed")) }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use super::*;
    pub(super) fn discover(_: &impl Fn() -> bool) -> io::Result<Vec<Application>> { Err(io::Error::other("Application discovery unsupported")) }
    pub(super) fn launch(_: &Path) -> io::Result<()> { Err(io::Error::other("Application launch unsupported")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_names_do_not_show_internal_launcher_ids() {
        assert_eq!(short_name("Dysk Google"), "Google Drive");
        assert_eq!(short_name("Brave-browser"), "Brave");
        assert_eq!(short_name("WindowsTerminal.exe"), "Terminal");
        let apps = finish(vec![
            Application::new("Google Drive".into(), PathBuf::from("a"), "long.internal.id.1".into()),
            Application::new("Google Drive".into(), PathBuf::from("b"), "long.internal.id.2".into()),
        ]);
        assert_eq!(apps[0].label, "Google Drive (1)");
        assert_eq!(apps[1].label, "Google Drive (2)");
        assert_eq!(compact("aść", 2), "aś…");
    }
    #[test]
    fn search_keeps_duplicate_names_as_distinct_targets() {
        let apps = finish(vec![
            Application::new("Example Editor".into(), PathBuf::from("a"), "a".into()),
            Application::new("Example Editor".into(), PathBuf::from("b"), "b".into()),
            Application::new("Other".into(), PathBuf::from("c"), "c".into()),
        ]);
        let settings = crate::search::settings("[search]\nmode = 'exact'", crate::search::Profile::Selector).unwrap();
        let query = crate::search::compile("Example Editor", settings).unwrap();
        let result = query.search(apps.iter().map(|app| app.name.as_str()), &std::sync::atomic::AtomicBool::new(false)).unwrap();
        assert_eq!(result.total_matches, 2);
        let mut ids: Vec<_> = result.hits.iter().map(|hit| apps[hit.index].id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, ["a", "b"]);
    }
    #[test]
    fn missing_launcher_returns_error_without_executing() {
        let dir = tempfile::tempdir().unwrap();
        let app = Application::new("Example".into(), dir.path().join("not-present"), "example".into());
        assert!(app.launch().is_err());
    }
}
