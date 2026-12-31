//! Selection state for the caller-owned file chooser. Path identity is stable
//! even when background search changes the result ordering.
use std::{io::{self, Write}, path::{Path, PathBuf}};
use selio::files::EntryKind;

pub(super) type Row = (PathBuf, EntryKind);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Tab { Files, Recent, Downloads }
impl Tab {
    pub(super) const ALL: [Self; 3] = [Self::Files, Self::Recent, Self::Downloads];
    pub(super) fn label(self) -> &'static str {
        match self { Self::Files => "Files", Self::Recent => "Recent", Self::Downloads => "Downloads" }
    }
    pub(super) fn next(self, reverse: bool) -> Self {
        let index = Self::ALL.iter().position(|&t| t == self).unwrap();
        Self::ALL[(index + if reverse { 2 } else { 1 }) % 3]
    }
}

// Windows canonicalize() can add a verbatim prefix, while Known Folders
// and Recent links normally return ordinary drive paths. Recognize this
// representation difference without folding case-sensitive directory names.
#[cfg(windows)]
fn normalized_windows_path(path: &Path) -> PathBuf {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    match parts.next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::VerbatimDisk(letter) => {
                let mut normal = PathBuf::from(format!("{}:\\", letter as char));
                for part in parts { if part != Component::RootDir { normal.push(part.as_os_str()); } }
                normal
            }
            Prefix::VerbatimUNC(server, share) => {
                let mut prefix = std::ffi::OsString::from(r"\\");
                prefix.push(server);
                prefix.push(r"\");
                prefix.push(share);
                prefix.push(r"\");
                let mut normal = PathBuf::from(prefix);
                for part in parts { if part != Component::RootDir { normal.push(part.as_os_str()); } }
                normal
            }
            _ => path.to_path_buf(),
        },
        _ => path.to_path_buf(),
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    if a == b { return true; }
    #[cfg(windows)]
    { normalized_windows_path(a) == normalized_windows_path(b) }
    #[cfg(not(windows))]
    { false }
}

pub(super) struct State {
    pub(super) tab: Tab,
    pub(super) files_root: Option<PathBuf>,
    pub(super) source_error: Option<String>,
    pub(super) multiple: bool,
    pub(super) list_focused: bool,
    paths: Vec<PathBuf>,
    anchor: Option<PathBuf>,
    base: Option<Vec<PathBuf>>,
    pub(super) accepted: Option<Vec<PathBuf>>,
}

impl State {
    pub(super) fn new(multiple: bool) -> Self {
        Self { tab: Tab::Files, files_root: None, source_error: None, multiple, list_focused: true, paths: vec![], anchor: None, base: None, accepted: None }
    }

    pub(super) fn contains(&self, path: &Path) -> bool { self.paths.iter().any(|p| same_path(p, path)) }
    pub(super) fn count(&self) -> usize { self.paths.len() }

    /// Escape clears the marked files before the root picker can close.
    pub(super) fn clear_selection(&mut self) -> bool {
        let had_selection = !self.paths.is_empty();
        self.paths.clear();
        self.end_range();
        had_selection
    }

    pub(super) fn space_toggles(&self, control: bool) -> bool {
        control || self.list_focused
    }

    pub(super) fn end_range(&mut self) {
        self.anchor = None;
        self.base = None;
    }

    fn selectable(row: &Row) -> bool {
        matches!(row.1, EntryKind::File) || matches!(row.1, EntryKind::Link) && row.0.is_file()
    }

    pub(super) fn select(&mut self, row: &Row) {
        if Self::selectable(row) {
            self.paths.clear();
            self.paths.push(row.0.clone());
        }
        self.end_range();
        self.anchor = Some(row.0.clone());
    }

    pub(super) fn toggle(&mut self, row: &Row) {
        self.end_range();
        self.anchor = Some(row.0.clone());
        if !Self::selectable(row) { return; }
        if let Some(index) = self.paths.iter().position(|p| same_path(p, &row.0)) {
            self.paths.remove(index);
        } else {
            if !self.multiple { self.paths.clear(); }
            self.paths.push(row.0.clone());
        }
    }

    pub(super) fn extend(&mut self, rows: &[Row], from: usize, to: usize) {
        if !self.multiple { if let Some(row) = rows.get(to) { self.select(row); } return; }
        let (Some(start), Some(_)) = (rows.get(from), rows.get(to)) else { return; };
        let index = self.anchor.as_ref().and_then(|path| rows.iter().position(|r| same_path(&r.0, path)));
        let anchor = match index {
            Some(index) => index,
            None => {
                self.end_range();
                self.anchor = Some(start.0.clone());
                from
            }
        };
        if self.base.is_none() { self.base = Some(self.paths.clone()); }
        self.paths = self.base.clone().unwrap_or_default();
        let (first, last) = (anchor.min(to), anchor.max(to));
        for row in &rows[first..=last] {
            if Self::selectable(row) && !self.contains(&row.0) { self.paths.push(row.0.clone()); }
        }
    }

    /// Revalidate the complete selection before returning any path. Missing
    /// files must not silently disappear and directories cannot be attached.
    pub(super) fn confirm(&mut self, current: Option<&Row>) -> io::Result<bool> {
        let paths = if self.paths.is_empty() {
            current.filter(|r| Self::selectable(r)).map(|r| vec![r.0.clone()]).unwrap_or_default()
        } else { self.paths.clone() };
        if paths.is_empty() { return Ok(false); }
        if paths.iter().any(|p| !p.is_absolute() || !p.is_file()) {
            return Err(io::Error::other("A selected file is no longer available"));
        }
        #[cfg(not(unix))]
        if paths.iter().any(|p| p.to_str().is_none()) { return Err(io::Error::other("A selected path cannot be encoded")); }
        self.accepted = Some(paths);
        Ok(true)
    }
}

/// A non-interactive caller reads NUL-delimited paths, never displayed labels.
/// On Unix preserve arbitrary native path bytes; on Windows use UTF-8.
/// An empty stream means cancellation. Stdout carries only accepted paths.
pub(crate) fn write_paths(mut output: impl Write, paths: &[PathBuf]) -> io::Result<()> {
    for path in paths {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            output.write_all(path.as_os_str().as_bytes())?;
        }
        #[cfg(not(unix))]
        output.write_all(path.to_str().ok_or_else(|| io::Error::other("Invalid path encoding"))?.as_bytes())?;
        output.write_all(&[0])?;
    }
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(name: &str) -> Row { (PathBuf::from(name), EntryKind::File) }
    #[cfg(windows)]
    #[test]
    fn windows_verbatim_paths_match_native_sources() {
        assert!(same_path(Path::new(r"\\?\C:\Users\test\file.txt"), Path::new(r"C:\Users\test\file.txt")));
        assert!(same_path(Path::new(r"\\?\UNC\server\share\file.txt"), Path::new(r"\\server\share\file.txt")));
    }

    #[test]
    fn tab_cycles_in_both_directions() {
        assert_eq!(Tab::Files.next(false), Tab::Recent);
        assert_eq!(Tab::Recent.next(false), Tab::Downloads);
        assert_eq!(Tab::Downloads.next(false), Tab::Files);
        assert_eq!(Tab::Files.next(true), Tab::Downloads);
    }

    #[test]
    fn escape_clears_all_paths_and_resets_range() {
        let rows = [row("a"), row("b"), row("c")];
        let mut s = State::new(true);
        s.extend(&rows, 0, 2);
        assert!(s.clear_selection());
        assert_eq!(s.count(), 0);
        assert!(!s.clear_selection());
        s.extend(&rows, 1, 2);
        assert!(!s.contains(Path::new("a")));
        assert_eq!(s.count(), 2);
    }

    #[test]
    fn space_respects_search_focus_and_single_toggle() {
        let mut s = State::new(false);
        assert!(s.space_toggles(false));
        s.list_focused = false;
        assert!(!s.space_toggles(false));
        assert!(s.space_toggles(true));
        s.toggle(&row("a"));
        s.toggle(&row("a"));
        assert_eq!(s.count(), 0);
        s.toggle(&row("a"));
        s.toggle(&row("b"));
        assert_eq!(s.count(), 1);
    }

    #[test]
    fn range_shrinks_and_preserves_independent_selection() {
        let rows = [row("a"), row("b"), row("c"), row("d"), row("e")];
        let mut s = State::new(true);
        s.toggle(&rows[4]);
        s.end_range();
        s.extend(&rows, 0, 3);
        assert_eq!(s.count(), 5);
        s.extend(&rows, 3, 1);
        assert!(s.contains(Path::new("e")));
        assert!(s.contains(Path::new("a")));
        assert!(s.contains(Path::new("b")));
        assert!(!s.contains(Path::new("c")));
        assert_eq!(s.count(), 3);
        s.end_range();
        s.toggle(&rows[1]);
        assert_eq!(s.count(), 2);
    }
    #[test]
    fn selection_survives_filter_and_directory_is_not_a_file() {
        let mut s = State::new(true);
        s.toggle(&row("a"));
        s.end_range(); // input changed / result list replaced
        s.toggle(&row("b"));
        s.toggle(&(PathBuf::from("directory"), EntryKind::Directory));
        assert_eq!(s.count(), 2);
        let mut single = State::new(false);
        single.toggle(&row("a"));
        single.toggle(&row("b"));
        assert_eq!(single.count(), 1);
        assert!(single.contains(Path::new("b")));
    }
    #[test]
    fn range_anchor_follows_identity_after_reordering() {
        let rows = [row("a"), row("b"), row("c")];
        let mut s = State::new(true);
        s.select(&rows[1]);
        s.extend(&rows, 1, 2);
        let reordered = [row("b"), row("a"), row("c")];
        s.extend(&reordered, 2, 1);
        assert!(s.contains(Path::new("b")));
        assert!(s.contains(Path::new("a")));
        assert!(!s.contains(Path::new("c")));
    }

    #[test]
    fn accepted_output_is_exact_and_cancel_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a space.txt");
        std::fs::write(&file, "").unwrap();
        let mut s = State::new(true);
        s.toggle(&(file.clone(), EntryKind::File));
        assert!(s.confirm(None).unwrap());
        let mut output = vec![];
        write_paths(&mut output, s.accepted.as_ref().unwrap()).unwrap();
        assert_eq!(output.last(), Some(&0));
        assert!(output.windows(b"a space.txt".len()).any(|x| x == b"a space.txt"));
        std::fs::remove_file(file).unwrap();
        assert!(s.confirm(None).is_err());
        assert!(State::new(true).accepted.is_none());
    }
    #[cfg(unix)]
    #[test]
    fn native_non_utf8_path_is_not_rewritten() {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};
        let path = PathBuf::from(OsString::from_vec(vec![b'/', b'a', 0xff]));
        let mut bytes = vec![];
        write_paths(&mut bytes, &[path]).unwrap();
        assert_eq!(bytes, [b'/', b'a', 0xff, 0]);
    }
}
