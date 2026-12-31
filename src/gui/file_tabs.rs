//! Source navigation is shared by ordinary Files and the caller-owned Pick.
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Tab { #[default] Files, Recent, Downloads, Network }
impl Tab {
    pub(super) const ALL: [Self; 4] = [Self::Files, Self::Recent, Self::Downloads, Self::Network];
    pub(super) fn label(self) -> &'static str {
        match self { Self::Files => "Files", Self::Recent => "Recent", Self::Downloads => "Downloads", Self::Network => "Network" }
    }
    pub(super) fn dated(self) -> bool { matches!(self, Self::Downloads | Self::Network) }
    pub(super) fn next(self, reverse: bool) -> Self {
        let index = Self::ALL.iter().position(|&t| t == self).unwrap();
        Self::ALL[(index + if reverse { Self::ALL.len() - 1 } else { 1 }) % Self::ALL.len()]
    }
}

/// The Files tab remembers its scope independently of Downloads and Recent.
/// A suspended query belongs to the source, not the temporary location list
/// or main menu. File marks are kept separately in pick::State.
#[derive(Default)]
pub(super) struct State {
    pub(super) tab: Tab,
    pub(super) files_root: Option<PathBuf>,
    pub(super) network_share: Option<PathBuf>,
    pub(super) network_scope: Option<PathBuf>,
    pub(super) network_roots: Vec<PathBuf>,
    pub(super) source_error: Option<String>,
    saved_query: Option<String>,
}

impl State {
    pub(super) fn remember_root(&mut self, root: &Path) {
        self.source_error = None;
        if self.tab == Tab::Files { self.files_root = Some(root.to_path_buf()); }
        if self.tab == Tab::Network { self.network_scope = Some(root.to_path_buf()); }
    }

    pub(super) fn select_share(&mut self, root: PathBuf) {
        self.tab = Tab::Network;
        self.network_share = Some(root.clone());
        self.network_scope = Some(root);
    }

    pub(super) fn current_share_scope(&self) -> Option<PathBuf> {
        let share = self.network_share.as_ref()?;
        if !self.network_roots.contains(share) { return None; }
        Some(self.network_scope.as_ref().filter(|p| p.starts_with(share)).unwrap_or(share).clone())
    }

    pub(super) fn share_entries(&self) -> Vec<(String, PathBuf)> {
        let mut result = Vec::<(String, PathBuf)>::new();
        for path in &self.network_roots {
            let base = selio::files::display_path(path);
            let mut label = base.clone();
            let mut suffix = 2;
            while result.iter().any(|(s, _)| s == &label) {
                label = format!("{base} [{suffix}]"); suffix += 1;
            }
            result.push((label, path.clone()));
        }
        result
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
        assert_eq!(Tab::Downloads.next(false), Tab::Network);
        assert_eq!(Tab::Network.next(false), Tab::Files);
        assert_eq!(Tab::Files.next(true), Tab::Network);
        assert_eq!(Tab::Network.next(true), Tab::Downloads);
        assert!(Tab::Network.dated() && Tab::Downloads.dated());
        assert!(!Tab::Files.dated() && !Tab::Recent.dated());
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
    fn network_retains_share_scope_separately() {
        let mut state = State::default();
        let files = PathBuf::from("files");
        let share = PathBuf::from("share");
        let other = PathBuf::from("other");
        state.remember_root(&files);
        state.network_roots = vec![share.clone(), other.clone()];
        state.select_share(share.clone());
        let entries = state.share_entries();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].1, share);
        state.remember_root(&share.join("nested"));
        assert_eq!(state.current_share_scope(), Some(share.join("nested")));
        assert_eq!(state.files_root, Some(files));
        state.network_roots = vec![other.clone()];
        assert_eq!(state.current_share_scope(), None);
        state.select_share(other.clone());
        assert_eq!(state.current_share_scope(), Some(other));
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
