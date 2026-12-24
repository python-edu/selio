//! Browse independent entries without decrypting them.
use super::{Page, Picker};
use selio::pass::valid_field_component as valid_name;

#[derive(Default)]
pub(super) struct Browser {
    pub(super) paths: Vec<String>,
    scope: Vec<String>,
}
impl Browser {
    pub(super) fn heading(&self) -> String {
        format!("Manage passwords / {}", if self.scope.is_empty() { "Groups".into() } else { self.scope.join(" / ") })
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
        if self.management.scope.pop().is_some() { self.manage_refresh(); } else { self.menu(); }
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
