//! Settings pages and actions.
use super::{Page, Picker, SettingsPage::{self, *}};

impl Picker {
    pub(super) fn settings_page(&mut self, page: SettingsPage) {
        if matches!(page, Root | Editor) { self.default_editor = selio::config::system_editor_label(); }
        self.reset_page(Page::Settings(page));
        self.entries = match page {
            Root => vec!["Editor".into(), "Hidden files".into(), "Hidden directories".into(), "Excluded directories".into(), "Use exclusions".into(), "Password manager".into(), "Global file chooser".into(), "Update".into(), "Restore all defaults".into()],
            RestoreDefaults => vec!["Cancel".into(), "Confirm restore all defaults".into()],
            GlobalFileChooser => if cfg!(target_os = "linux") { vec!["System default".into(), "Selio".into()] } else if cfg!(windows) { vec!["System default".into(), "Selio (clipboard)".into()] } else { vec!["System default".into()] },
            PasswordManager => vec!["auto".into(), "pass".into(), "gopass".into()],
            HiddenFiles | HiddenDirectories | UseExclusions => vec!["No".into(), "Yes".into()],
            Exclusions => vec!["Show current exclusions".into(), "Add directory name".into(), "Remove directory name".into(), "Clear list".into(), "Restore defaults".into()],
            RemoveExclusion | CurrentExclusions => match selio::config::exclusions() { Ok(names) => names, Err(e) => { self.error = crate::diagnostic::message("Operation failed", &e); vec![] } },
            Editor => {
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
            ManualEditor | AddExclusion => vec![],
        };
        self.refresh();
    }
    fn save_editor(&mut self, args: Vec<String>) {
        match selio::config::save_editor(&args) {
            Ok(()) => { self.settings_page(Root); self.error = "Editor saved".into(); },
            Err(e) => self.error = crate::diagnostic::message("Operation failed", &e),
        }
    }
    pub(super) fn activate_settings(&mut self) {
        let Page::Settings(page) = self.page else { return; };
        if page == AddExclusion {
            let result = selio::config::exclusions().and_then(|mut names| {
                let name = self.query.trim().to_owned();
                if !names.contains(&name) { names.push(name); }
                selio::config::save_exclusions(Some(&names))
            });
            match result { Ok(()) => self.settings_page(Exclusions), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            return;
        }
        if page == ManualEditor {
            match super::editor::arguments(&self.query) { Some(args) if !args.is_empty() => self.save_editor(args), _ => self.error = "Enter a valid editor command".into() }
            return;
        }
        let Some(entry) = self.cached.get(self.selected).cloned() else { return; };
        if page == CurrentExclusions { return; }
        if page == Root && entry == "Update" { self.open_update(); return; }
        if page == Root { self.settings_page(match entry.as_str() { "Editor" => Editor, "Hidden files" => HiddenFiles, "Hidden directories" => HiddenDirectories, "Excluded directories" => Exclusions, "Password manager" => PasswordManager, "Global file chooser" => GlobalFileChooser, "Restore all defaults" => RestoreDefaults, _ => UseExclusions }); return; }
        if page == RestoreDefaults {
            if entry == "Confirm restore all defaults" {
                match selio::config::restore_all_defaults() {
                    Ok(()) => { self.shortcuts = Default::default(); self.shortcut_warning = false; self.settings_page(Root); self.error = "Defaults restored".into(); },
                    Err(e) => self.error = crate::diagnostic::message("Operation failed", &e),
                }
            } else { self.settings_page(Root); }
            return;
        }
        if page == GlobalFileChooser {
            let mode = match entry.as_str() { "Selio" => "selio", "Selio (clipboard)" => "clipboard", _ => "system" };
            match selio::config::save_global_file_chooser(mode) {
                Ok(()) => { self.settings_page(Root); self.error = if mode == "clipboard" { "Alt+O: Pick files; Ctrl+V: paste in target app".into() } else { "Global file chooser saved".into() }; },
                Err(e) => self.error = e.to_string().lines().next().unwrap_or("Portal setup failed").chars().take(160).collect(),
            }
            return;
        }
        if page == PasswordManager {
            match selio::config::save_password_manager(&entry) { Ok(()) => self.settings_page(Root), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            return;
        }
        if page == Exclusions {
            match entry.as_str() {
                "Show current exclusions" => self.settings_page(CurrentExclusions),
                "Add directory name" => self.settings_page(AddExclusion),
                "Remove directory name" => self.settings_page(RemoveExclusion),
                _ => match selio::config::save_exclusions(if entry == "Clear list" { Some(&[]) } else { None }) { Ok(()) => self.settings_page(Exclusions), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            }
            return;
        }
        if page == RemoveExclusion {
            let result = selio::config::exclusions().and_then(|mut names| { names.retain(|n| n != &entry); selio::config::save_exclusions(Some(&names)) });
            match result { Ok(()) => self.settings_page(RemoveExclusion), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            return;
        }
        if page == UseExclusions {
            match selio::config::save_use_exclusions(entry == "Yes") { Ok(()) => self.settings_page(Root), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            return;
        }
        if matches!(page, HiddenFiles | HiddenDirectories) {
            let key = if page == HiddenFiles { "hidden_files" } else { "hidden_directories" };
            match selio::config::save_hidden(key, entry == "Yes") { Ok(()) => { self.settings_page(Root); self.error = "Setting saved".into(); }, Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            return;
        }
        if page == Editor {
            match entry.as_str() {
                label if label == self.default_editor => self.save_editor(vec![]),
                "Enter manually..." => self.settings_page(ManualEditor),
                _ => if let Some(args) = self.editors.get(&entry).cloned() { self.save_editor(args); },
            }
            return;
        }
    }
}
