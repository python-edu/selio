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

// Directory candidates carry a trailing separator; regular files do not.
fn complete_path(input: &str) -> io::Result<Vec<String>> {
    let input = input.trim_start();
    let input = input.strip_prefix('"').map_or(input, |s| s.strip_suffix('"').unwrap_or(s));
    if cfg!(windows) && input.len() == 2 && input.as_bytes()[0].is_ascii_alphabetic() && input.ends_with(':') {
        return Ok(vec![format!("{input}\\")]);
    }
    let split = input.rfind(std::path::is_separator).map_or(0, |i| i + 1);
    let (dir, prefix) = input.split_at(split);
    let separator = dir.chars().last().unwrap_or(std::path::MAIN_SEPARATOR);
    let parent = if dir.is_empty() { "." } else { dir };
    let base = if dir.is_empty() { format!(".{separator}") } else { dir.to_owned() };
    let folded = if cfg!(windows) { prefix.to_lowercase() } else { prefix.to_owned() };
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(parent)?.flatten() {
        let Ok(name) = entry.file_name().into_string() else { continue; };
        let matches = if cfg!(windows) { name.to_lowercase().starts_with(&folded) } else { name.starts_with(&folded) };
        if !matches || name.chars().any(char::is_control) { continue; }
        let path = entry.path();
        if path.is_dir() { paths.push(format!("{base}{name}{separator}")); }
        else if path.is_file() { paths.push(format!("{base}{name}")); }
    }
    paths.sort_by(|a, b| {
        let directory = |s: &str| s.ends_with(std::path::is_separator);
        directory(b).cmp(&directory(a)).then_with(|| selio::natural_cmp(a, b)).then_with(|| a.cmp(b))
    });
    Ok(paths)
}

pub(super) struct Completion {
    paths: Vec<String>,
    index: usize,
}

impl Completion {
    fn new(paths: Vec<String>, backwards: bool) -> Self {
        let index = if backwards { paths.len() - 1 } else { 0 };
        Self { paths, index }
    }
    fn advance(&mut self, backwards: bool) {
        self.index = if backwards {
            (self.index + self.paths.len() - 1) % self.paths.len()
        } else {
            (self.index + 1) % self.paths.len()
        };
    }
    fn current(&self) -> &str { &self.paths[self.index] }
}

impl Picker {
    pub(super) fn complete_editor(&mut self, backwards: bool) {
        if let Some(completion) = &mut self.editor_completion {
            completion.advance(backwards);
        } else {
            match complete_path(&self.query) {
                Ok(paths) if paths.is_empty() => { self.error = "No matching path".into(); return; }
                Ok(mut paths) if paths.len() == 1 => {
                    self.query.set(paths.pop().unwrap());
                    self.error.clear();
                    return;
                }
                Ok(paths) => self.editor_completion = Some(Completion::new(paths, backwards)),
                Err(e) => { self.error = crate::diagnostic::message("Path completion failed", &e); return; }
            }
        }
        let completion = self.editor_completion.as_ref().unwrap();
        let path = completion.current();
        let directory = path.ends_with(std::path::is_separator);
        self.query.set(path.trim_end_matches(std::path::is_separator).to_owned());
        let action = if directory { "Enter: open directory" } else { "Enter: save" };
        self.error = format!("{}/{} | Tab / Shift+Tab | {action}", completion.index + 1, completion.paths.len());
    }

    pub(super) fn enter_editor_directory(&mut self) -> bool {
        let path = self.editor_completion.as_ref().map(Completion::current).unwrap_or(self.query.as_str());
        if !path.ends_with(std::path::is_separator) { return false; }
        self.query.set(path.to_owned());
        self.editor_completion = None;
        self.complete_editor(false);
        true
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
        let paths = complete_path(&format!("{base}my")).unwrap();
        assert_eq!(paths, vec![format!("{base}my folder{sep}"), format!("{base}my editor.exe")]);
        assert_eq!(complete_path(&base).unwrap(), paths);
        #[cfg(windows)]
        {
            // Normal DOS paths support either separator, and matching is case-insensitive.
            let forward = base.strip_prefix(r"\\?\").unwrap_or(&base).replace('\\', "/");
            assert_eq!(complete_path(&format!("{forward}MY F")).unwrap(), vec![format!("{forward}my folder/")]);
            assert_eq!(complete_path(&forward).unwrap().len(), 2);
        }
        assert_eq!(complete_path(&format!("\"{base}my f")).unwrap(), vec![format!("{base}my folder{sep}")]);
        assert_eq!(complete_path(&format!("{base}my e")).unwrap(), vec![format!("{base}my editor.exe")]);
        assert!(complete_path(&format!("{base}missing")).unwrap().is_empty());
        std::fs::write(dir.path().join("my folder").join("editor.exe"), "").unwrap();
        assert_eq!(complete_path(&paths[0]).unwrap(), vec![format!("{base}my folder{sep}editor.exe")]);
        let mut cycle = Completion::new(paths.clone(), false);
        assert_eq!(cycle.current(), paths[0]);
        cycle.advance(false);
        assert_eq!(cycle.current(), paths[1]);
        cycle.advance(false);
        assert_eq!(cycle.current(), paths[0]);
        cycle.advance(true);
        assert_eq!(cycle.current(), paths[1]);
        assert_eq!(Completion::new(paths.clone(), true).current(), paths[1]);
    }
}
