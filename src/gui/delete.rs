//! Confirm and remove one selected password identifier, without reading its value.
use super::{Picker, Page, Key, NamedKey, ModifiersState, render::{self, ScaledFont}};
use selio::pass::Manager;
use std::{io, thread::{self, JoinHandle}};
use unicode_segmentation::UnicodeSegmentation;
use winit::event::KeyEvent;

const DELETE: &str = "Enter: delete";
const CANCEL: &str = "Esc: cancel";

type ResultList = (bool, io::Result<Vec<String>>);

pub(super) enum Deletion {
    Confirm { id: String, manager: Manager },
    Running { id: String, job: JoinHandle<ResultList> },
}

#[derive(Debug, PartialEq, Eq)]
enum Action { Delete, Cancel, None }

fn key_action(key: &Key, modifiers: ModifiersState, repeat: bool) -> Action {
    if repeat || !modifiers.is_empty() { return Action::None; }
    match key {
        Key::Named(NamedKey::Enter) => Action::Delete,
        Key::Named(NamedKey::Escape) => Action::Cancel,
        _ => Action::None,
    }
}

// Split without dropping any characters, including Unicode and separators.
fn wrap_path(id: &str, width: usize, measure: impl Fn(&str) -> usize) -> Vec<&str> {
    let mut rows = Vec::new();
    let mut start = 0;
    let mut used = 0usize;
    for (i, grapheme) in id.grapheme_indices(true) {
        let size = measure(grapheme);
        if i > start && used.saturating_add(size) > width {
            rows.push(&id[start..i]);
            start = i;
            used = 0;
        }
        used = used.saturating_add(size);
    }
    rows.push(&id[start..]);
    rows
}

fn px(font: &ScaledFont, n: f32) -> usize { (n*font.scale).round() as usize }

fn layout<'a>(id: &'a str, w: usize, h: usize, font: &ScaledFont) -> (Vec<&'a str>, bool) {
    let width = w.saturating_sub(px(font, 44.0));
    let rows = wrap_path(id, width, |s| render::text_width(font,s));
    let fits = rows.iter().all(|row| render::text_width(font,row) <= width)
        && px(font, 82.0).saturating_add(rows.len().saturating_sub(1)*px(font,24.0)) < h.saturating_sub(px(font,60.0));
    (rows, fits)
}

fn action_positions(font: &ScaledFont) -> (usize, usize) {
    let x = px(font,20.0);
    (x, x + render::text_width(font,DELETE) + px(font,36.0))
}

pub(super) fn hint_x(w: usize, font: &ScaledFont, hint: &str) -> usize {
    w.saturating_sub(px(font,24.0) + render::text_width(font,hint))
}

pub(super) fn hint_hit(w: usize, h: usize, font: &ScaledFont, mouse: (f64,f64), hint: &str) -> bool {
    (hint_x(w,font,hint) as f64..w.saturating_sub(px(font,20.0)) as f64).contains(&mouse.0)
        && (h.saturating_sub(px(font,34.0)) as f64..h as f64).contains(&mouse.1)
}

impl Deletion {
    pub(super) fn running(&self) -> bool { matches!(self, Self::Running { .. }) }
    pub(super) fn draw(&self, buf: &mut [u32], w: usize, h: usize, font: &ScaledFont) {
        let (id, running) = match self {
            Self::Confirm { id, .. } => (id, false),
            Self::Running { id, .. } => (id, true),
        };
        let (rows, fits) = layout(id,w,h,font);
        render::header_text(buf,w,h,font,px(font,20.0),if running { "Deleting entry..." } else { "Delete entry?" },0xdf8b80);
        let y = h.saturating_sub(px(font,12.0));
        for (i,row) in rows.iter().enumerate() {
            let baseline = px(font,82.0)+i*px(font,24.0);
            if baseline >= h.saturating_sub(px(font,60.0)) { break; }
            render::text(buf,w,h,font,px(font,20.0),baseline,row,0xc5ad78);
        }
        let top = h.saturating_sub(px(font,34.0));
        if top < h { buf[top*w..(top+1)*w].fill(0x414449); }
        if running {
            render::text(buf,w,h,font,px(font,20.0),y,"Please wait...",0xaaaaaa);
        } else {
            let (delete,cancel) = action_positions(font);
            if fits { render::text(buf,w,h,font,delete,y,DELETE,0x9acb8b); }
            else { render::text(buf,w,h,font,delete,top.saturating_sub(px(font,12.0)),"Resize to see the full entry",0xefc36b); }
            render::text(buf,w,h,font,cancel,y,CANCEL,0xaaaaaa);
        }
    }

    fn click(&self, w: usize,h: usize,font: &ScaledFont, mouse: (f64,f64)) -> Action {
        let Self::Confirm { id, .. } = self else { return Action::None; };
        if !(h.saturating_sub(px(font,34.0)) as f64..h as f64).contains(&mouse.1) { return Action::None; }
        let (delete,cancel) = action_positions(font);
        let hit = |x: usize, label: &str| (x as f64..(x+render::text_width(font,label)) as f64).contains(&mouse.0);
        if hit(cancel,CANCEL) { Action::Cancel }
        else if hit(delete,DELETE) && layout(id,w,h,font).1 { Action::Delete }
        else { Action::None }
    }
}

impl Picker {
    pub(super) fn delete_hint_label(&self) -> String {
        format!("{}: delete", self.shortcuts.label(super::Action::DeletePassword))
    }

    pub(super) fn can_delete(&self) -> bool {
        self.page == Page::Passwords && !self.help && self.manager.is_some() && self.password_list.is_none()
            && self.copy_result.is_none() && self.deletion.is_none() && self.cached.get(self.selected).is_some()
    }

    pub(super) fn request_delete(&mut self) {
        if !self.can_delete() { return; }
        let (Some(id), Some(manager)) = (self.cached.get(self.selected).cloned(), self.manager.clone()) else { return; };
        self.query.stop_drag();
        self.deletion = Some(Deletion::Confirm { id, manager });
    }

    fn delete_action(&mut self, action: Action) {
        let Some(Deletion::Confirm { id, .. }) = &self.deletion else { return; };
        match action {
            Action::None => {}
            Action::Cancel => self.deletion = None,
            Action::Delete => {
                let Some(w) = &self.window else { return; };
                let size = w.inner_size();
                let font = ScaledFont { font: &self.font, scale: (w.scale_factor()*self.gui_scale) as f32 };
                if !layout(id,size.width as usize,size.height as usize,&font).1 { return; }
                let Some(Deletion::Confirm { id, manager }) = self.deletion.take() else { return; };
                let path = id.clone();
                let job = thread::spawn(move || match manager.delete_entry(&path) {
                    Ok(entries) => (true, Ok(entries)),
                    Err(_) => (false, manager.entries()),
                });
                self.deletion = Some(Deletion::Running { id, job });
                self.error.clear();
            }
        }
    }

    pub(super) fn delete_key(&mut self, event: &KeyEvent) {
        self.delete_action(key_action(&event.logical_key,self.modifiers,event.repeat));
    }

    pub(super) fn delete_click(&mut self) {
        let (Some(dialog), Some(w)) = (&self.deletion,&self.window) else { return; };
        let size = w.inner_size();
        let font = ScaledFont { font: &self.font, scale: (w.scale_factor()*self.gui_scale) as f32 };
        let action = dialog.click(size.width as usize,size.height as usize,&font,self.mouse);
        self.delete_action(action);
    }

    pub(super) fn poll_delete(&mut self) {
        if !matches!(&self.deletion, Some(Deletion::Running { job, .. }) if job.is_finished()) { return; }
        let Some(Deletion::Running { job, .. }) = self.deletion.take() else { return; };
        match job.join() {
            Ok((success, Ok(entries))) => {
                self.entries = entries;
                self.refresh();
                self.adjust();
                if !success {
                    crate::diagnostic::record("Password deletion could not be verified", None);
                    self.error = "Delete failed or could not be verified. Check the store".into();
                }
            }
            _ => {
                self.entries.clear();
                self.cached.clear();
                self.count = 0;
                self.manager = None;
                crate::diagnostic::record("Password deletion refresh failed", None);
                self.error = "Cannot refresh passwords. Reopen Passwords".into();
            }
        }
        if let Some(w) = &self.window { w.request_redraw(); }
    }

    pub(super) fn finish_delete_on_drop(&mut self) {
        if let Some(Deletion::Running { job, .. }) = self.deletion.take() { let _ = job.join(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delete_confirmation_requires_separate_unmodified_press() {
        let enter = Key::Named(NamedKey::Enter);
        let esc = Key::Named(NamedKey::Escape);
        assert_eq!(key_action(&enter,ModifiersState::empty(),false),Action::Delete);
        assert_eq!(key_action(&enter,ModifiersState::empty(),true),Action::None);
        assert_eq!(key_action(&enter,ModifiersState::CONTROL,false),Action::None);
        assert_eq!(key_action(&esc,ModifiersState::empty(),false),Action::Cancel);
        assert_eq!(key_action(&Key::Named(NamedKey::Delete),ModifiersState::empty(),false),Action::None);
    }
    #[test]
    fn full_path_wrap_preserves_graphemes() {
        let id = "a/e\u{301}/🦀/long";
        let rows = wrap_path(id,3,|s| s.graphemes(true).count());
        assert_eq!(rows.concat(),id);
        assert!(rows.iter().all(|s| s.graphemes(true).count() <= 3));
        assert!(rows.iter().any(|s| s.contains("e\u{301}")));
    }
}
