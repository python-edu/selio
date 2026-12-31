//! Source navigation is shared by ordinary Files and the caller-owned Pick.
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Tab { #[default] Files, Recent, Downloads }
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

/// The Files tab remembers its scope independently of Downloads and Recent.
/// A suspended query belongs to the source, not the temporary location list
/// or main menu. File marks are kept separately in pick::State.
#[derive(Default)]
pub(super) struct State {
    pub(super) tab: Tab,
    pub(super) files_root: Option<PathBuf>,
    pub(super) source_error: Option<String>,
    saved_query: Option<String>,
}

impl State {
    pub(super) fn remember_root(&mut self, root: &Path) {
        self.source_error = None;
        if self.tab == Tab::Files { self.files_root = Some(root.to_path_buf()); }
    }

    pub(super) fn suspend(&mut self, query: &str) {
        self.saved_query = Some(query.to_owned());
    }

    pub(super) fn suspended(&self) -> bool { self.saved_query.is_some() }

    pub(super) fn resume(&mut self, location: Option<PathBuf>) -> (Tab, String) {
        if let Some(root) = location {
            self.tab = Tab::Files;
            self.remember_root(&root);
        }
        (self.tab, self.saved_query.take().unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tab_cycles_in_both_directions() {
        assert_eq!(Tab::Files.next(false), Tab::Recent);
        assert_eq!(Tab::Recent.next(false), Tab::Downloads);
        assert_eq!(Tab::Downloads.next(false), Tab::Files);
        assert_eq!(Tab::Files.next(true), Tab::Downloads);
    }

    #[test]
    fn sources_keep_separate_files_root_and_restore_query() {
        let root = PathBuf::from("files");
        let downloads = PathBuf::from("downloads");
        let mut state = State::default();
        state.remember_root(&root);
        state.tab = Tab::Downloads;
        state.remember_root(&downloads);
        assert_eq!(state.files_root.as_ref(), Some(&root));
        state.suspend("document żółć");
        assert!(state.suspended());
        assert_eq!(state.resume(None), (Tab::Downloads, "document żółć".to_owned()));
        assert!(!state.suspended());
        state.tab = Tab::Recent;
        state.suspend("notes");
        assert_eq!(state.resume(None), (Tab::Recent, "notes".to_owned()));
        assert_eq!(state.files_root.as_ref(), Some(&root));
    }

    #[test]
    fn choosing_location_switches_to_files_but_cancel_keeps_source() {
        let mut state = State::default();
        state.tab = Tab::Recent;
        // A missing root or an empty query must not prevent cancellation.
        state.suspend("");
        assert!(state.suspended());
        assert_eq!(state.resume(None), (Tab::Recent, String::new()));
        state.tab = Tab::Downloads;
        state.suspend("pdf");
        let location = PathBuf::from("new");
        assert_eq!(state.resume(Some(location.clone())), (Tab::Files, "pdf".to_owned()));
        assert_eq!(state.files_root, Some(location));
    }
}
