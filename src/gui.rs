//! Software-rendered desktop picker.
use std::{io, path::PathBuf, rc::Rc};
use winit::{application::ApplicationHandler, event::{WindowEvent, ElementState, MouseButton, MouseScrollDelta}, event_loop::{ActiveEventLoop, EventLoop}, keyboard::{Key, NamedKey, ModifiersState}, window::{Window, WindowId}};
use fontdue::{Font, FontSettings};

mod render;
mod settings;
mod view;
mod background;
use background::PasswordList;

const HEADER_EXTRA: usize = 14;
const ROW_TOP: usize = 74 + HEADER_EXTRA;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page { Menu, Files, Passwords, Settings(SettingsPage) }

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
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    font: Font,
    fatal_error: Option<String>,
    manager: Option<selio::pass::Manager>,
    password_list: Option<PasswordList>,
    default_editor: String,
    copy_result: Option<std::process::Child>,
    entries: Vec<String>,
    query: String,
    selected: usize,
    offset: usize,
    mouse: (f64, f64),
    error: String,
    page: Page,
    editors: std::collections::HashMap<String, Vec<String>>,
    file_root: Option<PathBuf>,
    saved_files: Option<(PathBuf, String)>,
    modifiers: ModifiersState,
    focused: bool,
    help: bool,
    search: Option<selio::file_search::Search>,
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
    fn drop(&mut self) { self.cancel_copy(); }
}
impl Picker {
    fn cancel_copy(&mut self) {
        if let Some(mut child) = self.copy_result.take() {
            selio::pass::stop_child(&mut child);
        }
    }

    fn reset_page(&mut self, page: Page) {
        self.page = page;
        self.query.clear(); self.selected = 0; self.offset = 0;
        self.entries.clear(); self.error.clear();
    }

    fn load(&mut self) {
        self.reset_page(Page::Passwords);
        self.manager = None;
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
        self.search = Some(selio::file_search::Search::start(root));
    }
    fn parent_scope(&mut self) {
        if let Some(parent) = self.file_root.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf()) { self.load_files(parent); }
    }
    fn refresh(&mut self) {
        if let Some(search) = &self.search {
            self.generation = search.query(&self.query);
            self.cached.clear(); self.file_rows.clear(); self.count = 0; self.search_busy = true;
        } else {
            let mut rows: Vec<_> = self.entries.iter().filter_map(|s| selio::match_rank(&self.query, s, false).map(|r| (r,s))).collect();
            rows.sort_by(|a,b| {
                let restore = |s: &str| self.page == Page::Settings(SettingsPage::Root) && s == "Restore all defaults";
                restore(a.1).cmp(&restore(b.1)).then_with(|| a.0.cmp(&b.0)).then_with(|| selio::natural_cmp(a.1,b.1))
            });
            self.cached = rows.into_iter().map(|(_,s)| s.clone()).collect();
        }
    }
    fn visible(&self) -> usize { self.window.as_ref().map(|w| ((w.inner_size().height as usize).saturating_sub(((116 + HEADER_EXTRA) as f64 * w.scale_factor()).round() as usize) / (26.0 * w.scale_factor()).round().max(1.0) as usize).max(1)).unwrap_or(1) }
    fn adjust(&mut self) {
        self.selected = self.selected.min(self.cached.len().saturating_sub(1));
        if self.selected < self.offset { self.offset = self.selected; }
        if self.selected >= self.offset + self.visible() { self.offset = self.selected + 1 - self.visible(); }
    }
    fn menu(&mut self) {
        if self.page == Page::Files {
            self.saved_files = self.file_root.clone().map(|root| (root, self.query.clone()));
        }
        self.password_list = None;
        self.search = None;
        self.search_busy = false; self.count = 0;
        self.file_rows.clear();
        self.reset_page(Page::Menu);
        self.entries = vec!["Passwords".into(), "Files".into(), "Set".into()];
        self.refresh();
    }
    fn resume_files(&mut self) {
        if let Some((root, query)) = self.saved_files.take() {
            self.load_files(root); self.query = query; self.refresh();
        } else {
            match std::env::current_dir() { Ok(root) => self.load_files(root), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
        }
    }
    fn activate(&mut self, el: &ActiveEventLoop) {
        if matches!(self.page, Page::Settings(_)) { self.activate_settings(); return; }
        let Some(entry) = self.cached.get(self.selected).cloned() else { return; };
        if self.page == Page::Files {
            if let Some(path) = self.file_rows.get(self.selected).map(|(path, _)| path.clone()) {
                if path.is_dir() { self.load_files(path); return; }
                match selio::files::open(&path) { Ok(()) => el.exit(), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            }
            return;
        }
        if self.page != Page::Passwords {
            if entry == "Files" { self.resume_files(); }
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
                .with_min_inner_size(winit::dpi::LogicalSize::new(520, 360))
                .with_inner_size(winit::dpi::LogicalSize::new(720, 480));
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
        if let WindowEvent::KeyboardInput { event, is_synthetic: false, .. } = &event {
            if self.focused && event.state == ElementState::Pressed
                && self.modifiers == ModifiersState::CONTROL
                && matches!(&event.logical_key, Key::Character(c) if c.eq_ignore_ascii_case("q"))
            { el.exit(); return; }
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
                if !focused { self.modifiers=ModifiersState::empty(); }
            },
            WindowEvent::ModifiersChanged(m)=>self.modifiers=m.state(),
            WindowEvent::KeyboardInput{event,is_synthetic,..} if event.state==ElementState::Pressed=>{
                if !self.focused || is_synthetic || self.modifiers.super_key() { return; }
                if event.logical_key == Key::Named(NamedKey::F1) && self.modifiers.is_empty() {
                    self.help = !self.help;
                    if let Some(w)=&self.window {w.request_redraw();} return;
                }
                if self.help {
                    if event.logical_key == Key::Named(NamedKey::Escape) { self.help = false; if let Some(w)=&self.window {w.request_redraw();} }
                    return;
                }
                if self.page == Page::Files {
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
                    Key::Named(NamedKey::Escape)=>if let Page::Settings(page) = self.page { match page.parent() { Page::Settings(parent) => self.settings_page(parent), _ => self.menu() } } else if self.page == Page::Files || self.page == Page::Passwords { self.menu(); } else { el.exit(); },
                    Key::Named(NamedKey::Enter)=>self.activate(el),
                    Key::Named(NamedKey::ArrowUp)=>self.selected=self.selected.saturating_sub(1),
                    Key::Named(NamedKey::ArrowDown)=>self.selected=self.selected.saturating_add(1),
                    Key::Named(NamedKey::Backspace | NamedKey::Delete)=>{self.query.pop();self.selected=0;self.offset=0;self.refresh();},
                    _=>{if let Some(s)=event.text {if accepts_text(self.modifiers, &s){self.query.push_str(&s);self.selected=0;self.offset=0;self.refresh();}}}
                }
            },
            WindowEvent::CursorMoved{position,..}=>{self.mouse=(position.x,position.y);return;},
            WindowEvent::MouseInput{state:ElementState::Pressed,button:MouseButton::Left,..}=>{
                let scale = self.window.as_ref().map_or(1.0, |w| w.scale_factor());
                let top = (ROW_TOP as f64 * scale).round();
                if !self.help && self.mouse.1>=top {let row=((self.mouse.1-top)/(26.0 * scale).round().max(1.0)) as usize; if row<self.visible() && row+self.offset<self.cached.len(){self.selected=row+self.offset;self.activate(el);}}
            },
            WindowEvent::MouseWheel{delta,..}=>{if self.help {return;} let y=match delta{MouseScrollDelta::LineDelta(_,y)=>y as f64,MouseScrollDelta::PixelDelta(p)=>p.y/(26.0 * self.window.as_ref().map_or(1.0, |w| w.scale_factor())).round().max(1.0)};if y>0.0{self.selected=self.selected.saturating_sub(y.ceil() as usize);}else{self.selected=self.selected.saturating_add((-y).ceil() as usize);}},
            _=>{}
        }
        if let Some(w)=&self.window {w.request_redraw();}
    }
}
pub fn open(passwords:bool, files:Option<PathBuf>)->io::Result<()> {
    let paths=["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf","/usr/share/fonts/TTF/DejaVuSans.ttf","/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf","C:/Windows/Fonts/segoeui.ttf"];
    let bytes=std::env::var_os("SELIO_FONT").and_then(|p|std::fs::read(p).ok()).or_else(||paths.iter().find_map(|p|std::fs::read(p).ok())).ok_or_else(||io::Error::other("Set SELIO_FONT to a local TrueType font"))?;
    let font=Font::from_bytes(bytes,FontSettings::default()).map_err(io::Error::other)?;
    let mut picker=Picker{window:None,surface:None,font,fatal_error:None,manager:None,password_list:None,default_editor:"System default".into(),copy_result:None,entries:vec!["Passwords".into(), "Files".into(), "Set".into()],query:String::new(),selected:0,offset:0,mouse:(0.0,0.0),error:String::new(),page:Page::Menu,editors:Default::default(),file_root:None,saved_files:None,modifiers:ModifiersState::empty(),focused:false,help:false,search:None,generation:0,search_busy:false,count:0,cached:Vec::new(),file_rows:Vec::new()};
    picker.refresh();
    if passwords {picker.load();}
    if let Some(root) = files {picker.load_files(root);}
    EventLoop::new().map_err(|e|io::Error::other(e.to_string()))?.run_app(&mut picker).map_err(|e|io::Error::other(e.to_string()))?;
    match picker.fatal_error.take() { Some(error) => Err(io::Error::other(error)), None => Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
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
