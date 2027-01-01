//! Keep decrypted values separate from the picker's query and result cache.
use super::render::{ScaledFont, header_text, text, text_width};
use super::{Picker, NamedKey, shortcuts::{self, Action, Context, Bindings}, text_edit::{TextEdit, Input, Area, Pointer}};
use selio::pass::Manager;
use std::{io, sync::{Arc, atomic::{AtomicBool, Ordering}}, thread::{self, JoinHandle}};
use winit::event::KeyEvent;

enum State {
    Reading(Arc<AtomicBool>, JoinHandle<io::Result<String>>),
    Failed,
    Editing,
    Confirm,
    Saving(JoinHandle<io::Result<()>>),
}

pub(super) struct Field {
    generator: Option<super::generator::Generator>,
    id: String,
    original: Option<String>,
    value: TextEdit,
    visible: bool,
    state: State,
}

impl Drop for Field {
    fn drop(&mut self) {
        match std::mem::replace(&mut self.state, State::Failed) {
            State::Reading(cancel, job) => {
                cancel.store(true, Ordering::Relaxed);
                let _ = job.join();
            }
            State::Saving(job) => { let _ = job.join(); }
            _ => {}
        }
    }
}

impl Field {
    pub(super) fn open(id: String, existing: bool, manager: Manager) -> Self {
        let state = if existing {
            let path = id.clone();
            let cancel = Arc::new(AtomicBool::new(false));
            let token = cancel.clone();
            State::Reading(cancel, thread::spawn(move || {
                manager.read_field(&path, &|| token.load(Ordering::Relaxed))
            }))
        } else { State::Editing };
        Self { generator: None, id, original: None, state, value: TextEdit::default(), visible: false }
    }

    fn password(&self) -> bool {
        self.id.rsplit('/').next().is_some_and(|s| s.eq_ignore_ascii_case("password"))
    }
    fn notes(&self) -> bool { self.id.ends_with("/notes") }
    pub(super) fn help_lines(&self, bindings: &Bindings) -> Vec<(String, &'static str)> {
        let row = |key: &str, description: &'static str| (key.to_owned(), description);
        if self.generator.is_some() {
            let mut rows = vec![row("Tab / Shift+Tab", "Move between controls"), row("Space", "Toggle checkbox"), row("Enter", "Generate into password field"), row("Esc", "Cancel generator")];
            rows.extend(super::view::text_help(false));
            return rows;
        }
        match self.state {
            State::Reading(..) | State::Failed => return vec![row("Esc", "Cancel / return")],
            State::Saving(_) => return vec![row("—", "Saving; cannot interrupt")],
            State::Confirm => return vec![row("Enter", "Confirm overwrite"), row("Esc", "Continue editing")],
            State::Editing => {}
        }
        let mut rows = if self.notes() {
            vec![row("Enter", "Insert line break"), (bindings.label(Action::SaveNotes), "Save notes")]
        } else { vec![row("Enter", "Save value")] };
        if self.password() { rows.push((bindings.label(Action::Generate), "Open password generator")); }
        rows.push(row("Esc", "Cancel editing"));
        rows.extend(super::view::text_help(self.notes()));
        rows
    }
    pub(super) fn busy(&self) -> bool { matches!(self.state, State::Reading(..) | State::Saving(_)) }
    pub(super) fn saving(&self) -> bool { matches!(self.state, State::Saving(_)) }

    fn footer_actions(&self, bindings: &Bindings) -> Vec<(String,String)> {
        let item = |key: &str, action: &str| (key.to_owned(), action.to_owned());
        match self.state {
            State::Reading(..) => vec![item("Esc", " cancel reading")],
            State::Failed => vec![item("Esc", " return")],
            State::Saving(_) => vec![item("", "Saving — please wait")],
            State::Confirm => vec![item("Enter", " confirm overwrite"), item("Esc", " continue editing")],
            State::Editing => {
                let mut actions = if self.notes() {
                    vec![(bindings.label(Action::SaveNotes), " save".into()), item("Enter", " new line")]
                } else { vec![item("Enter", " save")] };
                if self.password() { actions.push((bindings.label(Action::Generate), " generate".into())); }
                actions.push(item("Esc", " cancel"));
                actions
            }
        }
    }

    fn input(&self) -> Input { if self.notes() { Input::Notes } else { Input::Single } }

    fn insert(&mut self, s: &str) -> bool {
        let input = self.input();
        self.value.insert(s, input)
    }

    fn request_save(&mut self) -> bool {
        if self.value.is_empty() { return false; }
        if self.original.is_some() && !matches!(self.state, State::Confirm) {
            self.state = State::Confirm;
            return false;
        }
        true
    }

    fn area(&self, width: usize, height: usize, font: &ScaledFont) -> Area {
        let px = |n: f32| (n * font.scale).round() as usize;
        Area { left: px(28.0), right: width.saturating_sub(px(if self.password() { 60.0 } else { 28.0 })),
            top: px(54.0), row_height: px(24.0).max(1), baseline: px(19.0),
            rows: if self.notes() { (height.saturating_sub(px(146.0))/px(24.0).max(1)).max(1) } else { 1 } }
    }

    fn toggle_eye(&mut self, mouse: (f64, f64), width: f64, scale: f64) -> bool {
        if self.password() && matches!(self.state, State::Editing)
            && (20.0..56.0).contains(&((width - mouse.0) / scale))
            && (50.0..84.0).contains(&(mouse.1 / scale))
        { self.visible = !self.visible; self.value.stop_drag(); true } else { false }
    }

    pub(super) fn pointer(&mut self, action: Pointer, mouse: (f64, f64), width: usize, height: usize, font: &ScaledFont) -> bool {
        if let Some(generator) = &mut self.generator { return generator.pointer(action, mouse, width, font); }
        if !matches!(self.state, State::Editing) { return false; }
        if matches!(action, Pointer::Press(_)) && self.toggle_eye(mouse, width as f64, font.scale as f64) { return true; }
        let area = self.area(width,height,font);
        let masked = self.password() && !self.visible;
        self.value.pointer(action,mouse,area,font,masked)
    }

    pub(super) fn stop_drag(&mut self) {
        self.value.stop_drag();
        if let Some(generator) = &mut self.generator { generator.stop_drag(); }
    }

}

impl Picker {
    pub(super) fn field_key(&mut self, event: &KeyEvent) {
        let Some(field) = &mut self.field else { return };
        if field.saving() { return; }
        if let Some(generator) = &mut field.generator {
            self.error.clear();
            if shortcuts::plain(event, self.modifiers, NamedKey::Escape) && !event.repeat {
                field.generator = None;
            } else {
                match generator.key(event, self.modifiers) {
                    Ok(Some(value)) => {
                        field.value.set(value);
                        field.generator = None;
                    }
                    Ok(None) => {}
                    Err(error) => self.error = error.into(),
                }
            }
            return;
        }
        if shortcuts::plain(event, self.modifiers, NamedKey::Escape) && !event.repeat {
            self.error.clear();
            if matches!(field.state, State::Confirm) { field.state = State::Editing; }
            else { self.field = None; }
            return;
        }
        if !matches!(field.state, State::Editing | State::Confirm) { return; }
        self.error.clear();
        let context = if field.password() { Some(Context::PasswordEditor) } else if field.notes() { Some(Context::Notes) } else { None };
        let action = context.and_then(|scope| self.shortcuts.action(scope, &event.logical_key, self.modifiers));
        let enter = shortcuts::plain(event, self.modifiers, NamedKey::Enter);
        let confirming = matches!(field.state, State::Confirm);
        if !confirming && action == Some(Action::Generate) && !event.repeat {
            field.value.stop_drag();
            match selio::config::generator() {
                Ok(options) => field.generator = Some(super::generator::Generator::new(options)),
                Err(_) => self.error = "Invalid generator configuration".into(),
            }
            return;
        }
        if (enter && (confirming || !field.notes())) || (!confirming && action == Some(Action::SaveNotes)) {
            if event.repeat { return; }
            if field.value.is_empty() { self.error = "Enter a value".into(); return; }
            field.value.stop_drag();
            if field.request_save() {
                let Some(manager) = self.manager.clone() else { return };
                let id = field.id.clone();
                let value = field.value.as_str().to_owned();
                let original = field.original.clone();
                field.state = State::Saving(thread::spawn(move || {
                    let _lock=super::sync::store_write_lock()?;
                    manager.save_field(&id, &value, original.as_deref())
                }));
            }
        } else if confirming { return; }
        else if enter { field.insert("\n"); }
        else {
            let input = field.input();
            if let Err(error) = field.value.key(event, self.modifiers, input, true) {
                self.error = error.into();
            }
        }
    }

    pub(super) fn poll_field(&mut self) {
        let Some(field) = &mut self.field else { return };
        match &field.state {
            State::Reading(_, job) if job.is_finished() => {}
            State::Saving(job) if job.is_finished() => {}
            _ => return,
        }
        match std::mem::replace(&mut field.state, State::Editing) {
            State::Reading(_, job) => match job.join() {
                Ok(Ok(value)) => {
                    field.original = Some(value.clone());
                    field.value.set(value);
                }
                _ => {
                    field.state = State::Failed;
                    self.error = "Cannot read this field. Esc to return".into();
                }
            },
            State::Saving(job) => match job.join() {
                Ok(Ok(())) => {
                    let id = field.id.clone();
                    let created = field.original.is_none();
                    self.field = None;
                    if self.page == super::Page::Passwords {
                        // Direct edit changes the value, not the existing identifier.
                        self.sync.local_store_changed(self.entries.len());
                        self.refresh();
                        self.selected = self.cached.iter().position(|s| *s == id).unwrap_or(0);
                        self.adjust();
                    } else {
                        if created { self.management.paths.push(id.clone()); }
                        self.sync.local_store_changed(self.management.paths.len());
                        let name = id.rsplit('/').next().unwrap_or_default();
                        self.manage_refresh();
                        self.selected = self.cached.iter().position(|s| s == name).unwrap_or(0);
                    }
                }
                Ok(Err(e)) if e.kind() == io::ErrorKind::AlreadyExists => {
                    self.error = "Entry changed. Reopen Manage passwords".into();
                }
                Ok(Err(e)) if e.to_string()==super::sync::STORE_BUSY => {
                    self.error=super::sync::STORE_BUSY.into();
                }
                Ok(Err(e)) if e.to_string()==selio::pass::MANUAL_SYNC_REQUIRED => {
                    self.error=selio::pass::MANUAL_SYNC_REQUIRED.into();
                }
                _ => self.error = "Save failed. Check the store before retrying".into(),
            },
            _ => {}
        }
        if let Some(w) = &self.window { w.request_redraw(); }
    }
}

impl Field {
    pub(super) fn draw(&mut self, buf: &mut [u32], w: usize, h: usize, font: &ScaledFont, error: &str, focused: bool, bindings: &Bindings) {
        if let Some(generator) = &mut self.generator { generator.draw(buf, w, h, font, error, focused); return; }
        let px = |n: usize| (n as f32 * font.scale).round() as usize;
        let label = if self.password() { "Password" } else { self.id.rsplit('/').next().unwrap_or_default() };
        let hint = "F1: Help";
        header_text(buf, w, h, font, px(20), label, 0xc5ad78);
        text(buf, w, h, font, w.saturating_sub(px(20) + text_width(font, hint)), px(31), hint, 0xaaaaaa);
        let area = self.area(w,h,font);
        let bottom = px(60) + area.rows * area.row_height;
        let status = match self.state {
            State::Reading(..) => "Reading…",
            State::Saving(_) => "Saving…",
            State::Confirm => "Overwrite this entry?",
            _ => error,
        };
        // Status/error and hints stay apart, including the multiline notes editor.
        let status_baseline = h.saturating_sub(px(45));
        text(buf, w, h, font, px(20), status_baseline, status, 0xefc36b);
        let mut items = self.footer_actions(bindings);
        if !self.saving() { items = super::render::with_quit_hint(items,w,font); }
        super::render::footer_hints(buf,w,h,font,&items);
        if w <= px(100) || h < bottom || self.busy() || matches!(self.state, State::Failed) { return; }
        let bg = 0x2b2e33;
        for y in px(50)..bottom { buf[y*w+px(20)..(y+1)*w-px(20)].fill(bg); }
        let masked = self.password() && !self.visible;
        self.value.draw(buf,w,h,font,area,masked,focused && matches!(self.state, State::Editing));
        if self.password() {
            // Draw the eye in logical coordinates, independent of font coverage.
            for y in px(50)..bottom {
                for x in w-px(56)..w-px(20) {
                    let dx = (w-x) as f32 / font.scale - 38.0;
                    let dy = y as f32 / font.scale - 67.0;
                    let edge = 7.0 * (1.0 - (dx / 12.0).powi(2));
                    let ink = (dy.abs()-edge).abs() < 1.0 || dx*dx+dy*dy < 10.0
                        || (!self.visible && (dx-dy).abs() < 1.2 && dx.abs() < 10.0);
                    buf[y*w+x] = if ink { 0xd0d3d6 } else { bg };
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn new(name: &str) -> Field {
        Field::open(format!("a/b/{name}"), false, Manager::Gopass)
    }

    #[test]
    fn footer_explains_all_save_and_cancel_states() {
        let bindings = Bindings::default();
        let mut f = new("user");
        assert_eq!(f.footer_actions(&bindings), vec![("Enter".to_owned()," save".to_owned()),("Esc".to_owned()," cancel".to_owned())]);
        f.state = State::Confirm;
        assert_eq!(f.footer_actions(&bindings)[0], ("Enter".to_owned()," confirm overwrite".to_owned()));
        let f = new("notes");
        assert_eq!(f.footer_actions(&bindings)[0].0, "Ctrl+S");
        assert!(f.footer_actions(&bindings).iter().any(|(key,action)| key == "Enter" && action == " new line"));
        let f = new("password");
        assert!(f.footer_actions(&bindings).iter().any(|(key,_)| key == "Ctrl+G"));
    }

    #[test]
    fn visibility_and_unicode() {
        let mut f = new("password");
        assert!(!f.visible);
        assert!(!f.request_save());
        assert!(f.toggle_eye((964.0, 134.0), 1040.0, 2.0));
        assert!(f.insert(" ł🦀 "));
        f.value.navigate(NamedKey::ArrowLeft,false,false,false);
        f.value.navigate(NamedKey::Backspace,false,false,false);
        assert_eq!(f.value.as_str(), " ł ");
        assert!(f.visible);
        assert!(!f.insert("one\ntwo"));
        assert!(f.request_save());
    }

    #[test]
    fn notes_and_confirmation() {
        let mut f = new("notes");
        assert!(f.insert("aą\nb"));
        f.original = Some(f.value.as_str().to_owned());
        f.value.navigate(NamedKey::ArrowUp,false,true,false);
        f.insert("!");
        assert_eq!(f.value.as_str(), "a!ą\nb");
        assert!(!f.request_save());
        assert!(matches!(f.state, State::Confirm));
        assert!(f.request_save());
    }
}
