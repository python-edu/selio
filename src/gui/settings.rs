//! Settings pages and actions.
use super::Picker;

impl Picker {
    pub(super) fn settings_page(&mut self, page: u8) {
        if page == 1 || page == 2 { self.default_editor = selio::config::system_editor_label(); }
        self.settings = page; self.query.clear(); self.selected = 0; self.offset = 0; self.error.clear();
        self.entries = match page {
            0 => vec!["Passwords".into(), "Files".into(), "Set".into()],
            1 => vec!["Editor".into(), "Hidden files".into(), "Hidden directories".into(), "Excluded directories".into(), "Use exclusions".into(), "Password manager".into(), "Restore all defaults".into()],
            13 => vec!["Cancel".into(), "Confirm restore all defaults".into()],
            12 => vec!["auto".into(), "pass".into(), "gopass".into()],
            4 | 5 | 10 => vec!["No".into(), "Yes".into()],
            7 => vec!["Show current exclusions".into(), "Add directory name".into(), "Remove directory name".into(), "Clear list".into(), "Restore defaults".into()],
            9 | 11 => match selio::config::exclusions() { Ok(names) => names, Err(e) => { self.error = crate::diagnostic::message("Operation failed", &e); vec![] } },
            2 => {
                self.editors.clear();
                let mut rows = vec![self.default_editor.clone(), "Enter manually...".into()];
                for args in selio::config::candidates() {
                    let Ok(label) = shlex::try_join(args.iter().map(String::as_str)) else { continue; };
                    rows.push(label.clone()); self.editors.insert(label, args);
                }
                match selio::config::editor() {
                    Ok(args) if !args.is_empty() => {
                        let label = shlex::try_join(args.iter().map(String::as_str)).unwrap_or_else(|_| "Invalid editor command".into());
                        if !self.editors.contains_key(&label) { rows.push(label.clone()); self.editors.insert(label, args); }
                    }, Err(e) => self.error = crate::diagnostic::message("Operation failed", &e), _ => {}
                }
                rows
            },
            _ => vec![],
        };
        self.refresh();
    }
    fn save_editor(&mut self, args: Vec<String>) {
        match selio::config::save_editor(&args) {
            Ok(()) => { self.settings_page(1); self.error = "Editor saved".into(); },
            Err(e) => self.error = crate::diagnostic::message("Operation failed", &e),
        }
    }
    pub(super) fn activate_settings(&mut self) {
        if self.settings == 8 {
            let result = selio::config::exclusions().and_then(|mut names| {
                let name = self.query.trim().to_owned();
                if !names.contains(&name) { names.push(name); }
                selio::config::save_exclusions(Some(&names))
            });
            match result { Ok(()) => self.settings_page(7), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            return;
        }
        if self.settings == 3 {
            match shlex::split(&self.query) { Some(args) if !args.is_empty() => self.save_editor(args), _ => self.error = "Enter a valid editor command".into() }
            return;
        }
        let Some(entry) = self.cached.get(self.selected).cloned() else { return; };
        if self.settings == 11 { return; }
        if self.settings == 1 { self.settings_page(match entry.as_str() { "Editor" => 2, "Hidden files" => 4, "Hidden directories" => 5, "Excluded directories" => 7, "Password manager" => 12, "Restore all defaults" => 13, _ => 10 }); return; }
        if self.settings == 13 {
            if entry == "Confirm restore all defaults" {
                match selio::config::restore_all_defaults() {
                    Ok(()) => { self.settings_page(1); self.error = "Defaults restored".into(); },
                    Err(e) => self.error = crate::diagnostic::message("Operation failed", &e),
                }
            } else { self.settings_page(1); }
            return;
        }
        if self.settings == 12 {
            match selio::config::save_password_manager(&entry) { Ok(()) => self.settings_page(1), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            return;
        }
        if self.settings == 7 {
            match entry.as_str() {
                "Show current exclusions" => self.settings_page(11),
                "Add directory name" => self.settings_page(8),
                "Remove directory name" => self.settings_page(9),
                _ => match selio::config::save_exclusions(if entry == "Clear list" { Some(&[]) } else { None }) { Ok(()) => self.settings_page(7), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            }
            return;
        }
        if self.settings == 9 {
            let result = selio::config::exclusions().and_then(|mut names| { names.retain(|n| n != &entry); selio::config::save_exclusions(Some(&names)) });
            match result { Ok(()) => self.settings_page(9), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            return;
        }
        if self.settings == 10 {
            match selio::config::save_use_exclusions(entry == "Yes") { Ok(()) => self.settings_page(1), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            return;
        }
        if matches!(self.settings, 4 | 5) {
            let key = if self.settings == 4 { "hidden_files" } else { "hidden_directories" };
            match selio::config::save_hidden(key, entry == "Yes") { Ok(()) => { self.settings_page(1); self.error = "Setting saved".into(); }, Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            return;
        }
        if self.settings == 2 {
            match entry.as_str() {
                label if label == self.default_editor => self.save_editor(vec![]),
                "Enter manually..." => self.settings_page(3),
                _ => if let Some(args) = self.editors.get(&entry).cloned() { self.save_editor(args); },
            }
            return;
        }
    }
}
