//! Manual editor command and filesystem path completion.
use super::Picker;
use std::{io, path::Path};

pub(super) fn arguments(input: &str) -> Option<Vec<String>> {
    let input = input.trim();
    // A pasted executable path is literal, even if it contains spaces or backslashes.
    if Path::new(input).is_file() && input.contains(std::path::is_separator) {
        return Some(vec![input.to_owned()]);
    }
    // Quoted native executable paths may be followed by shell-style arguments.
    if let Some((program, rest)) = input.strip_prefix('"').and_then(|s| s.split_once('"')) {
        if Path::new(program).is_file() && (rest.is_empty() || rest.starts_with(char::is_whitespace)) {
            let mut args = vec![program.to_owned()];
            args.extend(shlex::split(rest)?);
            return Some(args);
        }
    }
    shlex::split(input)
}

fn complete_path(input: &str) -> io::Result<(String, Vec<String>)> {
    let input = input.trim_start();
    let input = input.strip_prefix('"').map_or(input, |s| s.strip_suffix('"').unwrap_or(s));
    if cfg!(windows) && input.len() == 2 && input.as_bytes()[0].is_ascii_alphabetic() && input.ends_with(':') {
        return Ok((format!("{input}\\"), vec![format!("{input}\\")]));
    }
    let split = input.rfind(std::path::is_separator).map_or(0, |i| i + 1);
    let (dir, prefix) = input.split_at(split);
    let separator = dir.chars().last().unwrap_or(std::path::MAIN_SEPARATOR);
    let parent = if dir.is_empty() { "." } else { dir };
    let folded = if cfg!(windows) { prefix.to_lowercase() } else { prefix.to_owned() };
    let mut names = Vec::new();
    for entry in std::fs::read_dir(parent)?.flatten() {
        let Ok(name) = entry.file_name().into_string() else { continue; };
        let matches = if cfg!(windows) { name.to_lowercase().starts_with(&folded) } else { name.starts_with(&folded) };
        if !matches || name.chars().any(char::is_control) { continue; }
        let path = entry.path();
        if path.is_dir() { names.push(format!("{name}{separator}")); }
        else if path.is_file() { names.push(name); }
    }
    names.sort_unstable();
    let Some(first) = names.first() else { return Ok((input.to_owned(), names)); };
    let mut common = first.clone();
    for name in &names[1..] {
        while !name.starts_with(&common) { common.pop(); }
    }
    if names.len() > 1 && common.chars().count() < prefix.chars().count() {
        common = prefix.to_owned();
    }
    let base = if dir.is_empty() { format!(".{separator}") } else { dir.to_owned() };
    Ok((format!("{base}{common}"), names))
}

fn paste_text(value: &str) -> Option<&str> {
    let value = value.trim_end_matches(['\r', '\n']);
    (!value.is_empty() && !value.chars().any(char::is_control)).then_some(value)
}

impl Picker {
    pub(super) fn paste_editor(&mut self) {
        match selio::clipboard::paste() {
            Ok(value) => match paste_text(&value) {
                Some(text) => { self.query.push_str(text); self.error.clear(); }
                None => self.error = "Clipboard must contain a single-line command".into(),
            },
            Err(e) => self.error = crate::diagnostic::message("Clipboard paste failed", &e),
        }
    }

    pub(super) fn complete_editor(&mut self) {
        match complete_path(&self.query) {
            Ok((_, names)) if names.is_empty() => self.error = "No matching path".into(),
            Ok((path, names)) => {
                self.query = path;
                self.error = if names.len() == 1 { String::new() } else {
                    let suffix = if names.len() > 5 { " ..." } else { "" };
                    format!("Matches: {}{suffix}", names.iter().take(5).cloned().collect::<Vec<_>>().join(" | "))
                };
            }
            Err(e) => self.error = crate::diagnostic::message("Path completion failed", &e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_editor_path_and_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("my editor.exe");
        std::fs::write(&path, "").unwrap();
        let path = path.to_str().unwrap();
        assert_eq!(arguments(path).unwrap(), vec![path]);
        assert_eq!(arguments(&format!("\"{path}\"")).unwrap(), vec![path]);
        assert_eq!(arguments(&format!("\"{path}\" --flag \"two words\"")).unwrap(), vec![path, "--flag", "two words"]);
        assert_eq!(arguments("code --wait").unwrap(), vec!["code", "--wait"]);
    }

    #[test]
    fn path_completion() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("my folder")).unwrap();
        std::fs::write(dir.path().join("my editor.exe"), "").unwrap();
        let sep = std::path::MAIN_SEPARATOR;
        let base = format!("{}{sep}", dir.path().display());
        let (path, names) = complete_path(&format!("{base}my")).unwrap();
        assert_eq!(path, format!("{base}my "));
        assert_eq!(names, vec!["my editor.exe".to_owned(), format!("my folder{sep}")]);
        assert_eq!(complete_path(&format!("\"{base}my f")).unwrap().0, format!("{base}my folder{sep}"));
        assert_eq!(complete_path(&format!("{base}my e")).unwrap().0, format!("{base}my editor.exe"));
        assert!(complete_path(&format!("{base}missing")).unwrap().1.is_empty());
    }

    #[test]
    fn paste_single_line() {
        assert_eq!(paste_text("C:\\Program Files\\Editor\\editor.exe\r\n"), Some("C:\\Program Files\\Editor\\editor.exe"));
        assert_eq!(paste_text("/opt/zażółć/editor "), Some("/opt/zażółć/editor "));
        assert_eq!(paste_text("first\nsecond"), None);
        assert_eq!(paste_text("a\0b"), None);
    }
}
