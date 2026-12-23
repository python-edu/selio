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
    let mut result = text.lines().map(|line| if line.trim_start().starts_with("# excluded_directories =") { exclusion_slot() } else { line.to_owned() }).collect::<Vec<_>>().join("\n") + "\n";
    if !doc.contains_key("excluded_directories") && !result.lines().any(|l| l.trim() == exclusion_slot()) {
        result = format!("{result}\n# Directory names excluded at every nesting level.\n{}\n", exclusion_slot());
    }
    if !doc.contains_key("use_exclusions") && !text.lines().any(|l| l.trim() == "# use_exclusions = true") {
        result = format!("{result}\n# Enable directory exclusions.\n# use_exclusions = true\n");
    }
    Ok(result)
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
pub fn use_exclusions() -> io::Result<bool> {
    match parse(&read()?)?.get("use_exclusions") { None => Ok(true), Some(v) => v.as_bool().ok_or_else(|| io::Error::other("Expected boolean")) }
}
fn update_exclusion_setting(text: &str, key: &str, slot: &str, entry: &str) -> io::Result<String> {
    let text = exclusion_template(text)?;
    let mut doc = parse(&text)?;
    let marker = "__selio_setting_slot__";
    if doc.contains_key(key) { doc[key] = toml_edit::value(marker); }
    let active = format!("{key} = \"{marker}\"");
    let mut result = String::new();
    let mut inserted = false;
    for line in doc.to_string().lines() {
        if line.trim() == slot || line.trim() == active {
            if !inserted { result.push_str(entry); result.push('\n'); inserted = true; }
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
    write_config(&update_exclusion_setting(&read()?, "excluded_directories", &slot, &entry)?)
}
pub fn save_use_exclusions(enabled: bool) -> io::Result<()> {
    let slot = "# use_exclusions = true";
    write_config(&update_exclusion_setting(&read()?, "use_exclusions", slot, if enabled { slot } else { "use_exclusions = false" })?)
}

fn path() -> io::Result<PathBuf> {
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
            let text = exclusion_template(TEMPLATE)?; std::fs::write(&path, &text)?; Ok(text)
        }
        Err(e) => Err(e),
    }
}
fn parse(text: &str) -> io::Result<toml_edit::DocumentMut> {
    text.parse().map_err(io::Error::other)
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
    let text = read()?;
    let mut doc = parse(&text)?;
    let slot = format!("# {key} = false");
    let entry = if enabled { format!("{key} = true") } else { slot.clone() };
    let updated = if doc.contains_key(key) {
        doc[key] = toml_edit::value(false);
        doc.to_string().lines().map(|line| if line.trim() == format!("{key} = false") { entry.as_str() } else { line }).collect::<Vec<_>>().join("\n") + "\n"
    } else { text.replace(&slot, &entry) };
    parse(&updated)?;
    write_config(&updated)
}
pub fn available(program: &str) -> bool {
    let p = Path::new(program);
    if p.is_absolute() || p.components().count() > 1 { return p.is_file(); }
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file() || (cfg!(windows) && dir.join(format!("{program}.exe")).is_file())))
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
    let updated = update_editor(&read()?, args)?;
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
