//! Background operations and event-loop polling.
use super::Picker;
use std::io;
use std::time::{Duration, Instant};
use winit::event_loop::{ActiveEventLoop, ControlFlow};

pub(super) type PasswordList = ListJob<(Vec<String>, selio::pass::Manager, bool)>;
pub(super) type ApplicationList = ListJob<ApplicationBatch>;
pub(super) struct ApplicationBatch {
    pub(super) apps: Vec<selio::applications::Application>,
    pub(super) complete: bool,
}
pub(super) type WindowList = ListJob<Vec<selio::windows::Target>>;

pub(super) struct ListJob<T> {
    pub(super) receiver: std::sync::mpsc::Receiver<io::Result<T>>,
    pub(super) cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(super) worker: Option<std::thread::JoinHandle<()>>,
}
impl<T> Drop for ListJob<T> {
    fn drop(&mut self) {
        self.cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(worker) = self.worker.take() { let _ = worker.join(); }
    }
}

impl Picker {
    pub(super) fn busy(&self) -> bool {
        if self.sync.setting_busy() || self.updater.as_ref().is_some_and(super::updater::Updater::busy) { return true; }
        #[cfg(feature = "password-edit")]
        if self.field.as_ref().is_some_and(super::field::Field::busy) { return true; }
        #[cfg(feature = "password-edit")]
        if self.deletion.as_ref().is_some_and(super::delete::Deletion::running) { return true; }
        (self.network_active() && self.network_list.is_some()) || self.password_list.is_some() || self.application_list.is_some() || self.window_list.is_some() || self.application_launch.is_some() || (self.search.is_some() && self.search_busy)
    }

    pub(super) fn poll_background(&mut self, el: &ActiveEventLoop) {
        self.poll_update(el);
        if self.daily_pull.as_mut().is_some_and(|child| !matches!(child.try_wait(),Ok(None))) {
            self.daily_pull=None;
            if self.page == super::Page::Passwords {
                // A transfer may have changed the store during enumeration.
                // Keep the existing list searchable while reloading it.
                self.password_refresh_pending = true;
                if self.error == "Automatic download in progress; passwords can still be copied" {
                    self.error.clear();
                }
                if let Some(w)=&self.window {w.request_redraw();}
            }
        }
        #[cfg(feature = "password-edit")]
        self.poll_field();
        #[cfg(feature = "password-edit")]
        self.poll_delete();
        if let Some(receiver) = &self.network_list {
            use std::sync::mpsc::TryRecvError;
            match receiver.try_recv() {
                Err(TryRecvError::Empty) => {},
                result => {
                    self.network_list = None;
                    self.network_discovered(result.unwrap_or_else(|_| Err(io::Error::other("Network discovery stopped"))));
                    if let Some(w) = &self.window { w.request_redraw(); }
                }
            }
        }
        if let Some(receiver) = &self.application_list {
            use std::sync::mpsc::TryRecvError;
            // Do not defer the local catalogue until PowerShell finishes.
            // Keep the selected launch target stable as the sorted list grows.
            let result=receiver.receiver.try_recv();
            match result {
                Err(TryRecvError::Empty) => {},
                Ok(Ok(batch)) => {
                    if batch.complete {self.application_list=None;}
                    let selected=self.application_rows.get(self.selected)
                        .and_then(|&i|self.applications.get(i)).cloned();
                    self.applications=batch.apps;
                    self.refresh();
                    if let Some(index)=selected.as_ref().and_then(|app| {
                        self.application_rows.iter().position(|&i|self.applications[i].same_identity(app))
                            // The preliminary Terminal alias can be replaced by
                            // the registered packaged Terminal in the final list.
                            .or_else(|| if app.name=="Terminal" {
                                self.application_rows.iter().position(|&i|self.applications[i].name=="Terminal")
                            } else {None})
                    }) {self.selected=index;}
                    self.adjust();
                    if let Some(w)=&self.window {w.request_redraw();}
                }
                result => {
                    self.application_list=None;
                    self.error=match result {
                        Ok(Err(e))=>crate::diagnostic::message("Application discovery failed",&e),
                        _=>"Application discovery stopped".into(),
                    };
                    if let Some(w)=&self.window {w.request_redraw();}
                }
            }
        }
        if let Some(receiver) = &self.window_list {
            use std::sync::mpsc::TryRecvError;
            match receiver.receiver.try_recv() {
                Err(TryRecvError::Empty) => {},
                result => {
                    self.window_list = None;
                    match result {
                        Ok(Ok(windows)) => { self.windows = windows; self.refresh(); }
                        Ok(Err(e)) => { crate::diagnostic::record("Window discovery failed", Some(e.kind())); self.window_discovery_error = Some(e.to_string()); self.refresh(); }
                        Err(_) => { self.window_discovery_error = Some("Window discovery stopped".into()); self.refresh(); },
                    }
                    if let Some(w) = &self.window { w.request_redraw(); }
                }
            }
        }
        if self.application_launch.as_ref().is_some_and(|job| job.is_finished()) {
            let job = self.application_launch.take().expect("finished launch");
            match job.join() {
                Ok(Ok(())) => el.exit(),
                Ok(Err(e)) => { crate::diagnostic::record(if self.page == super::Page::Windows { "Window activation failed" } else { "Application launch failed" }, Some(e.kind())); self.error = e.to_string(); }
                Err(_) => self.error = "Application launch worker stopped".into(),
            }
            if let Some(w) = &self.window { w.request_redraw(); }
        }
        if let Some(receiver) = &self.password_list {
            use std::sync::mpsc::TryRecvError;
            match receiver.receiver.try_recv() {
                Err(TryRecvError::Empty) => {},
                result => {
                    self.password_list = None;
                    let selected = self.cached.get(self.selected).cloned();
                    match result {
                        Ok(Ok((entries, manager, initialized))) => { self.sync.set_provider(&manager,entries.len()); self.entries = entries; self.manager = Some(manager);
                            #[cfg(feature = "password-edit")]
                            if self.page == super::Page::Manage { self.management.paths = std::mem::take(&mut self.entries); self.manage_refresh(); }
                            if !initialized {self.error="Cannot verify Gopass manual-sync defaults; check Settings / Manager".into();}
                        }
                        Ok(Err(e)) => self.error = crate::diagnostic::message("Password list failed", &e),
                        Err(_) => self.error = "Password list worker stopped".into(),
                    }
                    self.refresh();
                    if let Some(index) = selected.and_then(|name| self.cached.iter().position(|v|v==&name)) {
                        self.selected = index;
                        self.adjust();
                    }
                    if let Some(w) = &self.window { w.request_redraw(); }
                }
            }
        }
        if self.page == super::Page::Passwords && self.password_list.is_none()
            && std::mem::take(&mut self.password_refresh_pending) {
            self.start_password_list();
        }
        if let Some(child) = &mut self.copy_result {
            match child.try_wait() {
                Ok(None) => {},
                result => {
                    self.copy_result = None;
                    match result {
                        Ok(Some(status)) if status.success() => el.exit(),
                        _ => self.error = "Password copy failed".into(),
                    }
                    if let Some(w) = &self.window { w.request_redraw(); }
                }
            }
        }
        if let Some(search) = &self.search {
            if let Some(snapshot) = search.take().filter(|s| s.generation == self.generation) {
                let selected = self.file_rows.get(self.selected).map(|(path, _)| path.clone());
                (self.cached, self.file_rows) = snapshot.rows.into_iter()
                    .map(|(label, path, kind)| (label, (path, kind))).unzip();
                self.file_dates = snapshot.dates.into_iter().map(super::download_date::label).collect();
                self.count = snapshot.count; self.search_busy = snapshot.busy; if !snapshot.error.is_empty() && self.error != snapshot.error { crate::diagnostic::record("File search failed", None); } self.error = snapshot.error;
                if let Some(index) = selected.and_then(|path| self.file_rows.iter().position(|(p, _)| *p == path)) { self.selected = index; }
                self.adjust();
                if let Some(w) = &self.window { w.request_redraw(); }
            }
        }
        self.poll_sync();
        el.set_control_flow(if self.busy() || self.copy_result.is_some() || self.daily_pull.is_some() {
            ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(50))
        } else if super::password_tabs_visible(self.page) {
            self.sync.deadline().map(ControlFlow::WaitUntil).unwrap_or(ControlFlow::Wait)
        } else {
            ControlFlow::Wait
        });
    }
}
