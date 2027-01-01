//! Persistent editor settings.
use std::{io, path::{Path, PathBuf}};

const TEMPLATE: &str = "# Selio configuration\n# Editor command and arguments; empty means system default.\n# editor = []\n\n# Include hidden files.\n# hidden_files = false\n\n# Include hidden directories.\n# hidden_directories = false\n";

const DEFAULT_EXCLUSIONS: &[&str] = &[".git", "target", "node_modules", "__pycache__", ".env", "env", ".venv", "venv", ".cache", ".Trash", "$Recycle.Bin", "System Volume Information"];
fn exclusion_slot() -> String { format!("# excluded_directories = {}", exclusion_array(&defaults())) }
fn defaults() -> Vec<String> { DEFAULT_EXCLUSIONS.iter().map(|s| s.to_string()).collect() }
fn exclusion_array(names: &[String]) -> toml_edit::Array {
    let mut array = toml_edit::Array::new();
    for name in names { array.push(name.as_str()); }
    array
}
fn exclusion_template(text: &str) -> io::Result<String> {
    let doc = parse(text)?;
    let mut result = text.lines().map(|line| if line.trim_start().starts_with("# excluded_directories =") { exclusion_slot() } else if line.trim() == "# use_exclusions = false" { "# use_exclusions = true".into() } else { line.to_owned() }).collect::<Vec<_>>().join("\n") + "\n";
    if !doc.contains_key("excluded_directories") && !result.lines().any(|l| l.trim() == exclusion_slot()) {
        result = format!("{result}\n# Directory names excluded at every nesting level.\n{}\n", exclusion_slot());
    }
    if !doc.contains_key("use_exclusions") && !result.lines().any(|l| l.trim() == "# use_exclusions = true") {
        result = format!("{result}\n# Enable directory exclusions.\n# use_exclusions = true\n");
    }
    if !doc.contains_key("global_file_chooser") && !result.lines().any(|l| l.trim_start().starts_with("# global_file_chooser =")) {
        result.push_str("\n# Global file chooser (apply via Set or CLI, not by editing this line).\n# global_file_chooser = \"system\"\n");
    }
    if !doc.contains_key("password_manager") && !result.lines().any(|l| l.trim() == "# password_manager = \"auto\"") {
        result.push_str("\n# Password manager: auto, pass, gopass.\n# password_manager = \"auto\"\n");
    }
    #[cfg(feature = "password-edit")]
    let mut result = result.replace("# password_fields = [\"password\", \"user\", \"url\", \"notes\", \"email\"]", "# password_fields = [\"password\", \"user\", \"email\", \"url\", \"token\", \"notes\"]");
    #[cfg(feature = "password-edit")]
    if !doc.contains_key("password_fields") && !result.lines().any(|l| l.trim_start().starts_with("# password_fields =")) {
        result.push_str("\n# Independent password entry names.\n# password_fields = [\"password\", \"user\", \"email\", \"url\", \"token\", \"notes\"]\n");
    }
    if !doc.contains_key("gui_scale") && !result.lines().any(|l| l.trim_start().starts_with("# gui_scale =")) {
        result.push_str("\n# GUI scale multiplier (Linux default 0.85, Windows 1.0). Restart Selio after changing.\n# gui_scale = 1.0\n");
    }
    if !doc.contains_key("update_source") && !result.lines().any(|l| l.trim_start().starts_with("# update_source =")) {
        result.push_str("\n# Update distribution base URL (manual check only).\n# update_source = \"http://software.lan/selio\"\n");
    }
    if !doc.contains_key("search") && !result.lines().any(|l| l.trim() == "# [search]") {
        result.push_str("\n# Search (restart the mode after editing; Passwords always uses terms).\n# [search]\n# mode = \"smart\" # smart, exact, prefix, substring, terms, fuzzy, regex, typo\n# case = \"adaptive\" # adaptive, insensitive, sensitive, smart\n");
    }
    if !doc.contains_key("shortcuts") && !result.lines().any(|l| l.trim() == "# [shortcuts.files]") {
        result.push_str("\n# Context-specific keyboard shortcuts (restart Selio after editing).\n# [shortcuts.files]\n# locations = \"Ctrl+D\"\n# parent = \"Alt+Up\"\n# open_system = \"Alt+Enter\"\n# copy_path = \"Ctrl+C\"\n# [shortcuts.passwords]\n# delete = \"Ctrl+D\"\n# [shortcuts.password_editor]\n# generate = \"Ctrl+G\"\n# [shortcuts.notes]\n# save = \"Ctrl+S\"\n");
    }
    Ok(result)
}
/// GUI-only shortcut overrides. The GUI validates bindings against its contexts.
pub fn shortcut_config() -> io::Result<Option<toml_edit::Item>> {
    Ok(parse(&read()?)?.get("shortcuts").cloned())
}
pub fn password_search_settings() -> io::Result<crate::search::Settings> {
    crate::search::password_settings(&read()?)
}
pub fn search_settings(profile: crate::search::Profile) -> io::Result<crate::search::Settings> {
    crate::search::settings(&read()?, profile)
}
fn valid_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\']) && !name.chars().any(char::is_control)
}
fn read_exclusions(text: &str) -> io::Result<Vec<String>> {
    let doc = parse(text)?;
    let Some(value) = doc.get("excluded_directories") else { return Ok(defaults()); };
    value.as_array().ok_or_else(|| io::Error::other("Expected directory name array"))?.iter().map(|v| v.as_str().filter(|n| valid_name(n)).map(str::to_owned).ok_or_else(|| io::Error::other("Invalid directory name"))).collect()
}
pub fn exclusions() -> io::Result<Vec<String>> { read_exclusions(&read()?) }
fn read_use_exclusions(text: &str) -> io::Result<bool> {
    match parse(text)?.get("use_exclusions") { None => Ok(true), Some(v) => v.as_bool().ok_or_else(|| io::Error::other("Expected boolean")) }
}
pub fn use_exclusions() -> io::Result<bool> { read_use_exclusions(&read()?) }
fn update_exclusion_setting(text: &str, key: &str, slot: &str, entry: &str) -> io::Result<String> {
    let text = exclusion_template(text)?;
    let mut doc = parse(&text)?;
    if doc.iter().any(|(_, item)| item.is_table() || item.is_array_of_tables()) {
        // A commented slot after [search] is not a root-level assignment.
        if entry == slot {
            doc.remove(key);
            let remaining = doc.to_string();
            return Ok(if remaining.lines().any(|line| line.trim() == slot) { remaining }
                else { format!("{slot}\n{remaining}") });
        }
        let assignment = parse(entry)?;
        doc[key] = assignment.get(key).cloned().ok_or_else(|| io::Error::other("Invalid setting"))?;
        return Ok(doc.to_string());
    }
    let marker = "__selio_setting_slot__";
    if doc.contains_key(key) { doc[key] = toml_edit::value(marker); }
    let active = format!("{key} = \"{marker}\"");
    let mut result = String::new();
    let mut inserted = false;
    for line in doc.to_string().lines() {
        if line.trim() == slot || line.trim() == active || line.trim().strip_prefix(&active).is_some_and(|tail| tail.trim_start().starts_with('#')) {
            if !inserted {
                result.push_str(entry);
                if let Some(tail) = line.trim().strip_prefix(&active) { result.push_str(tail); }
                result.push('\n'); inserted = true;
            }
        } else { result.push_str(line); result.push('\n'); }
    }
    if !inserted { return Err(io::Error::other("Configuration slot not found")); }
    parse(&result)?;
    Ok(result)
}
pub fn save_exclusions(names: Option<&[String]>) -> io::Result<()> {
    if names.is_some_and(|ns| ns.iter().any(|n| !valid_name(n))) { return Err(io::Error::other("Enter a directory name, not a path")); }
    let slot = exclusion_slot();
    let entry = names.map(|ns| format!("excluded_directories = {}", exclusion_array(ns))).unwrap_or_else(|| slot.clone());
    modify_config(|text| update_exclusion_setting(text, "excluded_directories", &slot, &entry))
}
fn update_use_exclusions(text: &str, enabled: bool) -> io::Result<String> {
    update_exclusion_setting(text, "use_exclusions", "# use_exclusions = true",
        if enabled { "use_exclusions = true" } else { "use_exclusions = false" })
}
pub fn save_use_exclusions(enabled: bool) -> io::Result<()> {
    modify_config(|text| update_use_exclusions(text, enabled))
}

pub fn path() -> io::Result<PathBuf> {
    let root = if cfg!(windows) { std::env::var_os("APPDATA").map(PathBuf::from) } else { std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| crate::files::home().ok().map(|p| p.join(".config"))) };
    Ok(root.ok_or_else(|| io::Error::other("Configuration directory unavailable"))?.join("selio/config.toml"))
}
fn read() -> io::Result<String> {
    let path = path()?;
    match std::fs::read_to_string(&path) {
        Ok(mut text) => {
            let doc = parse(&text)?;
            for (key, comment) in [("hidden_files", "Include hidden files."), ("hidden_directories", "Include hidden directories.")] {
                if !doc.contains_key(key) && !text.lines().any(|l| l.trim() == format!("# {key} = false")) { text.push_str(&format!("\n# {comment}\n# {key} = false\n")); }
            }
            exclusion_template(&text)
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            std::fs::create_dir_all(path.parent().unwrap())?;
            let text = exclusion_template(TEMPLATE)?;
            use std::io::Write;
            let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
            tmp.write_all(text.as_bytes())?;
            match tmp.persist_noclobber(&path) {
                Ok(_) => Ok(text),
                Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => read(),
                Err(e) => Err(e.error),
            }
        }
        Err(e) => Err(e),
    }
}
fn parse(text: &str) -> io::Result<toml_edit::DocumentMut> {
    text.parse().map_err(io::Error::other)
}
pub fn default_gui_scale() -> f64 { if cfg!(target_os = "linux") { 0.85 } else { 1.0 } }
fn parse_gui_scale(text: &str) -> io::Result<f64> {
    let doc = parse(text)?;
    let Some(value) = doc.get("gui_scale") else { return Ok(default_gui_scale()); };
    value.as_float().or_else(|| value.as_integer().map(|n| n as f64))
        .filter(|n| (0.5..=2.0).contains(n))
        .ok_or_else(|| io::Error::other("gui_scale must be between 0.5 and 2.0"))
}
pub fn gui_scale() -> io::Result<f64> { parse_gui_scale(&read()?) }
fn parse_update_source(text: &str) -> io::Result<String> {
    let doc = parse(text)?;
    let source = match doc.get("update_source") {
        None => "http://software.lan/selio",
        Some(v) => v.as_str().ok_or_else(|| io::Error::other("Expected update source URL"))?,
    }.trim_end_matches('/');
    let tail = source.strip_prefix("http://").or_else(|| source.strip_prefix("https://"))
        .ok_or_else(|| io::Error::other("Expected HTTP(S) update source"))?;
    if tail.is_empty() || tail.starts_with('/') || source.len() > 200
        || !tail.bytes().all(|c| c.is_ascii_alphanumeric() || b".-_:/".contains(&c)) {
        return Err(io::Error::other("Invalid update source URL"));
    }
    Ok(source.into())
}
pub fn update_source() -> io::Result<String> { parse_update_source(&read()?) }
#[test]
fn update_source_configuration() {
    assert_eq!(parse_update_source("").unwrap(), "http://software.lan/selio");
    assert_eq!(parse_update_source("update_source = 'http://10.0.1.51:8088/selio/'").unwrap(), "http://10.0.1.51:8088/selio");
    for url in ["file:///tmp/selio", "http://", "http://user@host/selio", "http://host/?x=1"] {
        assert!(parse_update_source(&format!("update_source = '{url}'")).is_err());
    }
}

#[test]
fn gui_scale_configuration() {
    assert_eq!(parse_gui_scale("").unwrap(), default_gui_scale());
    assert_eq!(parse_gui_scale("gui_scale = 0.85").unwrap(), 0.85);
    assert_eq!(parse_gui_scale("gui_scale = 1").unwrap(), 1.0);
    for value in ["0", "3", "nan", "inf", "true"] {
        assert!(parse_gui_scale(&format!("gui_scale = {value}")).is_err());
    }
}
pub fn editor() -> io::Result<Vec<String>> {
    let doc = parse(&read()?)?;
    let Some(value) = doc.get("editor") else { return Ok(vec![]); };
    value.as_array().ok_or_else(|| io::Error::other("editor must be an array of strings"))?.iter().map(|v| v.as_str().map(str::to_owned).ok_or_else(|| io::Error::other("editor must contain strings"))).collect()
}
pub fn hidden(key: &str) -> io::Result<bool> {
    let doc = parse(&read()?)?;
    match doc.get(key) { None => Ok(false), Some(v) => v.as_bool().ok_or_else(|| io::Error::other("Expected boolean")) }
}
pub fn save_hidden(key: &str, enabled: bool) -> io::Result<()> {
    if !matches!(key, "hidden_files" | "hidden_directories") { return Err(io::Error::other("Unknown setting")); }
    let slot = format!("# {key} = false");
    let entry = if enabled { format!("{key} = true") } else { slot.clone() };
    modify_config(|text| update_exclusion_setting(text, key, &slot, &entry))
}
fn executable(path: &Path) -> bool {
    if !path.is_file() { return false; }
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; path.metadata().is_ok_and(|m| m.permissions().mode() & 0o111 != 0) }
    #[cfg(not(unix))]
    { true }
}
pub fn available(program: &str) -> bool {
    let p = Path::new(program);
    if p.is_absolute() || p.components().count() > 1 { return executable(p); }
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|dir| executable(&dir.join(program)) || (cfg!(windows) && dir.join(format!("{program}.exe")).is_file())))
}
pub fn candidates() -> Vec<Vec<String>> {
    let mut result = Vec::new();
    for value in ["VISUAL", "EDITOR"].into_iter().filter_map(|k| std::env::var(k).ok()).chain(["edutor", "ed --gui", "code", "codium", "kate", "gedit", "mousepad", "xed", "notepad.exe", "notepad++", "subl", "gvim", "nvim", "vim", "vi", "micro", "nano", "fe"].into_iter().map(str::to_owned)) {
        if let Some(args) = shlex::split(&value) { if args.first().is_some_and(|p| available(p)) && !result.contains(&args) { result.push(args); } }
    }
    result
}
pub fn save_editor(args: &[String]) -> io::Result<()> {
    if !args.is_empty() && !available(&args[0]) { return Err(io::Error::other("Editor executable not found")); }
    modify_config(|text| update_editor(text, args))
}
// Serialize read-modify-write transactions between Selio instances.
fn modify_config(update: impl FnOnce(&str) -> io::Result<String>) -> io::Result<()> {
    let path = path()?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    #[cfg(unix)]
    let _lock = {
        use std::os::fd::AsRawFd;
        let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true)
            .open(path.with_extension("lock"))?;
        loop {
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 { break; }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted { return Err(error); }
        }
        file
    };
    let updated = update(&read()?)?;
    parse(&updated)?;
    write_config(&updated)
}

fn write_config(updated: &str) -> io::Result<()> {
    let path = path()?;
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    use std::io::Write;
    tmp.write_all(updated.as_bytes())?; tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?; Ok(())
}

// Keep the documented slot in place, including when migrating older files.
fn update_editor(text: &str, args: &[String]) -> io::Result<String> {
    let mut doc = parse(text)?;
    if doc.iter().any(|(_, item)| item.is_table() || item.is_array_of_tables()) {
        if args.is_empty() { doc.remove("editor"); return Ok(doc.to_string()); }
        let mut array = toml_edit::Array::new();
        for arg in args { array.push(arg.as_str()); }
        doc["editor"] = toml_edit::value(array);
        return Ok(doc.to_string());
    }
    let has_slot = text.lines().any(|line| line.trim() == "# editor = []");
    let remaining = if has_slot {
        doc.remove("editor");
        doc.to_string()
    } else if doc.contains_key("editor") {
        doc["editor"] = toml_edit::value(toml_edit::Array::new());
        doc.to_string()
    } else { doc.to_string() };
    let mut array = toml_edit::Array::new();
    for arg in args { array.push(arg.as_str()); }
    let entry = if args.is_empty() { "# editor = []".to_owned() } else { format!("editor = {array}") };
    let mut result = String::new();
    let mut inserted = false;
    for line in remaining.lines() {
        if line.trim() == "# editor = []" || (!has_slot && line.trim() == "editor = []") {
            if !inserted { result.push_str(&entry); result.push('\n'); inserted = true; }
        } else { result.push_str(line); result.push('\n'); }
    }
    if !inserted {
        // Insert at the root, before any TOML table.
        result = format!("# Editor command and arguments; empty means system default.\n{entry}\n{result}");
    }
    parse(&result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusions_defaults_clear_reset() {
        let text = exclusion_template(TEMPLATE).unwrap();
        assert_eq!(read_exclusions(&text).unwrap(), defaults());
        let slot = exclusion_slot();
        let cleared = update_exclusion_setting(&text, "excluded_directories", &slot, "excluded_directories = []").unwrap();
        assert!(read_exclusions(&cleared).unwrap().is_empty());
        let reset = update_exclusion_setting(&cleared, "excluded_directories", &slot, &slot).unwrap();
        assert_eq!(read_exclusions(&reset).unwrap(), defaults());
    }
    #[test]
    fn exclusions_enabled_by_default_and_explicit_toggle() {
        let fresh = exclusion_template(TEMPLATE).unwrap();
        assert!(read_use_exclusions(&fresh).unwrap());
        assert!(fresh.contains("# use_exclusions = true"));
        let legacy = exclusion_template("# use_exclusions = false\nexcluded_directories = [\"site-packages\"]\n").unwrap();
        assert!(read_use_exclusions(&legacy).unwrap());
        assert!(legacy.contains("# use_exclusions = true"));
        assert!(!legacy.contains("# use_exclusions = false"));
        assert_eq!(read_exclusions(&legacy).unwrap(), vec!["site-packages".to_owned()]);

        let disabled = update_use_exclusions(&legacy, false).unwrap();
        assert!(disabled.contains("use_exclusions = false"));
        assert!(!read_use_exclusions(&exclusion_template(&disabled).unwrap()).unwrap());
        assert_eq!(read_exclusions(&disabled).unwrap(), vec!["site-packages".to_owned()]);
        let enabled = update_use_exclusions(&disabled, true).unwrap();
        assert!(read_use_exclusions(&enabled).unwrap());
        assert_eq!(read_exclusions(&enabled).unwrap(), vec!["site-packages".to_owned()]);
        assert!(read_use_exclusions(&exclusion_template(TEMPLATE).unwrap()).unwrap());
    }
    #[test]
    fn search_table_preserves_root_settings() {
        let text = "[search]\nmode = 'fuzzy'\n# hidden_files = false\n# editor = []\n";
        let text = update_exclusion_setting(text, "hidden_files", "# hidden_files = false", "hidden_files = true").unwrap();
        assert_eq!(parse(&text).unwrap().get("hidden_files").unwrap().as_bool(), Some(true));
        let text = update_use_exclusions(&text, false).unwrap();
        assert!(!read_use_exclusions(&text).unwrap());
        let text = update_editor(&text, &["ed".into()]).unwrap();
        assert_eq!(parse(&text).unwrap().get("editor").unwrap().as_array().unwrap().len(), 1);
        assert_eq!(crate::search::settings(&text, crate::search::Profile::Files).unwrap().mode, crate::search::Mode::Fuzzy);
    }
    #[test]
    fn shortcut_tables_survive_root_config_changes() {
        let text = "[shortcuts.files]\nlocations = 'Alt+D'\n[shortcuts.passwords]\ndelete = 'Alt+D'\n";
        let text = update_exclusion_setting(text, "hidden_files", "# hidden_files = false", "hidden_files = true").unwrap();
        let text = update_editor(&text, &["ed".into()]).unwrap();
        let doc = parse(&text).unwrap();
        assert_eq!(doc["shortcuts"]["files"]["locations"].as_str(), Some("Alt+D"));
        assert_eq!(doc["shortcuts"]["passwords"]["delete"].as_str(), Some("Alt+D"));
        assert_eq!(doc["hidden_files"].as_bool(), Some(true));
        assert!(parse(&exclusion_template(TEMPLATE).unwrap()).unwrap().get("shortcuts").is_none());
    }
    #[test]
    fn editor_slot_and_reset() {
        let args = vec!["ed".into(), "--gui".into()];
        let active = update_editor(TEMPLATE, &args).unwrap();
        assert_eq!(active, TEMPLATE.replace("# editor = []", "editor = [\"ed\", \"--gui\"]"));
        assert_eq!(update_editor(&active, &[]).unwrap(), TEMPLATE);
    }
    #[test]
    fn migrate_old_editor_layout() {
        let old = format!("editor = [\"ed\", \"--gui\"]\n{TEMPLATE}");
        let args = vec!["ed".into(), "--gui".into()];
        assert_eq!(update_editor(&old, &args).unwrap(), update_editor(TEMPLATE, &args).unwrap());
    }
}

fn parse_password_manager(text: &str) -> io::Result<String> {
    let doc = parse(text)?;
    match doc.get("password_manager") {
        None => Ok("auto".into()),
        Some(v) => v.as_str().filter(|s| matches!(*s, "auto" | "pass" | "gopass"))
            .map(str::to_owned).ok_or_else(|| io::Error::other("Invalid password_manager")),
    }
}
pub fn password_manager() -> io::Result<String> { parse_password_manager(&read()?) }
pub fn save_password_manager(manager: &str) -> io::Result<()> {
    if !matches!(manager, "auto" | "pass" | "gopass") { return Err(io::Error::other("Invalid password_manager")); }
    modify_config(|text| {
        let mut doc = parse(text)?;
        doc["password_manager"] = toml_edit::value(manager);
        Ok(doc.to_string())
    })
}
#[cfg(test)]
#[test]
fn password_manager_setting() {
    assert_eq!(parse_password_manager("").unwrap(), "auto");
    assert_eq!(parse_password_manager("password_manager = \"gopass\"").unwrap(), "gopass");
    assert!(parse_password_manager("password_manager = true").is_err());
}

fn parse_global_file_chooser(text: &str) -> io::Result<String> {
    let doc = parse(text)?;
    match doc.get("global_file_chooser") {
        None => Ok("system".into()),
        Some(v) => v.as_str().filter(|s| matches!(*s, "system" | "selio" | "clipboard"))
            .map(str::to_owned).ok_or_else(|| io::Error::other("Invalid global_file_chooser")),
    }
}

pub fn global_file_chooser() -> io::Result<String> { parse_global_file_chooser(&read()?) }

pub fn global_file_chooser_label() -> io::Result<String> {
    Ok(match global_file_chooser()?.as_str() {
        "selio" if cfg!(target_os = "linux") => "Selio",
        "clipboard" if cfg!(windows) => "Selio (clipboard)",
        _ => "System default",
    }.into())
}

// The listener reads only the stored preference; no config migration or
// writes are performed by its timer.
#[cfg(windows)]
pub fn clipboard_picker_enabled() -> bool {
    path().and_then(std::fs::read_to_string).and_then(|text| parse_global_file_chooser(&text))
        .is_ok_and(|mode| mode == "clipboard")
}

fn file_chooser_supported(mode: &str) -> bool {
    mode == "system" || (cfg!(target_os = "linux") && mode == "selio")
        || (cfg!(windows) && mode == "clipboard")
}

fn apply_file_chooser(mode: &str) -> io::Result<()> {
    if !file_chooser_supported(mode) { return Err(io::Error::other("File chooser mode unavailable on this platform")); }
    #[cfg(target_os = "linux")]
    {
        let helper = crate::files::home()?.join(".local/bin/selio-file-portal.py");
        let state = path()?.with_file_name("file-portal-state.json");
        if mode == "system" && !state.exists() { return Ok(()); }
        if !helper.is_file() { return Err(io::Error::other("Install the Selio portal helper first")); }
        let output = std::process::Command::new("/usr/bin/python3").arg(helper)
            .arg(if mode == "selio" { "enable" } else { "disable" }).output()?;
        if !output.status.success() {
            return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned()));
        }
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    { Ok(()) }
}

pub fn save_global_file_chooser(mode: &str) -> io::Result<()> {
    if !file_chooser_supported(mode) { return Err(io::Error::other("File chooser mode unavailable on this platform")); }
    let previous = global_file_chooser()?;
    apply_file_chooser(mode)?;
    let result = modify_config(|text| {
        let mut doc = parse(text)?;
        doc["global_file_chooser"] = toml_edit::value(mode);
        Ok(doc.to_string())
    });
    if result.is_err() { apply_file_chooser(&previous)?; }
    result
}

#[test]
fn global_file_chooser_defaults_and_validation() {
    assert_eq!(parse_global_file_chooser("").unwrap(), "system");
    assert_eq!(parse_global_file_chooser("global_file_chooser = \"selio\"").unwrap(), "selio");
    assert_eq!(parse_global_file_chooser("global_file_chooser = \"clipboard\"").unwrap(), "clipboard");
    assert!(parse_global_file_chooser("global_file_chooser = true").is_err());
    assert!(file_chooser_supported("system"));
    assert_eq!(file_chooser_supported("selio"), cfg!(target_os = "linux"));
    assert_eq!(file_chooser_supported("clipboard"), cfg!(windows));
}

pub fn restore_all_defaults() -> io::Result<()> {
    apply_file_chooser("system")?;
    modify_config(|_| exclusion_template(TEMPLATE))
}

/// Report the desktop association for plain text, not the shell EDITOR variable.
pub fn system_editor_label() -> String {
    let output = std::process::Command::new("xdg-mime")
        .args(["query", "default", "text/plain"])
        .stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output();
    let name = output.ok().filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok());
    let name = name.as_deref().unwrap_or("").trim();
    let name = name.strip_suffix(".desktop").unwrap_or(name);
    if name.is_empty() { "System default (unknown)".into() }
    else { format!("System default ({name})") }
}

#[cfg(feature = "password-edit")]
pub fn password_fields() -> io::Result<Vec<String>> {
    let doc = parse(&read()?)?;
    let Some(value) = doc.get("password_fields") else {
        return Ok(["password", "user", "email", "url", "token", "notes"].into_iter().map(str::to_owned).collect());
    };
    let mut fields = Vec::new();
    for value in value.as_array().ok_or_else(|| io::Error::other("Expected password field array"))? {
        let name = value.as_str().filter(|n| valid_name(n)).ok_or_else(|| io::Error::other("Invalid password field"))?;
        if !fields.iter().any(|s| s == name) { fields.push(name.to_owned()); }
    }
    Ok(fields)
}

#[cfg(feature = "password-edit")]
pub fn generator() -> io::Result<crate::generator::Options> {
    parse_generator(&read()?)
}
#[cfg(feature = "password-edit")]
fn parse_generator(text: &str) -> io::Result<crate::generator::Options> {
    let doc = parse(text)?;
    let mut o = crate::generator::Options::default();
    let invalid = || io::Error::other("Invalid password generator configuration");
    if let Some(v) = doc.get("generator_length") {
        o.length = v.as_integer().and_then(|n| usize::try_from(n).ok()).filter(|n| (1..=crate::generator::MAX_LENGTH).contains(n)).ok_or_else(invalid)?;
    }
    for (i, key) in ["generator_alphanumeric", "generator_special", "generator_brackets"].iter().enumerate() {
        if let Some(v) = doc.get(*key) { o.enabled[i] = v.as_bool().ok_or_else(invalid)?; }
    }
    for (i, key) in ["generator_lowercase_chars", "generator_uppercase_chars", "generator_digit_chars", "generator_special_chars", "generator_bracket_chars"].iter().enumerate() {
        if let Some(v) = doc.get(*key) { o.sets[i] = v.as_str().ok_or_else(invalid)?.to_owned(); }
    }
    for (key, target) in [("generator_include", &mut o.include), ("generator_exclude", &mut o.exclude)] {
        if let Some(v) = doc.get(key) { *target = v.as_str().ok_or_else(invalid)?.to_owned(); }
    }
    Ok(o)
}

#[cfg(all(test, feature = "password-edit"))]
#[test]
fn generator_configuration() {
    let o = parse_generator("generator_length = 12\ngenerator_brackets = true\ngenerator_include = 'ą'\n").unwrap();
    assert_eq!(o.length, 12);
    assert!(o.enabled[2]);
    assert_eq!(o.include, "ą");
    assert!(parse_generator("generator_length = -1").is_err());
    assert!(parse_generator("generator_special = 1").is_err());
}

// Optional existing repository folder for read-only password sync checks.
// Never store SSH passwords or key contents.
pub fn password_sync_repo() -> io::Result<Option<PathBuf>> {
    match parse(&read()?)?.get("password_sync_repo") {
        None => Ok(None),
        Some(value) => value.as_str().map(PathBuf::from).filter(|path| path.is_absolute())
            .map(Some).ok_or_else(|| io::Error::other("Invalid password repository path")),
    }
}

pub fn save_password_sync_repo(path: &Path) -> io::Result<()> {
    let value = path.to_str().filter(|_| path.is_absolute()).ok_or_else(|| io::Error::other("Invalid password repository path"))?;
    modify_config(|text| {
        let mut doc = parse(text)?;
        doc["password_sync_repo"] = toml_edit::value(value);
        Ok(doc.to_string())
    })
}


// Pass path override is consumed by the provider, so Git and password access
// always resolve the same directory. The old sync-only path is not used.
pub fn password_pass_store() -> io::Result<Option<PathBuf>> {
    match parse(&read()?)?.get("password_pass_store") {
        None => Ok(None),
        Some(value) => value.as_str().map(PathBuf::from).filter(|p| p.is_absolute())
            .map(Some).ok_or_else(|| io::Error::other("Invalid Pass store path")),
    }
}
pub fn save_password_pass_store(path: Option<&Path>) -> io::Result<()> {
    modify_config(|text| {
        let mut doc = parse(text)?;
        if let Some(path) = path {
            let value = path.to_str().filter(|_| path.is_absolute())
                .ok_or_else(|| io::Error::other("Invalid Pass store path"))?;
            doc["password_pass_store"] = toml_edit::value(value);
        } else { doc.remove("password_pass_store"); }
        Ok(doc.to_string())
    })
}

fn parse_password_check(text: &str) -> io::Result<(bool,u64)> {
    let doc = parse(text)?;
    let enabled = match doc.get("password_auto_check") {
        None => true, Some(v) => v.as_bool().ok_or_else(||io::Error::other("Invalid automatic check setting"))?,
    };
    let minutes = match doc.get("password_check_minutes") {
        None => 1440, Some(v) => v.as_integer().filter(|n|(1..=1440).contains(n))
            .ok_or_else(||io::Error::other("Invalid check interval"))? as u64,
    };
    Ok((enabled,minutes))
}
pub fn password_check_settings() -> io::Result<(bool,u64)> { parse_password_check(&read()?) }
pub fn save_password_check_settings(enabled: bool, minutes: u64) -> io::Result<()> {
    if !(1..=1440).contains(&minutes) { return Err(io::Error::other("Invalid check interval")); }
    modify_config(|text| {
        let mut doc = parse(text)?;
        doc["password_auto_check"] = toml_edit::value(enabled);
        doc["password_check_minutes"] = toml_edit::value(minutes as i64);
        Ok(doc.to_string())
    })
}
#[test]
fn password_check_validation() {
    assert_eq!(parse_password_check("").unwrap(),(true,1440));
    assert_eq!(parse_password_check("password_auto_check = false\npassword_check_minutes = 2").unwrap(),(false,2));
    assert!(parse_password_check("password_check_minutes = 0").is_err());
}

pub fn auto_detect_password_provider() -> io::Result<()> {
    modify_config(|text| {
        let mut doc=parse(text)?;
        doc["password_manager"]=toml_edit::value("auto");
        doc.remove("password_pass_store");
        Ok(doc.to_string())
    })
}


// This records initialization, not the native flags themselves. Gopass
// remains the source of truth; an explicit later choice must not be reset
// by every launch or upgrade.
#[cfg(feature="password-edit")]
const GOPASS_DEFAULTS_KEY: &str = "gopass_manual_sync_initialized";

#[cfg(feature="password-edit")]
fn gopass_defaults_initialized(text:&str)->io::Result<bool> {
    match parse(text)?.get(GOPASS_DEFAULTS_KEY) {
        None=>Ok(false),
        Some(v)=>v.as_bool().ok_or_else(||io::Error::other("Invalid Gopass defaults marker")),
    }
}

#[cfg(feature="password-edit")]
fn initialize_gopass_defaults_text(text:&str, apply:impl FnOnce()->io::Result<()>)->io::Result<String> {
    if gopass_defaults_initialized(text)? {return Ok(text.to_owned());}
    // Never mark initialization as complete before both values are verified.
    apply()?;
    let mut doc=parse(text)?;
    doc[GOPASS_DEFAULTS_KEY]=toml_edit::value(true);
    Ok(doc.to_string())
}

#[cfg(feature="password-edit")]
pub(crate) fn initialize_gopass_defaults(apply:impl FnOnce()->io::Result<()>)->io::Result<()> {
    if gopass_defaults_initialized(&read()?)? {return Ok(());}
    modify_config(|text|initialize_gopass_defaults_text(text,apply))
}

#[cfg(all(test,feature="password-edit"))]
#[test]
fn gopass_defaults_are_initialized_once_and_only_after_success() {
    assert!(!gopass_defaults_initialized("").unwrap());
    assert!(initialize_gopass_defaults_text("",||Err(io::Error::other("Provider failure"))).is_err());
    let saved=initialize_gopass_defaults_text("password_manager = 'auto'\n",||Ok(())).unwrap();
    assert!(gopass_defaults_initialized(&saved).unwrap());
    assert_eq!(parse_password_manager(&saved).unwrap(),"auto");
    assert_eq!(initialize_gopass_defaults_text(&saved,||panic!("must not reset user choice")).unwrap(),saved);
    assert!(gopass_defaults_initialized("gopass_manual_sync_initialized = 'invalid'").is_err());
}
