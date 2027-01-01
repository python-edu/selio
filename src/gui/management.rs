//! Browse independent entries without decrypting them.
use super::{Page, Picker};
use selio::pass::valid_field_component as valid_name;

// Only identifiers and the search query are retained; never decrypted values.
#[derive(Default)]
pub(super) struct Bookmark {
    query: String,
    selected: Option<String>,
}
impl Bookmark {
    fn new(query: &str, rows: &[String], selected: usize) -> Self {
        Self { query: query.to_owned(), selected: rows.get(selected).cloned() }
    }
    fn index(&self, rows: &[String]) -> usize {
        self.selected.as_ref().and_then(|id| rows.iter().position(|row| row == id)).unwrap_or(0)
    }
}

fn editable_id(id: &str) -> bool {
    !id.starts_with('-') && id.split('/').count() == 3 && id.split('/').all(valid_name)
}

#[derive(Default)]
pub(super) struct Browser {
    pub(super) paths: Vec<String>,
    scope: Vec<String>,
}
impl Browser {
    pub(super) fn heading(&self) -> String {
        if self.scope.is_empty() { "Groups".into() } else { self.scope.join(" / ") }
    }
    pub(super) fn fields_page(&self) -> bool { self.scope.len() == 2 }
    pub(super) fn missing(&self, field: &str) -> bool {
        self.fields_page() && !self.paths.iter().any(|path| {
            let mut parts = path.split('/');
            parts.next() == Some(self.scope[0].as_str()) && parts.next() == Some(self.scope[1].as_str()) && parts.next() == Some(field) && parts.next().is_none()
        })
    }
    fn rows(&self, fields: &[String]) -> Vec<String> {
        let mut rows = std::collections::BTreeSet::new();
        for path in &self.paths {
            let parts: Vec<_> = path.split('/').collect();
            if parts.len() != 3 || !parts.iter().zip(&self.scope).all(|(a,b)| *a == b.as_str()) { continue; }
            rows.insert(parts[self.scope.len()].to_owned());
        }
        if self.scope.len() == 2 {
            let mut labels: Vec<_> = fields.iter().filter(|f| rows.contains(*f)).cloned().collect();
            labels.extend(rows.into_iter().filter(|f| !fields.contains(f)));
            labels.extend(fields.iter().filter(|f| self.missing(f)).cloned());
            labels
        } else { rows.into_iter().collect() }
    }
}

impl Picker {
    pub(super) fn begin_password_management(&mut self) {
        if self.daily_pull.is_some() {self.error="Automatic download in progress; passwords can still be copied".into();return;}
        if self.page != Page::Passwords || self.password_list.is_some() || self.manager.is_none() { return; }
        self.password_bookmark = Some(Bookmark::new(self.query.as_str(), &self.cached, self.selected));
        self.management = Browser { paths: std::mem::take(&mut self.entries), scope: Vec::new() };
        self.manage_refresh();
    }

    pub(super) fn return_to_passwords(&mut self) {
        self.password_list = None;
        let bookmark = self.password_bookmark.take().unwrap_or_default();
        if self.manager.is_none() {
            self.load();
            self.query.set(bookmark.query);
            self.refresh();
            return;
        }
        let entries = std::mem::take(&mut self.management.paths);
        self.reset_page(Page::Passwords);
        self.entries = entries;
        self.search_settings = selio::config::password_search_settings().ok();
        self.query.set(bookmark.query.clone());
        self.refresh();
        self.selected = bookmark.index(&self.cached);
        self.adjust();
    }

    pub(super) fn edit_selected_password(&mut self) {
        if self.daily_pull.is_some() {self.error="Automatic download in progress; passwords can still be copied".into();return;}
        if self.page != Page::Passwords || self.password_list.is_some() { return; }
        let (Some(manager), Some(id)) = (self.manager.clone(), self.cached.get(self.selected).cloned()) else { return };
        // Use the existing independent-field editor only for its supported hierarchy.
        if !editable_id(&id) { self.error = "Editing requires a group / subject / field entry".into(); return; }
        self.error.clear();
        self.query.stop_drag();
        self.field = Some(super::field::Field::open(id, true, manager));
    }

    pub(super) fn manage_refresh(&mut self) {
        self.reset_page(Page::Manage);
        match selio::config::password_fields() {
            Ok(fields) => self.entries = self.management.rows(&fields),
            Err(e) => self.error = crate::diagnostic::message("Invalid password fields", &e),
        }
        self.refresh();
    }
    pub(super) fn manage_select(&mut self, entry: &str) {
        let Some(manager) = self.manager.clone() else { return };
        if !valid_name(entry) || (self.management.scope.is_empty() && entry.starts_with('-')) {
            self.error = "Invalid entry name".into();
            return;
        }
        if self.management.scope.len() < 2 {
            self.management.scope.push(entry.to_owned());
            self.manage_refresh();
        } else {
            let id = format!("{}/{}", self.management.scope.join("/"), entry);
            self.error.clear();
            self.field = Some(super::field::Field::open(id, !self.management.missing(entry), manager));
        }
    }
    pub(super) fn manage_back(&mut self) {
        if self.management.scope.pop().is_some() { self.manage_refresh(); } else { self.return_to_passwords(); }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        assert!(valid_name("new group"));
        assert!(valid_name("zażółć"));
        for name in ["", ".", "..", "a/b", "a\\b", " a", "a.", "a:b"] {
            assert!(!valid_name(name));
        }
    }
    #[test]
    fn bookmark_preserves_identity_not_row_number() {
        let original = vec!["a/b/password".into(), "c/d/password".into()];
        let saved = Bookmark::new("pass", &original, 1);
        assert_eq!(saved.query, "pass");
        assert_eq!(saved.index(&["c/d/password".into(), "a/b/password".into()]), 0);
        assert_eq!(saved.index(&["a/b/password".into(), "c/d/password".into()]), 1);
        assert_eq!(saved.index(&[]), 0);
    }
    #[test]
    fn direct_edit_respects_existing_field_contract() {
        assert!(editable_id("a/b/password"));
        for id in ["legacy", "a/b", "a/b/c/d", "-a/b/c", "a/../c", "a/b/*"] {
            assert!(!editable_id(id));
        }
    }
    #[test]
    fn hierarchy() {
        let mut browser = Browser { paths: vec!["shops/allegro/password".into(), "shops/amazon/email".into(), "shops/allegro/token".into(), "shops/allegro/custom".into(), "legacy".into()], scope: vec![] };
        let fields = ["password", "user", "email", "url", "token", "notes"].map(str::to_owned);
        assert_eq!(browser.rows(&fields), ["shops"]);
        browser.scope.push("shops".into());
        assert_eq!(browser.rows(&fields), ["allegro", "amazon"]);
        browser.scope.push("allegro".into());
        assert!(!browser.missing("token"));
        assert!(browser.missing("email"));
        assert_eq!(browser.rows(&fields), ["password", "token", "custom", "user", "email", "url", "notes"]);
    }
}
