//! Background operations and event-loop polling.
use super::Picker;
use std::io;
use winit::event_loop::ActiveEventLoop;

pub(super) struct PasswordList {
    pub(super) receiver: std::sync::mpsc::Receiver<io::Result<(Vec<String>, selio::pass::Manager)>>,
    pub(super) cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(super) worker: Option<std::thread::JoinHandle<()>>,
}
impl Drop for PasswordList {
    fn drop(&mut self) {
        self.cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(worker) = self.worker.take() { let _ = worker.join(); }
    }
}

impl Picker {
    pub(super) fn poll_background(&mut self, el: &ActiveEventLoop) {
        if let Some(receiver) = &self.password_list {
            use std::sync::mpsc::TryRecvError;
            match receiver.receiver.try_recv() {
                Err(TryRecvError::Empty) => el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(std::time::Instant::now() + std::time::Duration::from_millis(50))),
                result => {
                    self.password_list = None;
                    self.busy = false;
                    match result {
                        Ok(Ok((entries, manager))) => { self.entries = entries; self.manager = Some(manager); }
                        Ok(Err(e)) => self.error = crate::diagnostic::message("Password list failed", &e),
                        Err(_) => self.error = "Password list worker stopped".into(),
                    }
                    self.refresh();
                    el.set_control_flow(winit::event_loop::ControlFlow::Wait);
                    if let Some(w) = &self.window { w.request_redraw(); }
                }
            }
        } else if self.search.is_none() && self.copy_result.is_none() {
            el.set_control_flow(winit::event_loop::ControlFlow::Wait);
        }
        if let Some(child) = &mut self.copy_result {
            match child.try_wait() {
                Ok(None) => el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(std::time::Instant::now() + std::time::Duration::from_millis(50))),
                result => {
                    self.copy_result = None;
                    el.set_control_flow(winit::event_loop::ControlFlow::Wait);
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
                let selected = self.cached.get(self.selected).cloned();
                self.cached = snapshot.rows.iter().map(|(label,_,_)| label.clone()).collect();
                self.file_kinds = snapshot.rows.iter().map(|(label,_,kind)| (label.clone(), *kind)).collect();
                self.file_paths = snapshot.rows.into_iter().map(|(label,path,_)| (label,path)).collect();
                self.count = snapshot.count; self.busy = snapshot.busy; if !snapshot.error.is_empty() && self.error != snapshot.error { crate::diagnostic::record("File search failed", None); } self.error = snapshot.error;
                if let Some(index) = selected.and_then(|label| self.cached.iter().position(|s| *s == label)) { self.selected = index; }
                self.adjust();
                if let Some(w) = &self.window { w.request_redraw(); }
            }
            el.set_control_flow(if self.busy { winit::event_loop::ControlFlow::WaitUntil(std::time::Instant::now() + std::time::Duration::from_millis(50)) } else { winit::event_loop::ControlFlow::Wait });
        }
    }
}
