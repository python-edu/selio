//! Software-rendered desktop picker.
use std::{io, path::PathBuf, rc::Rc};
use winit::{application::ApplicationHandler, event::{WindowEvent, ElementState, MouseButton, MouseScrollDelta}, event_loop::{ActiveEventLoop, EventLoop}, keyboard::{Key, NamedKey, ModifiersState}, window::{Window, WindowId}};
use fontdue::{Font, FontSettings};

mod render;
mod text_edit;
use text_edit::{TextEdit, Input, Effect, Pointer, Area};
mod settings;
mod editor;
mod view;
mod background;
mod updater;
#[cfg(feature = "password-edit")]
mod management;
#[cfg(feature = "password-edit")]
mod field;
#[cfg(feature = "password-edit")]
mod generator;
#[cfg(feature = "password-edit")]
mod delete;
use background::PasswordList;

const HEADER_EXTRA: usize = 14;
const ROW_TOP: usize = 74 + HEADER_EXTRA;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page { Menu, Files, Drives, Passwords, Settings(SettingsPage), #[cfg(feature = "password-edit")] Manage }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsPage {
    Root, Editor, ManualEditor, HiddenFiles, HiddenDirectories, Exclusions,
    AddExclusion, RemoveExclusion, UseExclusions, CurrentExclusions,
    PasswordManager, RestoreDefaults,
}

impl SettingsPage {
    fn parent(self) -> Page {
        use SettingsPage::*;
        match self {
            Root => Page::Menu,
            ManualEditor => Page::Settings(Editor),
            AddExclusion | RemoveExclusion | CurrentExclusions => Page::Settings(Exclusions),
            Editor | HiddenFiles | HiddenDirectories | Exclusions | UseExclusions
            | PasswordManager | RestoreDefaults => Page::Settings(Root),
        }
    }
}

struct Picker {
    updater: Option<updater::Updater>,
    #[cfg(feature = "password-edit")]
    management: management::Browser,
    #[cfg(feature = "password-edit")]
    field: Option<field::Field>,
    #[cfg(feature = "password-edit")]
    deletion: Option<delete::Deletion>,
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    font: Font,
    gui_scale: f64,
    fatal_error: Option<String>,
    manager: Option<selio::pass::Manager>,
    password_list: Option<PasswordList>,
    default_editor: String,
    copy_result: Option<std::process::Child>,
    entries: Vec<String>,
    query: TextEdit,
    selected: usize,
    offset: usize,
    mouse: (f64, f64),
    error: String,
    page: Page,
    editors: std::collections::HashMap<String, Vec<String>>,
    editor_completion: Option<editor::Completion>,
    file_root: Option<PathBuf>,
    saved_files: Option<(PathBuf, String)>,
    modifiers: ModifiersState,
    focused: bool,
    help: bool,
    search: Option<selio::file_search::Search>,
    search_settings: Option<selio::search::Settings>,
    compiled_search: Option<selio::search::Query>,
    generation: u64,
    search_busy: bool,
    count: usize,
    cached: Vec<String>,
    file_rows: Vec<(PathBuf, selio::files::EntryKind)>,
}
// AltGr may be reported as Ctrl+Alt on Windows.
fn accepts_text(modifiers: ModifiersState, text: &str) -> bool {
    !modifiers.super_key()
        && (!modifiers.control_key() && !modifiers.alt_key()
            || modifiers.control_key() && modifiers.alt_key() && !text.is_ascii())
        && !text.is_empty() && !text.chars().any(char::is_control)
}

impl Drop for Picker {
    fn drop(&mut self) {
        self.cancel_copy();
        #[cfg(feature = "password-edit")]
        self.finish_delete_on_drop();
    }
}
impl Picker {
    fn cancel_copy(&mut self) {
        if let Some(mut child) = self.copy_result.take() {
            selio::pass::stop_child(&mut child);
        }
    }

    fn query_prompt(page: Page) -> &'static str {
        match page {
            Page::Settings(SettingsPage::ManualEditor) => "Command: ",
            Page::Settings(SettingsPage::AddExclusion) => "Name: ",
            _ => "Search: ",
        }
    }

    fn query_area(page: Page, font: &render::ScaledFont, width: usize) -> Area {
        let prompt = Self::query_prompt(page);
        let px = |n: f32| (n * font.scale).round() as usize;
        Area { left: px(28.0) + render::text_width(font, prompt), right: width.saturating_sub(px(28.0)),
            top: px(54.0), row_height: px(24.0).max(1), baseline: px(18.0), rows: 1 }
    }

    fn query_pointer(&mut self, action: Pointer) -> bool {
        if self.help || self.copy_result.is_some() { return false; }
        let Some(window) = &self.window else { return false; };
        let font = render::ScaledFont { font: &self.font, scale: (window.scale_factor()*self.gui_scale) as f32 };
        let area = Self::query_area(self.page, &font, window.inner_size().width as usize);
        let mut point = self.mouse;
        if matches!(action, Pointer::Press(_)) {
            let px = |n: f32| (n*font.scale).round() as usize;
            if area.right > area.left && point.0 >= px(20.0) as f64 && point.0 < (window.inner_size().width as usize).saturating_sub(px(20.0)) as f64
                && point.1 >= px(52.0) as f64 && point.1 < px(80.0) as f64 {
                point.0 = point.0.clamp(area.left as f64,(area.right-1) as f64);
                point.1 = point.1.clamp(area.top as f64,(area.top+area.row_height-1) as f64);
            }
        }
        let handled = self.query.pointer(action, point, area, &font, false);
        if handled && matches!(action, Pointer::Press(_)) && self.editor_completion.take().is_some() {
            self.error.clear();
        }
        handled
    }

    fn reset_page(&mut self, page: Page) {
        self.page = page;
        self.editor_completion = None;
        self.query.clear(); self.selected = 0; self.offset = 0;
        self.entries.clear(); self.error.clear();
        self.search_settings = None; self.compiled_search = None;
    }

    fn load(&mut self) { self.load_passwords(Page::Passwords); }
    fn load_passwords(&mut self, page: Page) {
        self.reset_page(page);
        self.manager = None;
        if page == Page::Passwords {
            self.search_settings = selio::config::search_settings(selio::search::Profile::Selector).ok();
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let token = cancelled.clone();
        let worker = std::thread::spawn(move || {
            let result = selio::pass::Manager::selected().and_then(|manager| Ok((manager.entries_until(&|| token.load(std::sync::atomic::Ordering::Relaxed))?, manager)));
            let _ = sender.send(result);
        });
        self.password_list = Some(PasswordList { receiver, cancelled, worker: Some(worker) });
        self.refresh();
    }
    fn load_files(&mut self, root: PathBuf) {
        self.reset_page(Page::Files);
        self.file_root = Some(root.clone());
        self.cached.clear(); self.file_rows.clear(); self.count = 0; self.search_busy = true; self.generation = 0;
        self.search = None;
        self.search_settings = selio::config::search_settings(selio::search::Profile::Files).ok();
        if let Some(settings) = self.search_settings {
            self.search = Some(selio::file_search::Search::start(root, settings));
        }
        self.refresh();
    }
    fn parent_scope(&mut self) {
        if let Some(parent) = self.file_root.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf()) { self.load_files(parent); }
    }
    fn refresh(&mut self) {
        if matches!(self.page, Page::Files | Page::Passwords) {
            self.cached.clear(); self.file_rows.clear(); self.count = 0;
            self.compiled_search = None;
            let Some(settings) = self.search_settings else {
                self.error = "Invalid [search] configuration".into();
                self.search_busy = false;
                return;
            };
            self.compiled_search = selio::search::compile(&self.query, settings).ok();
            if let Some(search) = &self.search {
                self.generation = search.query(&self.query);
                self.search_busy = true;
            }
            let Some(compiled) = &self.compiled_search else {
                self.error = "Invalid search query".into();
                return;
            };
            if self.page == Page::Passwords {
                // Password search consumes only already listed identifiers.
                let result = compiled.search(self.entries.iter().map(String::as_str), &std::sync::atomic::AtomicBool::new(false))
                    .expect("uncancelled identifier search");
                self.count = result.total_matches;
                self.cached = result.hits.into_iter().map(|h| self.entries[h.index].clone()).collect();
            }
        } else {
            let compiled = selio::PathQuery::new(&self.query, false);
            let mut rows: Vec<_> = self.entries.iter().filter_map(|s| compiled.rank(s).map(|r| (r,s))).collect();
            #[cfg(feature = "password-edit")]
            if self.page == Page::Manage && self.management.fields_page() {
                self.cached = rows.into_iter().map(|(_,s)| s.clone()).collect();
                return;
            }
            if self.page != Page::Menu { rows.sort_by(|a,b| {
                let restore = |s: &str| self.page == Page::Settings(SettingsPage::Root) && s == "Restore all defaults";
                restore(a.1).cmp(&restore(b.1)).then_with(|| a.0.cmp(&b.0)).then_with(|| selio::natural_cmp(a.1,b.1))
            }); }
            self.cached = rows.into_iter().map(|(_,s)| s.clone()).collect();
        }
    }
    fn visible(&self) -> usize { self.window.as_ref().map(|w| ((w.inner_size().height as usize).saturating_sub(((116 + HEADER_EXTRA) as f64 * (w.scale_factor() * self.gui_scale)).round() as usize) / (26.0 * (w.scale_factor() * self.gui_scale)).round().max(1.0) as usize).max(1)).unwrap_or(1) }
    fn adjust(&mut self) {
        self.selected = self.selected.min(self.cached.len().saturating_sub(1));
        if self.selected < self.offset { self.offset = self.selected; }
        if self.selected >= self.offset + self.visible() { self.offset = self.selected + 1 - self.visible(); }
    }
    fn menu(&mut self) {
        if self.page == Page::Files {
            self.saved_files = self.file_root.clone().map(|root| (root, self.query.as_str().to_owned()));
        }
        self.password_list = None;
        self.search = None;
        self.search_busy = false; self.count = 0;
        self.file_rows.clear();
        self.reset_page(Page::Menu);
        self.entries = menu_entries();
        self.refresh();
    }

    fn show_drives(&mut self) {
        let entries = match selio::files::locations() {
            Ok(entries) => entries,
            Err(e) => { self.error = crate::diagnostic::message("Location listing failed", &e); return; }
        };
        if self.page == Page::Files {
            self.saved_files = self.file_root.clone().map(|root| (root, self.query.as_str().to_owned()));
        }
        self.search = None;
        self.search_busy = false; self.count = 0;
        self.file_rows.clear();
        self.reset_page(Page::Drives);
        self.entries = entries;
        self.refresh();
    }
    fn resume_files(&mut self, location: Option<PathBuf>) {
        match files_destination(self.saved_files.take(), location) {
            Ok((root, query)) => {
                self.load_files(root);
                if !query.is_empty() { self.query.set(query); self.refresh(); }
            }
            Err(e) => self.error = crate::diagnostic::message("Operation failed", &e),
        }
    }
    fn activate(&mut self, el: &ActiveEventLoop) {
        if matches!(self.page, Page::Settings(_)) { self.activate_settings(); return; }
        #[cfg(feature = "password-edit")]
        if self.page == Page::Manage {
            let entry = self.cached.get(self.selected).cloned();
            if let Some(name) = entry.or_else(|| (!self.query.is_empty()).then(|| self.query.as_str().to_owned())) {
                self.manage_select(&name);
            }
            return;
        }
        let Some(entry) = self.cached.get(self.selected).cloned() else { return; };

        if self.page == Page::Drives {
            self.resume_files(Some(PathBuf::from(entry)));
            return;
        }
        if self.page == Page::Files {
            if let Some(path) = self.file_rows.get(self.selected).map(|(path, _)| path.clone()) {
                if path.is_dir() { self.load_files(path); return; }
                match selio::files::open(&path) { Ok(()) => el.exit(), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            }
            return;
        }
        if self.page != Page::Passwords {
            #[cfg(feature = "password-edit")]
            if entry == "Manage passwords" { self.management = Default::default(); self.load_passwords(Page::Manage); return; }
            if entry == "Files" { self.resume_files(None); }
            else if entry == "Set" { self.settings_page(SettingsPage::Root); }
            else { self.load(); }
            return;
        }
        if let Some(manager) = self.manager.clone() {
            if self.copy_result.is_some() { return; }
            match manager.start_copy(&entry) {
                Ok(child) => { self.copy_result = Some(child); self.error = "Copying password... | Esc: cancel".into(); }
                Err(e) => self.error = crate::diagnostic::message("Password copy failed", &e),
            }
        }
    }

}
impl ApplicationHandler for Picker {
    fn about_to_wait(&mut self, el: &ActiveEventLoop) { self.poll_background(el); }
    fn resumed(&mut self, el:&ActiveEventLoop) {
        if self.window.is_some() {return;}
        let result = (|| -> Result<_,String> {
            let attributes = Window::default_attributes()
                .with_title("Selio")
                .with_min_inner_size(winit::dpi::LogicalSize::new(624.0 * self.gui_scale, 360.0 * self.gui_scale))
                .with_inner_size(winit::dpi::LogicalSize::new(864.0 * self.gui_scale, 480.0 * self.gui_scale));
            #[cfg(target_os = "linux")]
            let attributes = {
                use winit::platform::x11::{WindowAttributesExtX11, WindowType};
                attributes.with_x11_window_type(vec![WindowType::Dialog])
            };
            let window = Rc::new(el.create_window(attributes).map_err(|e| e.to_string())?);
            #[cfg(target_os = "windows")]
            if let Some(monitor) = window.current_monitor().or_else(|| el.primary_monitor()) {
                let origin = monitor.position();
                let screen = monitor.size();
                let size = window.outer_size();
                window.set_outer_position(winit::dpi::PhysicalPosition::new(
                    origin.x + screen.width.saturating_sub(size.width) as i32 / 2,
                    origin.y + screen.height.saturating_sub(size.height) as i32 / 2,
                ));
            }
            let context=softbuffer::Context::new(window.clone()).map_err(|e|e.to_string())?;
            let surface=softbuffer::Surface::new(&context,window.clone()).map_err(|e|e.to_string())?;
            Ok((window,surface))
        })();
        match result {Ok((window,surface))=>{window.request_redraw();self.window=Some(window);self.surface=Some(surface);},Err(e)=>{crate::diagnostic::record("Window initialization failed", None);self.fatal_error=Some(e);el.exit();}}
    }
    fn window_event(&mut self,el:&ActiveEventLoop,_:WindowId,event:WindowEvent) {
        if let Some(dialog) = &self.updater {
            match &event {
                WindowEvent::CloseRequested if dialog.busy() => { self.close_update(); if let Some(w) = &self.window { w.request_redraw(); } return; },
                WindowEvent::KeyboardInput { event, is_synthetic, .. } => {
                    if self.focused && !*is_synthetic && event.state == ElementState::Pressed {
                        self.update_key(event, el);
                        if let Some(w) = &self.window { w.request_redraw(); }
                    }
                    return;
                }
                WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                    if self.focused { self.update_click(); }
                    if let Some(w) = &self.window { w.request_redraw(); }
                    return;
                }
                WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } => return,
                WindowEvent::CursorMoved { position, .. } => { self.mouse = (position.x, position.y); return; }
                _ => {}
            }
        }
        if let WindowEvent::KeyboardInput { event, is_synthetic: false, .. } = &event {
            if self.focused && event.state == ElementState::Pressed
                && self.modifiers == ModifiersState::CONTROL
                && matches!(&event.logical_key, Key::Character(c) if c.eq_ignore_ascii_case("q"))
            {
                #[cfg(feature = "password-edit")]
                if self.field.as_ref().is_some_and(field::Field::saving) { return; }
                #[cfg(feature = "password-edit")]
                if self.deletion.as_ref().is_some_and(delete::Deletion::running) { return; }
                el.exit();
                return;
            }
        }
        #[cfg(feature = "password-edit")]
        if let Some(dialog) = &self.deletion {
            match &event {
                WindowEvent::CloseRequested if dialog.running() => return,
                WindowEvent::KeyboardInput { event, is_synthetic, .. } => {
                    if self.focused && !*is_synthetic && event.state == ElementState::Pressed {
                        self.delete_key(event);
                        if let Some(w) = &self.window { w.request_redraw(); }
                    }
                    return;
                }
                WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                    if self.focused { self.delete_click(); }
                    if let Some(w) = &self.window { w.request_redraw(); }
                    return;
                }
                WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } => return,
                WindowEvent::CursorMoved { position, .. } => { self.mouse = (position.x, position.y); return; }
                _ => {}
            }
        }
        #[cfg(feature = "password-edit")]
        if let Some(field) = &mut self.field {
            match &event {
                WindowEvent::CloseRequested if field.saving() => return,
                WindowEvent::KeyboardInput { event, is_synthetic, .. } => {
                    if !self.focused || *is_synthetic || event.state != ElementState::Pressed { return; }
                    self.field_key(event);
                    if let Some(w) = &self.window { w.request_redraw(); }
                    return;
                }
                WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                    field.stop_drag();
                    return;
                }
                WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                    if let Some(w) = &self.window {
                        let size = w.inner_size();
                        let font = render::ScaledFont { font: &self.font, scale: (w.scale_factor()*self.gui_scale) as f32 };
                        let action = Pointer::Press(self.modifiers.shift_key());
                        field.pointer(action, self.mouse, size.width as usize, size.height as usize, &font);
                        w.request_redraw();
                    }
                    return;
                }
                WindowEvent::CursorMoved { position, .. } => {
                    self.mouse = (position.x, position.y);
                    if let Some(w) = &self.window {
                        let size = w.inner_size();
                        let font = render::ScaledFont { font: &self.font, scale: (w.scale_factor()*self.gui_scale) as f32 };
                        if field.pointer(Pointer::Move, self.mouse, size.width as usize, size.height as usize, &font) { w.request_redraw(); }
                    }
                    return;
                }
                WindowEvent::Focused(false) | WindowEvent::CursorLeft { .. } => field.stop_drag(),
                WindowEvent::MouseWheel { .. } => return,
                _ => {}
            }
        }
        if self.copy_result.is_some() {
            if let WindowEvent::KeyboardInput { event, is_synthetic: false, .. } = &event {
                if self.focused && event.state == ElementState::Pressed && event.logical_key == Key::Named(NamedKey::Escape) {
                    self.cancel_copy(); self.error = "Copy cancelled".into();
                    if let Some(w) = &self.window { w.request_redraw(); }
                    return;
                }
            }
        }
        if self.copy_result.is_some() && matches!(&event, WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. }) { return; }
        match event {
            WindowEvent::CloseRequested=>el.exit(),
            WindowEvent::RedrawRequested=>{if let Err(e)=self.draw(){crate::diagnostic::record("Window drawing failed", None);self.fatal_error=Some(e.to_string());el.exit();}return;},
            WindowEvent::Focused(focused)=>{
                self.focused=focused;
                if !focused { self.modifiers=ModifiersState::empty(); self.query.stop_drag(); }
            },
            WindowEvent::ModifiersChanged(m)=>self.modifiers=m.state(),
            WindowEvent::KeyboardInput{event,is_synthetic,..} if event.state==ElementState::Pressed=>{
                if !self.focused || is_synthetic || self.modifiers.super_key() { return; }
                #[cfg(feature = "password-edit")]
                if self.page == Page::Manage && event.repeat && event.logical_key == Key::Named(NamedKey::Enter) { return; }
                if event.logical_key == Key::Named(NamedKey::F1) && self.modifiers.is_empty() {
                    self.help = !self.help; self.query.stop_drag();
                    if let Some(w)=&self.window {w.request_redraw();} return;
                }
                if self.help {
                    if event.logical_key == Key::Named(NamedKey::Escape) { self.help = false; if let Some(w)=&self.window {w.request_redraw();} }
                    return;
                }
                #[cfg(feature = "password-edit")]
                if self.page == Page::Passwords {
                    if self.modifiers == ModifiersState::CONTROL && event.logical_key == Key::Named(NamedKey::Delete) {
                        if !event.repeat { self.request_delete(); }
                        if let Some(w) = &self.window { w.request_redraw(); }
                        return;
                    }
                    // A held confirmation key must not copy the next entry.
                    if event.repeat && event.logical_key == Key::Named(NamedKey::Enter) { return; }
                }
                if self.page == Page::Settings(SettingsPage::ManualEditor) {
                    if (self.modifiers.is_empty() || self.modifiers == ModifiersState::SHIFT) && event.logical_key == Key::Named(NamedKey::Tab) {
                        if !event.repeat { self.complete_editor(self.modifiers.shift_key()); }
                        if let Some(w)=&self.window {w.request_redraw();} return;
                    }
                    if self.modifiers.is_empty() && event.logical_key == Key::Named(NamedKey::Enter) {
                        if event.repeat { return; }
                        if self.enter_editor_directory() {
                            if let Some(w)=&self.window {w.request_redraw();} return;
                        }
                        self.editor_completion = None;
                        self.error.clear();
                    }
                }
                match self.query.key(&event, self.modifiers, Input::Query, false) {
                    Ok(Effect::Ignored) => {}
                    Ok(effect) => {
                        if self.editor_completion.take().is_some() || effect == Effect::Changed {
                            self.error.clear();
                        }
                        if effect == Effect::Changed {
                            self.selected = 0; self.offset = 0; self.refresh();
                        }
                        if let Some(w)=&self.window {w.request_redraw();} return;
                    }
                    Err(error) => {
                        self.error = error.into();
                        if let Some(w)=&self.window {w.request_redraw();} return;
                    }
                }
                if self.page == Page::Files {
                    if self.modifiers == ModifiersState::CONTROL && matches!(&event.logical_key, Key::Character(c) if c.eq_ignore_ascii_case("d")) {
                        if !event.repeat { self.show_drives(); }
                        if let Some(w)=&self.window {w.request_redraw();} return;
                    }
                    if self.modifiers.control_key() && !self.modifiers.alt_key() && matches!(&event.logical_key, Key::Character(c) if c.eq_ignore_ascii_case("c")) {
                        if let Some(path)=self.file_rows.get(self.selected).map(|(path, _)| path) { match selio::files::copy_path(path) { Ok(())=>el.exit(), Err(e)=>self.error=crate::diagnostic::message("File operation failed", &e) } }
                        if let Some(w)=&self.window {w.request_redraw();} return;
                    }
                    if self.modifiers.alt_key() && event.logical_key == Key::Named(NamedKey::ArrowUp) { self.parent_scope(); if let Some(w)=&self.window {w.request_redraw();} return; }
                    if self.modifiers.alt_key() && event.logical_key == Key::Named(NamedKey::Enter) {
                        if let Some(path)=self.file_rows.get(self.selected).map(|(path, _)| path) { match selio::files::open_system(path) { Ok(())=>el.exit(), Err(e)=>self.error=crate::diagnostic::message("File operation failed", &e) } }
                        if let Some(w)=&self.window {w.request_redraw();} return;
                    }
                }
                if (self.modifiers.control_key() || self.modifiers.alt_key())
                    && !event.text.as_ref().is_some_and(|s| accepts_text(self.modifiers, s)) { return; }
                match event.logical_key {
                    Key::Named(NamedKey::Escape)=>{
                        #[cfg(feature = "password-edit")]
                        if self.page == Page::Manage { self.manage_back(); if let Some(w)=&self.window {w.request_redraw();} return; }

                        if self.page == Page::Drives {
                            if self.saved_files.is_some() { self.resume_files(None); } else { self.menu(); }
                            if let Some(w)=&self.window {w.request_redraw();} return;
                        }
                        if let Page::Settings(page) = self.page { match page.parent() { Page::Settings(parent) => self.settings_page(parent), _ => self.menu() } } else if self.page == Page::Files || self.page == Page::Passwords { self.menu(); } else { el.exit(); }
                    },
                    Key::Named(NamedKey::Enter)=>self.activate(el),
                    Key::Named(NamedKey::ArrowUp)=>self.selected=self.selected.saturating_sub(1),
                    Key::Named(NamedKey::ArrowDown)=>self.selected=self.selected.saturating_add(1),
                    _=>{}
                }
            },
            WindowEvent::CursorMoved{position,..}=>{
                self.mouse=(position.x,position.y);
                if self.query_pointer(Pointer::Move) { if let Some(w)=&self.window {w.request_redraw();} }
                return;
            },
            WindowEvent::CursorLeft { .. } => self.query.stop_drag(),
            WindowEvent::MouseInput{state:ElementState::Released,button:MouseButton::Left,..}=>{
                self.query.stop_drag();
            },
            WindowEvent::MouseInput{state:ElementState::Pressed,button:MouseButton::Left,..}=>{
                #[cfg(feature = "password-edit")]
                if self.can_delete() && self.error.is_empty() {
                    if let Some(w) = &self.window {
                        let size = w.inner_size();
                        let font = render::ScaledFont { font: &self.font, scale: (w.scale_factor()*self.gui_scale) as f32 };
                        if delete::hint_hit(size.width as usize,size.height as usize,&font,self.mouse) {
                            self.request_delete();
                            if let Some(w) = &self.window { w.request_redraw(); }
                            return;
                        }
                    }
                }
                if self.query_pointer(Pointer::Press(self.modifiers.shift_key())) {
                    if let Some(w)=&self.window {w.request_redraw();} return;
                }
                let scale = self.window.as_ref().map_or(1.0, |w| w.scale_factor() * self.gui_scale);

                if !self.help && self.page == Page::Files {
                    if let Some(w) = &self.window {
                        let (x, y) = drive_button_bounds(w.inner_size().width as usize, scale);
                        if x.contains(&(self.mouse.0 as usize)) && y.contains(&(self.mouse.1 as usize)) {
                            self.show_drives();
                            if let Some(w) = &self.window { w.request_redraw(); }
                            return;
                        }
                    }
                }
                let top = (ROW_TOP as f64 * scale).round();
                if !self.help && self.mouse.1>=top {let row=((self.mouse.1-top)/(26.0 * scale).round().max(1.0)) as usize; if row<self.visible() && row+self.offset<self.cached.len(){self.selected=row+self.offset;self.activate(el);}}
            },
            WindowEvent::MouseWheel{delta,..}=>{if self.help {return;} let y=match delta{MouseScrollDelta::LineDelta(_,y)=>y as f64,MouseScrollDelta::PixelDelta(p)=>p.y/(26.0 * self.window.as_ref().map_or(1.0, |w| w.scale_factor() * self.gui_scale)).round().max(1.0)};if y>0.0{self.selected=self.selected.saturating_sub(y.ceil() as usize);}else{self.selected=self.selected.saturating_add((-y).ceil() as usize);}},
            _=>{}
        }
        if let Some(w)=&self.window {w.request_redraw();}
    }
}
// Physical coordinates shared by drawing and mouse input.
fn drive_button_bounds(width: usize, scale: f64) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
    let px = |n: f64| (n * scale).round() as usize;
    (width.saturating_sub(px(44.0))..width.saturating_sub(px(20.0)), px(10.0)..px(36.0))
}

// A location filter is temporary; the original file query belongs to the file scope.
fn files_destination(saved: Option<(PathBuf, String)>, location: Option<PathBuf>) -> io::Result<(PathBuf, String)> {
    match saved {
        Some((root, query)) => Ok((location.unwrap_or(root), query)),
        None => Ok((match location { Some(root) => root, None => std::env::current_dir()? }, String::new())),
    }
}

fn menu_entries() -> Vec<String> {
    vec!["Passwords".into(), "Files".into(), #[cfg(feature = "password-edit")] "Manage passwords".into(), "Set".into()]
}
pub fn open(passwords:bool, files:Option<PathBuf>)->io::Result<()> {
    open_impl(passwords, files, None)
}

pub fn open_update_result(status: &str, version: &str) -> io::Result<()> {
    open_impl(false, None, Some((status, version)))
}

fn open_impl(passwords:bool, files:Option<PathBuf>, update_result: Option<(&str, &str)>)->io::Result<()> {
    let paths=["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf","/usr/share/fonts/TTF/DejaVuSans.ttf","/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf","C:/Windows/Fonts/segoeui.ttf"];
    let bytes=std::env::var_os("SELIO_FONT").and_then(|p|std::fs::read(p).ok()).or_else(||paths.iter().find_map(|p|std::fs::read(p).ok())).ok_or_else(||io::Error::other("Set SELIO_FONT to a local TrueType font"))?;
    let font=Font::from_bytes(bytes,FontSettings::default()).map_err(io::Error::other)?;
    let gui_scale = selio::config::gui_scale().unwrap_or_else(|e| {
        crate::diagnostic::record("Invalid GUI scale configuration", Some(e.kind()));
        selio::config::default_gui_scale()
    });
    let mut picker=Picker{updater:None,gui_scale,#[cfg(feature = "password-edit")] management:Default::default(),#[cfg(feature = "password-edit")] field:None,#[cfg(feature = "password-edit")] deletion:None,window:None,surface:None,font,fatal_error:None,manager:None,password_list:None,default_editor:"System default".into(),copy_result:None,entries:menu_entries(),query:TextEdit::default(),selected:0,offset:0,mouse:(0.0,0.0),error:String::new(),page:Page::Menu,editors:Default::default(),editor_completion:None,file_root:None,saved_files:None,modifiers:ModifiersState::empty(),focused:false,help:false,search:None,search_settings:None,compiled_search:None,generation:0,search_busy:false,count:0,cached:Vec::new(),file_rows:Vec::new()};
    picker.refresh();
    if passwords {picker.load();}
    if let Some(root) = files {picker.load_files(root);}
    if let Some((status, version)) = update_result { picker.open_update_result(status, version); }
    EventLoop::new().map_err(|e|io::Error::other(e.to_string()))?.run_app(&mut picker).map_err(|e|io::Error::other(e.to_string()))?;
    match picker.fatal_error.take() { Some(error) => Err(io::Error::other(error)), None => Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drive_button_geometry() {
        assert_eq!(drive_button_bounds(720, 1.0), (676..700, 10..36));
        assert_eq!(drive_button_bounds(900, 1.25), (845..875, 13..45));
        assert_eq!(drive_button_bounds(1440, 2.0), (1352..1400, 20..72));
        let (x, y) = drive_button_bounds(720, 1.0);
        assert!(x.contains(&682) && y.contains(&23));
        assert!(!x.contains(&700) && !y.contains(&36));
    }
    #[test]
    fn location_switch_preserves_file_query() {
        let old = PathBuf::from("old");
        let new = PathBuf::from("new");
        let saved = Some((old.clone(), "numpy.py żółć".to_owned()));
        assert_eq!(files_destination(saved.clone(), Some(new.clone())).unwrap(), (new.clone(), "numpy.py żółć".to_owned()));
        assert_eq!(files_destination(saved, None).unwrap(), (old, "numpy.py żółć".to_owned()));
        assert_eq!(files_destination(None, Some(new.clone())).unwrap(), (new, String::new()));
    }
    #[test]
    fn main_menu_order() {
        assert_eq!(menu_entries(), vec!["Passwords", "Files", #[cfg(feature = "password-edit")] "Manage passwords", "Set"]);
    }
    #[test]
    fn settings_navigation() {
        use SettingsPage::*;
        assert_eq!(Root.parent(), Page::Menu);
        assert_eq!(ManualEditor.parent(), Page::Settings(Editor));
        for page in [AddExclusion, RemoveExclusion, CurrentExclusions] {
            assert_eq!(page.parent(), Page::Settings(Exclusions));
        }
        for page in [Editor, HiddenFiles, HiddenDirectories, Exclusions, UseExclusions, PasswordManager, RestoreDefaults] {
            assert_eq!(page.parent(), Page::Settings(Root));
        }
    }
    #[test]
    fn text_modifiers() {
        assert!(accepts_text(ModifiersState::empty(), "7"));
        assert!(accepts_text(ModifiersState::SHIFT, "A"));
        assert!(!accepts_text(ModifiersState::SUPER, "7"));
        assert!(!accepts_text(ModifiersState::ALT, "7"));
        assert!(!accepts_text(ModifiersState::CONTROL, "l"));
        assert!(accepts_text(ModifiersState::CONTROL | ModifiersState::ALT, "ą"));
        assert!(!accepts_text(ModifiersState::empty(), "\n"));
    }
}
