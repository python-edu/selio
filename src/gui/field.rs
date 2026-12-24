//! Keep decrypted values separate from the picker's query and result cache.
use super::render::{ScaledFont, header_text, text, text_width};
use super::{Picker, Key, NamedKey, ModifiersState};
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
    value: String,
    cursor: usize,
    select_all: bool,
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
        Self { generator: None, id, original: None, state, value: String::new(), cursor: 0, select_all: false, visible: false }
    }

    fn password(&self) -> bool {
        self.id.rsplit('/').next().is_some_and(|s| s.eq_ignore_ascii_case("password"))
    }
    fn notes(&self) -> bool { self.id.ends_with("/notes") }
    pub(super) fn busy(&self) -> bool { matches!(self.state, State::Reading(..) | State::Saving(_)) }
    pub(super) fn saving(&self) -> bool { matches!(self.state, State::Saving(_)) }

    fn insert(&mut self, s: &str) -> bool {
        if s.is_empty() || s.contains('\0') || (!self.notes() && s.contains(['\n', '\r'])) {
            return false;
        }
        self.clear_selection();
        self.value.insert_str(self.cursor, s);
        self.cursor += s.len();
        true
    }

    fn clear_selection(&mut self) {
        if self.select_all {
            self.select_all = false;
            self.value.clear();
            self.cursor = 0;
        }
    }

    fn navigate(&mut self, key: NamedKey) {
        if self.select_all && matches!(key, NamedKey::Delete | NamedKey::Backspace) {
            self.clear_selection();
            return;
        }
        self.select_all = false;
        let before = &self.value[..self.cursor];
        let after = &self.value[self.cursor..];
        let start = before.rfind('\n').map_or(0, |i| i + 1);
        let end = self.cursor + after.find('\n').unwrap_or(after.len());
        match key {
            NamedKey::ArrowLeft => self.cursor = before.char_indices().next_back().map_or(0, |(i,_)| i),
            NamedKey::ArrowRight => self.cursor += after.chars().next().map_or(0, char::len_utf8),
            NamedKey::Home => self.cursor = start,
            NamedKey::End => self.cursor = end,
            NamedKey::ArrowUp | NamedKey::ArrowDown => {
                let col = before[start..].chars().count();
                let target = if key == NamedKey::ArrowUp && start > 0 {
                    before[..start-1].rfind('\n').map_or(0, |i| i+1)
                } else if key == NamedKey::ArrowDown && end < self.value.len() {
                    end + 1
                } else { return };
                self.cursor = target + self.value[target..].chars().take_while(|&c| c != '\n')
                    .take(col).map(char::len_utf8).sum::<usize>();
            }
            NamedKey::Backspace if self.cursor > 0 => {
                self.navigate(NamedKey::ArrowLeft);
                self.value.remove(self.cursor);
            }
            NamedKey::Delete if !after.is_empty() => { self.value.remove(self.cursor); }
            _ => {}
        }
    }

    fn request_save(&mut self) -> bool {
        if self.value.is_empty() { return false; }
        if self.original.is_some() && !matches!(self.state, State::Confirm) {
            self.state = State::Confirm;
            return false;
        }
        true
    }

    pub(super) fn click(&mut self, mouse: (f64, f64), width: f64, scale: f64) {
        if let Some(generator) = &mut self.generator { generator.click(mouse, width, scale); return; }
        if self.password() && matches!(self.state, State::Editing)
            && (20.0..56.0).contains(&((width - mouse.0) / scale))
            && (50.0..84.0).contains(&(mouse.1 / scale))
        { self.visible = !self.visible; }
    }
}

impl Picker {
    pub(super) fn field_key(&mut self, event: &KeyEvent) {
        let Some(field) = &mut self.field else { return };
        if field.saving() { return; }
        if let Some(generator) = &mut field.generator {
            self.error.clear();
            if event.logical_key == Key::Named(NamedKey::Escape) && !event.repeat {
                field.generator = None;
            } else {
                match generator.key(event, self.modifiers) {
                    Ok(Some(value)) => {
                        field.value = value;
                        field.cursor = field.value.len();
                        field.select_all = false;
                        field.generator = None;
                    }
                    Ok(None) => {}
                    Err(error) => self.error = error.into(),
                }
            }
            return;
        }
        if event.logical_key == Key::Named(NamedKey::Escape) && !event.repeat {
            self.error.clear();
            if matches!(field.state, State::Confirm) { field.state = State::Editing; }
            else { self.field = None; }
            return;
        }
        if !matches!(field.state, State::Editing | State::Confirm) { return; }
        self.error.clear();
        let ctrl = |s: &str| self.modifiers == ModifiersState::CONTROL
            && matches!(&event.logical_key, Key::Character(c) if c.eq_ignore_ascii_case(s));
        let enter = event.logical_key == Key::Named(NamedKey::Enter) && self.modifiers.is_empty();
        let confirming = matches!(field.state, State::Confirm);
        if !confirming && field.password() && ctrl("g") && !event.repeat {
            match selio::config::generator() {
                Ok(options) => field.generator = Some(super::generator::Generator::new(options)),
                Err(_) => self.error = "Invalid generator configuration".into(),
            }
            return;
        }
        if (enter && (confirming || !field.notes())) || (!confirming && field.notes() && ctrl("s")) {
            if event.repeat { return; }
            if field.value.is_empty() { self.error = "Enter a value".into(); return; }
            if field.request_save() {
                let Some(manager) = self.manager.clone() else { return };
                let id = field.id.clone();
                let value = field.value.clone();
                let original = field.original.clone();
                field.state = State::Saving(thread::spawn(move || {
                    manager.save_field(&id, &value, original.as_deref())
                }));
            }
        } else if confirming { return; }
        else if enter { field.insert("\n"); }
        else if ctrl("a") { field.select_all = true; field.cursor = field.value.len(); }
        else if ctrl("v") && !event.repeat {
            match selio::clipboard::paste() {
                Ok(s) if field.insert(&s) => {}
                Ok(_) => self.error = "Invalid clipboard value for this field".into(),
                Err(_) => self.error = "Clipboard unavailable".into(),
            }
        } else if let Some(s) = event.text.as_deref().filter(|s| super::accepts_text(self.modifiers, s)) {
            field.insert(s);
        } else if let Key::Named(key) = &event.logical_key {
            field.navigate(*key);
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
                    field.cursor = value.len();
                    field.original = Some(value.clone());
                    field.value = value;
                }
                _ => {
                    field.state = State::Failed;
                    self.error = "Cannot read this field. Esc to return".into();
                }
            },
            State::Saving(job) => match job.join() {
                Ok(Ok(())) => {
                    if field.original.is_none() { self.management.paths.push(field.id.clone()); }
                    let name = field.id.rsplit('/').next().unwrap_or_default().to_owned();
                    self.field = None;
                    self.manage_refresh();
                    self.selected = self.cached.iter().position(|s| *s == name).unwrap_or(0);
                }
                Ok(Err(e)) if e.kind() == io::ErrorKind::AlreadyExists => {
                    self.error = "Entry changed. Reopen Manage passwords".into();
                }
                _ => self.error = "Save failed. Check the store before retrying".into(),
            },
            _ => {}
        }
        if let Some(w) = &self.window { w.request_redraw(); }
    }
}

impl Field {
    pub(super) fn draw(&self, buf: &mut [u32], w: usize, h: usize, font: &ScaledFont, error: &str) {
        if let Some(generator) = &self.generator { generator.draw(buf, w, h, font, error); return; }
        let px = |n: usize| (n as f32 * font.scale).round() as usize;
        let label = if self.password() { "Password" } else { self.id.rsplit('/').next().unwrap_or_default() };
        let hint = if self.password() { "Ctrl+G" } else if self.notes() { "Ctrl+S" } else { "" };
        header_text(buf, w, h, font, px(20), label, 0xc5ad78);
        text(buf, w, h, font, w.saturating_sub(px(20) + text_width(font, hint)), px(31), hint, 0xaaaaaa);
        let rows = if self.notes() { (h.saturating_sub(px(100)) / px(24).max(1)).max(1) } else { 1 };
        let bottom = px(60) + rows * px(24);
        let status = match self.state {
            State::Reading(..) => "Reading…",
            State::Saving(_) => "Saving…",
            State::Confirm => "Overwrite entry?  Enter to confirm / Esc to edit",
            _ => error,
        };
        text(buf, w, h, font, px(20), bottom + px(26), status, 0xefc36b);
        if w <= px(100) || h < bottom || self.busy() || matches!(self.state, State::Failed) { return; }
        let bg = if self.select_all { 0x465747 } else { 0x2b2e33 };
        for y in px(50)..bottom { buf[y*w+px(20)..(y+1)*w-px(20)].fill(bg); }
        let masked;
        let (value, cursor) = if self.password() && !self.visible {
            masked = "•".repeat(self.value.chars().count());
            (masked.as_str(), self.value[..self.cursor].chars().count() * '•'.len_utf8())
        } else { (self.value.as_str(), self.cursor) };
        let before = &value[..cursor];
        let row = before.matches('\n').count();
        let col = before.rsplit('\n').next().unwrap_or_default().len();
        let first = (row+1).saturating_sub(rows);
        let width = w - px(if self.password() { 88 } else { 60 });
        for (i, line) in value.split('\n').skip(first).take(rows).enumerate() {
            let y = px(73) + i * px(24);
            let mut start = 0;
            if first + i == row {
                let mut advance = text_width(font, &line[..col]);
                for c in line[..col].chars() {
                    if advance <= width { break; }
                    advance -= font.font.metrics(c, 16.0 * font.scale).advance_width.round().max(0.0) as usize;
                    start += c.len_utf8();
                }
                let x = px(28) + advance;
                for line_y in y.saturating_sub(px(16))..y+px(3) { buf[line_y*w+x] = 0xefc36b; }
            }
            text(buf, w, h, font, px(28), y, &line[start..], 0xf0f0f0);
        }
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
    fn visibility_and_unicode() {
        let mut f = new("password");
        assert!(!f.visible);
        assert!(!f.request_save());
        f.click((964.0, 134.0), 1040.0, 2.0);
        assert!(f.insert(" ł🦀 "));
        f.navigate(NamedKey::ArrowLeft);
        f.navigate(NamedKey::Backspace);
        assert_eq!(f.value, " ł ");
        assert!(f.visible);
        assert!(!f.insert("one\ntwo"));
        assert!(f.request_save());
    }

    #[test]
    fn notes_and_confirmation() {
        let mut f = new("notes");
        assert!(f.insert("aą\nb"));
        f.original = Some(f.value.clone());
        f.navigate(NamedKey::ArrowUp);
        f.insert("!");
        assert_eq!(f.value, "a!ą\nb");
        assert!(!f.request_save());
        assert!(matches!(f.state, State::Confirm));
        assert!(f.request_save());
    }
}
