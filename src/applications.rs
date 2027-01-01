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
    #[cfg(windows)]
    alias: bool,
}

impl Application {
    fn new(name: String, path: PathBuf, id: String) -> Self {
        let name = short_name(&name);
        Self { label: name.clone(), name, path, id, #[cfg(windows)] packaged: false, #[cfg(windows)] alias: false }
    }

    /// Stable identity across incremental discovery, independent of sorted labels.
    pub fn same_identity(&self, other:&Self) -> bool {
        self.id == other.id && self.path == other.path
    }

    /// The caller can wait in a worker; no command is constructed from user input.
    pub fn launch(&self) -> io::Result<()> {
        #[cfg(windows)]
        if self.packaged { return platform::launch_packaged(&self.id, &self.path); }
        #[cfg(windows)]
        if self.alias { return platform::launch_alias(&self.path); }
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
    #[cfg(windows)]
    for app in &mut apps { app.label = compact(&app.name, 32); }
    let mut totals = HashMap::new();
    for app in &apps { *totals.entry(app.label.to_lowercase()).or_insert(0usize) += 1; }
    let mut seen = HashMap::new();
    for app in &mut apps {
        let key = app.label.to_lowercase();
        if totals[&key] > 1 {
            let number = seen.entry(key).or_insert(0usize);
            *number += 1;
            app.label = format!("{} ({})", app.label, number);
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
    discover_progressive(cancelled, |_| {})
}

/// Publish a local catalogue before slower platform enumeration completes.
/// Snapshots are complete replacements, not appended result rows.
pub fn discover_progressive(cancelled: &impl Fn() -> bool, mut publish: impl FnMut(Vec<Application>)) -> io::Result<Vec<Application>> {
    #[cfg(windows)]
    { platform::discover_progressive(cancelled, &mut |apps| publish(finish(apps))).map(finish) }
    #[cfg(not(windows))]
    { let _ = &mut publish; platform::discover(cancelled).map(finish) }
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
    use std::{env, ffi::c_void, io::{Read, Seek, SeekFrom}, os::windows::{ffi::OsStrExt, process::CommandExt},
        process::{Command, Stdio}, time::{Duration, Instant}};

    fn windows_name(name: &str) -> Option<String> {
        let name = name.trim();
        let lower = name.to_ascii_lowercase();
        if name.is_empty() || name.chars().any(char::is_control) { return None; }
        // The vendor installs administrative action links alongside apps.
        // Leave genuine system utilities and special launch modes available.
        if (lower.starts_with("add a new ") || lower.starts_with("remove a "))
            && lower.contains("virtual network adapter") { return None; }
        if lower == "tco certified" || lower.starts_with("uninstall ") { return None; }
        for (prefix, suffix) in [
            ("Developer Command Prompt for VS ", "Command Prompt"),
            ("Developer PowerShell for VS ", "PowerShell"),
        ] {
            if let Some(version) = name.strip_prefix(prefix) {
                return Some(format!("VS {version} {suffix}"));
            }
        }
        Some(name.to_owned())
    }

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
                let Some(name) = path.file_stem().and_then(|s| s.to_str()).and_then(windows_name) else { continue; };
                apps.push(Application::new(name, path, id));
            }
        }
        apps
    }

    pub(super) fn discover_progressive(cancelled: &impl Fn() -> bool, publish: &mut impl FnMut(Vec<Application>)) -> io::Result<Vec<Application>> {
        let roots: Vec<_> = ["APPDATA", "PROGRAMDATA"].into_iter().filter_map(env::var_os)
            .map(|p| PathBuf::from(p).join("Microsoft/Windows/Start Menu/Programs")).collect();
        let apps = discover_in(&roots, cancelled);
        Ok(complete_catalogue(apps,cancelled,publish,||packaged_apps(cancelled),add_terminal_alias))
    }

    fn complete_catalogue(mut apps:Vec<Application>, cancelled:&impl Fn()->bool,
        publish:&mut impl FnMut(Vec<Application>), packaged:impl FnOnce()->Vec<Application>,
        add_alias:impl Fn(&mut Vec<Application>))->Vec<Application> {
        if cancelled() {return apps;}
        let mut local=apps.clone();
        add_alias(&mut local);
        // No PowerShell process or network operation is needed to search or
        // launch Start Menu shortcuts and the Terminal execution alias.
        publish(local);
        if !cancelled() {
            apps.extend(packaged());
            if !cancelled() {add_alias(&mut apps);}
        }
        apps
    }

    fn add_terminal_alias(apps:&mut Vec<Application>) {
        if !apps.iter().any(|a| a.name.eq_ignore_ascii_case("Terminal")) {
            if let Some(path) = terminal_alias() {
                let mut item = Application::new("Terminal".into(), path, "Windows Terminal execution alias".into());
                item.alias = true;
                apps.push(item);
            }
        }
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
                || app.contains('!') { return None; }
            let name = name.trim();
            if name.is_empty() || name.chars().any(char::is_control) { return None; }
            let family_lower = family.to_ascii_lowercase();
            let name = if family_lower.starts_with("microsoft.windowsterminalpreview_") { "Terminal Preview" }
                else if family_lower.starts_with("microsoft.windowsterminal_") { "Terminal" }
                else { name };
            let name = windows_name(name)?;
            if !seen.insert(id.to_ascii_lowercase()) { return None; }
            let mut item = Application::new(name, PathBuf::from(format!(r"shell:AppsFolder\{id}")), id.to_owned());
            item.packaged = true;
            Some(item)
        }).collect()
    }

    // The enabled app-execution alias is a real per-user entry, not a
    // guessed executable from the query or a PATH search.
    fn terminal_alias() -> Option<PathBuf> {
        let path = PathBuf::from(env::var_os("LOCALAPPDATA")?).join(r"Microsoft\WindowsApps\wt.exe");
        if !path.is_absolute() { return None; }
        let metadata = fs::symlink_metadata(&path).ok()?;
        (!metadata.is_dir()).then_some(path)
    }

    // PowerShell expects UTF-16LE Base64 for EncodedCommand. This transports
    // a fixed multiline script without Windows command-line quote parsing.
    fn encoded_command(script: &str) -> String {
        const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let data: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut encoded = String::new();
        for group in data.chunks(3) {
            let a = group[0];
            let b = group.get(1).copied().unwrap_or(0);
            let c = group.get(2).copied().unwrap_or(0);
            encoded.push(ALPHABET[(a >> 2) as usize] as char);
            encoded.push(ALPHABET[(((a & 3) << 4) | (b >> 4)) as usize] as char);
            encoded.push(if group.len() > 1 { ALPHABET[(((b & 15) << 2) | (c >> 6)) as usize] as char } else { '=' });
            encoded.push(if group.len() > 2 { ALPHABET[(c & 63) as usize] as char } else { '=' });
        }
        encoded
    }

    fn packaged_apps(cancelled: &impl Fn() -> bool) -> Vec<Application> {
        let Some(root) = env::var_os("SystemRoot").map(PathBuf::from).filter(|p| p.is_absolute()) else { return vec![]; };
        let exe = root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        // Fixed script only. Write each ID and name with a single argument;
        // avoid PowerShell's method-call comma/format-operator ambiguity.
        // Query independent catalogues so a missing module does not hide apps.
        let script = r#"
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$ErrorActionPreference = 'Stop'
function Emit([string]$id, [string]$name) {
    if ($id -like '*!*' -and -not [string]::IsNullOrWhiteSpace($name)) {
        [Console]::WriteLine($id + [char]9 + $name)
    }
}
try {
    Get-StartApps | ForEach-Object { Emit ([string]$_.AppID) ([string]$_.Name) }
} catch {}
try {
    $shell = New-Object -ComObject Shell.Application
    $folder = $shell.Namespace('shell:AppsFolder')
    if ($null -ne $folder) {
        foreach ($item in $folder.Items()) {
            try {
                $id = [string]$item.ExtendedProperty('System.AppUserModel.ID')
                if ($id -notlike '*!*') { $id = [string]$item.Path }
                Emit $id ([string]$item.Name)
            } catch {}
        }
    }
} catch {}
try {
    Get-AppxPackage -Name 'Microsoft.WindowsTerminal*' | ForEach-Object {
        $pkg = $_
        $manifest = Get-AppxPackageManifest -Package $pkg.PackageFullName
        foreach ($app in $manifest.Package.Applications.Application) {
            if ($app.Id -eq 'App') {
                $name = if ($pkg.Name -like '*Preview*') { 'Terminal Preview' } else { 'Terminal' }
                Emit ($pkg.PackageFamilyName + '!' + $app.Id) $name
            }
        }
    }
} catch {}
"#;
        // A temporary stdout file avoids pipe deadlock and allows us to keep
        // partial results when a catalogue stalls. Never block GUI shutdown.
        let Ok(mut output) = tempfile::tempfile() else { return vec![]; };
        let Ok(stdout) = output.try_clone() else { return vec![]; };
        let encoded = encoded_command(script);
        let Ok(mut child) = Command::new(exe).args(["-NoProfile", "-NonInteractive", "-STA", "-EncodedCommand", &encoded])
            .creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::from(stdout)).stderr(Stdio::null()).spawn() else { return vec![]; };
        let started = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if !cancelled() && started.elapsed() < Duration::from_secs(8) => std::thread::sleep(Duration::from_millis(40)),
                _ => { let _ = child.kill(); let _ = child.wait(); break; }
            }
        }
        if cancelled() || output.seek(SeekFrom::Start(0)).is_err() { return vec![]; }
        let mut bytes = Vec::new();
        if output.take(4 * 1024 * 1024).read_to_end(&mut bytes).is_err() { return vec![]; }
        let text = String::from_utf8_lossy(&bytes);
        parse_packaged(text.trim_start_matches('\u{feff}'))
    }

    pub(super) fn launch_alias(path: &Path) -> io::Result<()> {
        // CreateProcess resolves the registered app execution alias; do not
        // use cmd.exe or interpolate an executable name from search input.
        Command::new(path).creation_flags(0x08000000).spawn()
            .map(|_| ()).map_err(|_| io::Error::other("Terminal execution alias could not start"))
    }

    // ActivationManager is the documented AUMID activation interface. Use a
    // local server because the picker exits after launch acceptance.
    #[repr(C)]
    struct Guid { a: u32, b: u16, c: u16, d: [u8; 8] }
    #[repr(C)]
    struct ActivationObject { vtable: *const ActivationVtable }
    #[repr(C)]
    struct ActivationVtable {
        query_interface: extern "system" fn(*mut ActivationObject, *const Guid, *mut *mut c_void) -> i32,
        add_ref: extern "system" fn(*mut ActivationObject) -> u32,
        release: extern "system" fn(*mut ActivationObject) -> u32,
        activate: extern "system" fn(*mut ActivationObject, *const u16, *const u16, u32, *mut u32) -> i32,
    }

    fn activate_aumid(id: &str) -> io::Result<()> {
        #[link(name = "ole32")]
        extern "system" {
            fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
            fn CoCreateInstance(clsid: *const Guid, outer: *mut c_void, context: u32,
                iid: *const Guid, object: *mut *mut c_void) -> i32;
            fn CoUninitialize();
        }
        const CLSID: Guid = Guid { a: 0x45ba127d, b: 0x10a8, c: 0x46ea, d: [0x8a,0xb7,0x56,0xea,0x90,0x78,0x94,0x3c] };
        const IID: Guid = Guid { a: 0x2e941141, b: 0x7f97, c: 0x4756, d: [0xba,0x1d,0x9d,0xec,0xde,0x89,0x4a,0x3d] };
        let id: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
        if unsafe { CoInitializeEx(std::ptr::null_mut(), 2) } < 0 { return Err(io::Error::other("Cannot initialize app activation")); }
        let mut object = std::ptr::null_mut();
        let hr = unsafe { CoCreateInstance(&CLSID, std::ptr::null_mut(), 4, &IID, &mut object) };
        let result = if hr >= 0 && !object.is_null() {
            let object: *mut ActivationObject = object.cast();
            let vtable = unsafe { &*(*object).vtable };
            let mut pid = 0;
            let status = (vtable.activate)(object, id.as_ptr(), std::ptr::null(), 2, &mut pid); // AO_NOERRORUI
            (vtable.release)(object);
            status >= 0
        } else { false };
        unsafe { CoUninitialize(); }
        if result { Ok(()) } else { Err(io::Error::other("Windows did not activate the packaged application")) }
    }

    pub(super) fn launch_packaged(id: &str, path: &Path) -> io::Result<()> {
        // Prefer the registered identity. Retain the shell namespace and
        // verified Terminal execution alias as fallbacks.
        if activate_aumid(id).is_ok() { return Ok(()); }
        match launch(path) {
            Ok(()) => Ok(()),
            Err(error) if id.to_ascii_lowercase().starts_with("microsoft.windowsterminal_") => {
                if let Some(alias) = terminal_alias() { launch_alias(&alias) } else { Err(error) }
            }
            Err(error) => Err(error),
        }
    }

    #[cfg(test)]
    #[test]
    fn powershell_command_encoding_is_utf16le() {
        assert_eq!(encoded_command("A"), "QQA=");
        assert_eq!(encoded_command("AB"), "QQBCAA==");
        assert_eq!(encoded_command("ABC"), "QQBCAEMA");
    }

    #[cfg(test)]
    #[test]
    fn local_catalogue_is_published_before_slow_packaged_discovery() {
        use std::cell::Cell;
        let published=Cell::new(false);
        let classic=Application::new("Editor".into(),"Editor.lnk".into(),"Editor.lnk".into());
        let final_apps=complete_catalogue(vec![classic.clone()],&||false,
            &mut |apps| {
                assert_eq!(apps.len(),1);
                assert!(apps[0].same_identity(&classic));
                published.set(true);
            }, || {
                assert!(published.get());
                parse_packaged("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App\tTerminal")
            }, |_| {});
        assert_eq!(final_apps.len(),2);
        assert!(final_apps[0].same_identity(&classic));
        let stopped=Cell::new(false);
        let _=complete_catalogue(vec![classic],&||stopped.get(),&mut |_|stopped.set(true),
            ||panic!("cancelled discovery must not start PowerShell"), |_|{});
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
    fn windows_actions_are_not_application_names() {
        assert_eq!(windows_name("Add a new dco-win virtual network adapter"), None);
        assert_eq!(windows_name("Add a new TAP-Windows6 virtual network adapter"), None);
        assert_eq!(windows_name("Developer PowerShell for VS 2022").as_deref(), Some("VS 2022 PowerShell"));
        assert_eq!(windows_name("Computer Management").as_deref(), Some("Computer Management"));
        let apps = parse_packaged("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App\tLocalized name\nMicrosoft.WindowsTerminal_8wekyb3d8bbwe!App\tTerminal\nMicrosoft.WindowsTerminalPreview_8wekyb3d8bbwe!App\tPreview");
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].name, "Terminal");
        assert_eq!(apps[1].name, "Terminal Preview");
        let list = finish(vec![Application::new("A very long application name for display purposes".into(),PathBuf::from("a"),"a".into())]);
        assert!(list[0].label.ends_with('…'));
        assert!(list[0].name.len() > list[0].label.chars().count());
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
