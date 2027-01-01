//! Confirm and remove one selected password identifier, without reading its value.
use super::{Picker, Page, Key, NamedKey, ModifiersState, render::{self, ScaledFont}};
use selio::pass::Manager;
use std::{io, thread::{self, JoinHandle}};
use unicode_segmentation::UnicodeSegmentation;
use winit::event::KeyEvent;

type ResultList = (Option<&'static str>, io::Result<Vec<String>>);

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

fn footer_actions(fits: bool) -> Vec<(bool, (String, String))> {
    let mut actions = Vec::new();
    if fits { actions.push((true, ("Enter".to_owned(), " delete".to_owned()))); }
    actions.push((false, ("Esc".to_owned(), " cancel".to_owned())));
    actions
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
        if running {
            render::footer_rule(buf,w,h,font);
            render::small_text(buf,w,h,font,px(font,20.0),y,"Please wait...",0xaaaaaa);
        } else {
            if !fits {
                render::text(buf,w,h,font,px(font,20.0),h.saturating_sub(px(font,46.0)),"Resize to see the full entry",0xefc36b);
            }
            let mut items: Vec<_> = footer_actions(fits).into_iter().map(|(_, label)| label).collect();
            items.push(("Ctrl+Q".into(), " quit".into()));
            render::footer_hints(buf,w,h,font,&items);
        }
    }

    fn click(&self, w: usize,h: usize,font: &ScaledFont, mouse: (f64,f64)) -> Action {
        let Self::Confirm { id, .. } = self else { return Action::None; };
        if !(h.saturating_sub(px(font,34.0)) as f64..h as f64).contains(&mouse.1) { return Action::None; }
        let (actions, items): (Vec<_>, Vec<_>) = footer_actions(layout(id,w,h,font).1).into_iter().unzip();
        let right = w.saturating_sub(px(font,20.0));
        for (area, delete) in render::footer_positions(font,&items).into_iter().zip(actions) {
            if (area.start as f64..area.end.min(right) as f64).contains(&mouse.0) {
                return if delete { Action::Delete } else { Action::Cancel };
            }
        }
        Action::None
    }
}

impl Picker {
    pub(super) fn can_delete(&self) -> bool {
        self.page == Page::Passwords && !self.help && self.manager.is_some() && self.password_list.is_none() && self.daily_pull.is_none()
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
                let job = thread::spawn(move || {
                    let result=super::sync::store_write_lock().and_then(|_lock|manager.delete_entry(&path));
                    match result {
                        Ok(entries) => (None, Ok(entries)),
                        Err(e) if e.to_string()==super::sync::STORE_BUSY => (Some(super::sync::STORE_BUSY), manager.entries()),
                        Err(e) if e.to_string()==selio::pass::MANUAL_SYNC_REQUIRED => (Some(selio::pass::MANUAL_SYNC_REQUIRED), manager.entries()),
                        Err(e) => (Some(selio::pass::commit_error_message(&e).unwrap_or("Delete failed or could not be verified. Check the store")), manager.entries()),
                    }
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
            Ok((error, Ok(entries))) => {
                self.entries = entries;
                self.sync.local_store_changed(self.entries.len());
                self.refresh();
                self.adjust();
                if let Some(message)=error {
                    if message!=selio::pass::MANUAL_SYNC_REQUIRED && message!=super::sync::STORE_BUSY {crate::diagnostic::record("Password deletion could not be verified", None);}
                    self.error = message.into();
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
    fn footer_never_offers_delete_for_clipped_identifier() {
        assert!(!footer_actions(false).iter().any(|(delete,_)| *delete));
        assert_eq!(footer_actions(true).iter().map(|(delete,_)| *delete).collect::<Vec<_>>(), vec![true, false]);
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
