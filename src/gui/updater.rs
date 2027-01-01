//! Minimal update dialog; checking and downloading never change the installation.
use super::{Picker, render::{self, ScaledFont}};
use crate::update::{self, Prepared, Release, InstallOutcome};
use std::{io, sync::{Arc, atomic::{AtomicBool, Ordering}}, thread::{self, JoinHandle}};
use winit::{event::KeyEvent, event_loop::ActiveEventLoop, keyboard::{Key, NamedKey}};

enum State {
    Checking(JoinHandle<io::Result<Option<Release>>>),
    Available(Release),
    Downloading(JoinHandle<io::Result<Prepared>>),
    Ready(Prepared),
    Installing(JoinHandle<io::Result<InstallOutcome>>),
    Message(String),
    Result(String, bool),
}

pub(super) struct Updater {
    source: String,
    state: State,
    cancel: Arc<AtomicBool>,
    quit_after_cancel: bool,
}

fn confirm_key(event: &KeyEvent, modifiers: winit::keyboard::ModifiersState) -> bool {
    !event.repeat && modifiers.is_empty() && event.logical_key == Key::Named(NamedKey::Enter)
}

impl Updater {
    pub(super) fn busy(&self) -> bool {
        self.cancellable() || matches!(self.state, State::Installing(_))
    }

    pub(super) fn can_quit(&self) -> bool { !matches!(self.state, State::Installing(_)) }

    fn cancellable(&self) -> bool {
        matches!(self.state, State::Checking(_) | State::Downloading(_))
    }

    fn back_hint(&self) -> Option<&'static str> {
        if self.cancellable() { Some("Esc: Cancel") }
        else if self.busy() { None }
        else { Some("Esc: Back") }
    }

    fn action(&self) -> Option<&'static str> {
        match self.state {
            State::Available(_) => Some("Enter: Download"),
            State::Ready(_) => Some("Enter: Install"),
            _ => None,
        }
    }

    pub(super) fn help_lines(&self) -> Vec<(String, &'static str)> {
        let mut rows = Vec::new();
        if let Some(action) = self.action() { rows.push(("Enter".into(), if action == "Enter: Download" { "Download and verify" } else { "Confirm installation" })); }
        if self.back_hint().is_some() { rows.push(("Esc".into(), if self.cancellable() { "Cancel operation" } else { "Return" })); }
        if self.busy() && !self.cancellable() { rows.push(("—".into(), "Installing; cannot interrupt")); }
        rows
    }

    fn footer_actions(&self) -> Vec<(bool, (String, String))> {
        let mut actions = Vec::new();
        if let Some(action) = self.action() {
            if let Some((key, description)) = action.split_once(':') {
                actions.push((true, (key.to_owned(), description.to_owned())));
            }
        }
        if let Some(back) = self.back_hint() {
            if let Some((key, description)) = back.split_once(':') {
                actions.push((false, (key.to_owned(), description.to_owned())));
            }
        }
        actions
    }

    pub(super) fn draw(&self, buf: &mut [u32], w: usize, h: usize, font: &ScaledFont) {
        let px = |n: f32| (n * font.scale).round() as usize;
        render::header_text(buf,w,h,font,px(20.0),"Set / Update",0xc5ad78);
        if h >= px(48.0) { buf[px(46.0)*w..px(48.0)*w].fill(0x494c50); }
        for (i,(label,value)) in [("Installed", update::VERSION), ("Variant",update::VARIANT), ("Source",&self.source)].into_iter().enumerate() {
            let y = px(82.0 + 26.0*i as f32);
            render::text(buf,w,h,font,px(20.0),y,label,0xa0a4aa);
            render::text(buf,w,h,font,px(132.0),y,value,0xdddddd);
        }
        let status = if self.cancel.load(Ordering::Relaxed) { "Cancelling...".into() } else { match &self.state {
            State::Checking(_) => "Checking for updates...".into(),
            State::Available(r) => format!("Available: {}", r.version),
            State::Downloading(_) => "Downloading and verifying...".into(),
            State::Ready(p) => format!("Ready to install: {}", p.release.version),
            State::Installing(_) => "Installing update...".into(),
            State::Message(text) | State::Result(text, _) => text.clone(),
        } };
        let color = match &self.state {
            State::Result(_, true) => 0x9acb8b,
            State::Result(_, false) => 0xdf8b80,
            _ => 0xc5ad78,
        };
        render::text(buf,w,h,font,px(20.0),px(184.0),&status,color);
        if matches!(self.state, State::Available(_) | State::Ready(_)) {
            render::text(buf,w,h,font,px(20.0),px(214.0),"Unsigned release – use only a trusted source.",0xdfab80);
        }
        let mut items: Vec<_> = self.footer_actions().into_iter().map(|(_, label)| label).collect();
        if self.can_quit() { items.push(("Ctrl+Q".into(), " quit".into())); }
        render::footer_hints(buf,w,h,font,&items);
    }

    fn clicked(&self, w: usize, h: usize, font: &ScaledFont, mouse: (f64,f64)) -> Option<bool> {
        let px = |n: f32| (n * font.scale).round() as usize;
        if mouse.1 < h.saturating_sub(px(34.0)) as f64 || mouse.1 >= h as f64 { return None; }
        let (actions, items): (Vec<_>, Vec<_>) = self.footer_actions().into_iter().unzip();
        let right = w.saturating_sub(px(20.0));
        for (area, action) in render::footer_positions(font,&items).into_iter().zip(actions) {
            if (area.start as f64..area.end.min(right) as f64).contains(&mouse.0) {
                return Some(action);
            }
        }
        None
    }
}

impl Picker {
    pub(super) fn open_update(&mut self) {
        self.query.stop_drag();
        let source = match selio::config::update_source() {
            Ok(source) => source,
            Err(e) => { self.error = crate::diagnostic::message("Invalid update source", &e); return; }
        };
        let url = source.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let token = cancel.clone();
        self.updater = Some(Updater { source, cancel, quit_after_cancel: false, state: State::Checking(thread::spawn(move || update::check(&url, &token))) });
    }

    pub(super) fn open_update_result(&mut self, status: &str, version: &str) {
        self.settings_page(super::SettingsPage::Root);
        let source = selio::config::update_source().unwrap_or_default();
        let (message, success) = update::result_notice(status, version, update::VERSION);
        if !success { crate::diagnostic::record("Update result needs attention", None); }
        self.updater = Some(Updater { source, quit_after_cancel: false, state: State::Result(message, success), cancel: Arc::new(AtomicBool::new(false)) });
    }

    pub(super) fn poll_update(&mut self, el: &ActiveEventLoop) {
        let Some(dialog) = &mut self.updater else { return; };
        let finished = match &dialog.state {
            State::Checking(job) => job.is_finished(),
            State::Downloading(job) => job.is_finished(),
            State::Installing(job) => job.is_finished(),
            _ => false,
        };
        if !finished { return; }
        if dialog.cancel.load(Ordering::Relaxed) {
            let quit = dialog.quit_after_cancel;
            // Join the completed worker and drop any prepared download before exiting.
            match std::mem::replace(&mut dialog.state, State::Message(String::new())) {
                State::Checking(job) => { let _ = job.join(); }
                State::Downloading(job) => { let _ = job.join(); }
                _ => {}
            }
            self.updater = None;
            if quit { el.exit(); }
            else if let Some(w) = &self.window { w.request_redraw(); }
            return;
        }
        dialog.state = match std::mem::replace(&mut dialog.state, State::Message(String::new())) {
            State::Checking(job) => match job.join() {
                Ok(Ok(Some(release))) => State::Available(release),
                Ok(Ok(None)) => State::Message("No newer version available.".into()),
                Ok(Err(e)) => {
                    crate::diagnostic::record("Update check failed", Some(e.kind()));
                    State::Message(format!("Check failed: {e}"))
                },
                Err(_) => State::Message("Update worker stopped.".into()),
            },
            State::Downloading(job) => match job.join() {
                Ok(Ok(prepared)) => State::Ready(prepared),
                Ok(Err(e)) => {
                    crate::diagnostic::record("Update download failed", Some(e.kind()));
                    State::Message(e.to_string())
                },
                Err(_) => State::Message("Update worker stopped.".into()),
            },
            State::Installing(job) => match job.join() {
                Ok(Ok(InstallOutcome::Restarting)) => { el.exit(); return; }
                #[cfg(unix)]
                Ok(Ok(InstallOutcome::NeedsRestart(version))) => State::Result(format!("Updated to {version}; reopen Selio manually."), false),
                Ok(Err(e)) => {
                    crate::diagnostic::record("Installation failed", Some(e.kind()));
                    State::Result(format!("Installation failed: {e}"), false)
                },
                Err(_) => State::Result("Installation worker stopped.".into(), false),
            },
            state => state,
        };
        if let Some(w) = &self.window { w.request_redraw(); }
    }

    fn update_action(&mut self) {
        let Some(mut dialog) = self.updater.take() else { return; };
        dialog.state = match dialog.state {
            State::Available(release) => {
                let token = dialog.cancel.clone();
                State::Downloading(thread::spawn(move || update::prepare(release, &token)))
            },
            State::Ready(prepared) => State::Installing(thread::spawn(move || update::install(prepared))),
            state => state,
        };
        self.updater = Some(dialog);
    }

    pub(super) fn update_key(&mut self, event: &KeyEvent, el: &ActiveEventLoop) {
        if super::shortcuts::ctrl(&event.logical_key, self.modifiers, "q") {
            if let Some(dialog) = &mut self.updater {
                if dialog.cancellable() {
                    dialog.quit_after_cancel = true;
                    dialog.cancel.store(true, Ordering::Relaxed);
                } else if dialog.can_quit() { el.exit(); }
            }
        } else if self.modifiers.is_empty() && event.logical_key == Key::Named(NamedKey::Escape) {
            self.close_update();
        } else if confirm_key(event, self.modifiers) {
            self.update_action();
        }
    }

    pub(super) fn close_update(&mut self) {
        // Keep a cancelled worker alive until it has stopped and cleaned its staging files.
        if let Some(dialog) = &self.updater {
            if dialog.busy() {
                if dialog.cancellable() { dialog.cancel.store(true, Ordering::Relaxed); }
                return;
            }
        }
        self.updater = None;
    }

    pub(super) fn update_click(&mut self) {
        let (Some(dialog), Some(w)) = (&self.updater, &self.window) else { return; };
        let size = w.inner_size();
        let font = ScaledFont { font: &self.font, scale: (w.scale_factor()*self.gui_scale) as f32 };
        match dialog.clicked(size.width as usize, size.height as usize, &font, self.mouse) {
            Some(true) => self.update_action(),
            Some(false) => self.close_update(),
            None => {},
        }
    }
}
