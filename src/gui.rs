//! Software-rendered desktop picker.
use std::{io, path::PathBuf, rc::Rc, num::NonZeroU32};
use winit::{application::ApplicationHandler, event::{WindowEvent, ElementState, MouseButton, MouseScrollDelta}, event_loop::{ActiveEventLoop, EventLoop}, keyboard::{Key, NamedKey, ModifiersState}, window::{Window, WindowId}};
use fontdue::{Font, FontSettings};

mod render;
use render::*;

const HEADER_EXTRA: usize = 14;
const ROW_TOP: usize = 74 + HEADER_EXTRA;

struct PasswordList {
    receiver: std::sync::mpsc::Receiver<io::Result<(Vec<String>, selio::pass::Manager)>>,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Drop for PasswordList {
    fn drop(&mut self) {
        self.cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(worker) = self.worker.take() { let _ = worker.join(); }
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
    passwords: bool,
    settings: u8,
    editors: std::collections::HashMap<String, Vec<String>>,
    files: bool,
    file_root: Option<PathBuf>,
    saved_files: Option<(PathBuf, String)>,
    modifiers: ModifiersState,
    focused: bool,
    help: bool,
    search: Option<selio::file_search::Search>,
    generation: u64,
    busy: bool,
    count: usize,
    cached: Vec<String>,
    file_kinds: std::collections::HashMap<String, selio::files::EntryKind>,
    file_paths: std::collections::HashMap<String, PathBuf>,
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

    fn load(&mut self) {
        self.passwords = true;
        self.query.clear(); self.selected = 0; self.offset = 0;
        self.entries.clear(); self.error.clear();
        self.manager = None;
        let (sender, receiver) = std::sync::mpsc::channel();
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.busy = true;
        let token = cancelled.clone();
        let worker = std::thread::spawn(move || {
            let result = selio::pass::Manager::selected().and_then(|manager| Ok((manager.entries_until(&|| token.load(std::sync::atomic::Ordering::Relaxed))?, manager)));
            let _ = sender.send(result);
        });
        self.password_list = Some(PasswordList { receiver, cancelled, worker: Some(worker) });
        self.refresh();
    }
    fn load_files(&mut self, root: PathBuf) {
        self.files = true; self.passwords = false; self.settings = 0;
        self.file_root = Some(root.clone()); self.error.clear();
        self.entries.clear(); self.query.clear(); self.selected = 0; self.offset = 0;
        self.cached.clear(); self.file_paths.clear(); self.file_kinds.clear(); self.count = 0; self.busy = true; self.generation = 0;
        self.search = Some(selio::file_search::Search::start(root));
    }
    fn parent_scope(&mut self) {
        if let Some(parent) = self.file_root.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf()) { self.load_files(parent); }
    }
    fn refresh(&mut self) {
        if let Some(search) = &self.search {
            self.generation = search.query(&self.query);
            self.cached.clear(); self.file_paths.clear(); self.file_kinds.clear(); self.count = 0; self.busy = true;
        } else {
            let mut rows: Vec<_> = self.entries.iter().filter_map(|s| selio::match_rank(&self.query, s, false).map(|r| (r,s))).collect();
            rows.sort_by(|a,b| {
                let restore = |s: &str| self.settings == 1 && s == "Restore all defaults";
                restore(a.1).cmp(&restore(b.1)).then_with(|| a.0.cmp(&b.0)).then_with(|| selio::natural_cmp(a.1,b.1))
            });
            self.cached = rows.into_iter().map(|(_,s)| s.clone()).collect();
        }
    }
    fn visible(&self) -> usize { self.window.as_ref().map(|w| (w.inner_size().height.saturating_sub(116 + HEADER_EXTRA as u32)/26).max(1) as usize).unwrap_or(1) }
    fn adjust(&mut self) {
        self.selected = self.selected.min(self.cached.len().saturating_sub(1));
        if self.selected < self.offset { self.offset = self.selected; }
        if self.selected >= self.offset + self.visible() { self.offset = self.selected + 1 - self.visible(); }
    }
    fn menu(&mut self) {
        if self.files {
            self.saved_files = self.file_root.clone().map(|root| (root, self.query.clone()));
        }
        self.password_list = None;
        self.search = None; self.files = false; self.passwords = false;
        self.busy = false; self.count = 0;
        self.file_paths.clear(); self.file_kinds.clear(); self.settings_page(0);
    }
    fn resume_files(&mut self) {
        if let Some((root, query)) = self.saved_files.take() {
            self.load_files(root); self.query = query; self.refresh();
        } else {
            match std::env::current_dir() { Ok(root) => self.load_files(root), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
        }
    }
    fn settings_page(&mut self, page: u8) {
        if page == 1 || page == 2 { self.default_editor = selio::config::system_editor_label(); }
        self.settings = page; self.query.clear(); self.selected = 0; self.offset = 0; self.error.clear();
        self.entries = match page {
            0 => vec!["Passwords".into(), "Files".into(), "Set".into()],
            1 => vec!["Editor".into(), "Hidden files".into(), "Hidden directories".into(), "Excluded directories".into(), "Use exclusions".into(), "Password manager".into(), "Restore all defaults".into()],
            13 => vec!["Cancel".into(), "Confirm restore all defaults".into()],
            12 => vec!["auto".into(), "pass".into(), "gopass".into()],
            4 | 5 | 10 => vec!["No".into(), "Yes".into()],
            7 => vec!["Show current exclusions".into(), "Add directory name".into(), "Remove directory name".into(), "Clear list".into(), "Restore defaults".into()],
            9 | 11 => match selio::config::exclusions() { Ok(names) => names, Err(e) => { self.error = crate::diagnostic::message("Operation failed", &e); vec![] } },
            2 => {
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
            _ => vec![],
        };
        self.refresh();
    }
    fn save_editor(&mut self, args: Vec<String>) {
        match selio::config::save_editor(&args) {
            Ok(()) => { self.settings_page(1); self.error = "Editor saved".into(); },
            Err(e) => self.error = crate::diagnostic::message("Operation failed", &e),
        }
    }
    fn activate(&mut self, el: &ActiveEventLoop) {
        if self.settings == 8 {
            let result = selio::config::exclusions().and_then(|mut names| {
                let name = self.query.trim().to_owned();
                if !names.contains(&name) { names.push(name); }
                selio::config::save_exclusions(Some(&names))
            });
            match result { Ok(()) => self.settings_page(7), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            return;
        }
        if self.settings == 3 {
            match shlex::split(&self.query) { Some(args) if !args.is_empty() => self.save_editor(args), _ => self.error = "Enter a valid editor command".into() }
            return;
        }
        let Some(entry) = self.cached.get(self.selected).cloned() else { return; };
        if self.settings == 11 { return; }
        if self.settings == 1 { self.settings_page(match entry.as_str() { "Editor" => 2, "Hidden files" => 4, "Hidden directories" => 5, "Excluded directories" => 7, "Password manager" => 12, "Restore all defaults" => 13, _ => 10 }); return; }
        if self.settings == 13 {
            if entry == "Confirm restore all defaults" {
                match selio::config::restore_all_defaults() {
                    Ok(()) => { self.settings_page(1); self.error = "Defaults restored".into(); },
                    Err(e) => self.error = crate::diagnostic::message("Operation failed", &e),
                }
            } else { self.settings_page(1); }
            return;
        }
        if self.settings == 12 {
            match selio::config::save_password_manager(&entry) { Ok(()) => self.settings_page(1), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            return;
        }
        if self.settings == 7 {
            match entry.as_str() {
                "Show current exclusions" => self.settings_page(11),
                "Add directory name" => self.settings_page(8),
                "Remove directory name" => self.settings_page(9),
                _ => match selio::config::save_exclusions(if entry == "Clear list" { Some(&[]) } else { None }) { Ok(()) => self.settings_page(7), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            }
            return;
        }
        if self.settings == 9 {
            let result = selio::config::exclusions().and_then(|mut names| { names.retain(|n| n != &entry); selio::config::save_exclusions(Some(&names)) });
            match result { Ok(()) => self.settings_page(9), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            return;
        }
        if self.settings == 10 {
            match selio::config::save_use_exclusions(entry == "Yes") { Ok(()) => self.settings_page(1), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            return;
        }
        if matches!(self.settings, 4 | 5) {
            let key = if self.settings == 4 { "hidden_files" } else { "hidden_directories" };
            match selio::config::save_hidden(key, entry == "Yes") { Ok(()) => { self.settings_page(1); self.error = "Setting saved".into(); }, Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            return;
        }
        if self.settings == 2 {
            match entry.as_str() {
                label if label == self.default_editor => self.save_editor(vec![]),
                "Enter manually..." => self.settings_page(3),
                _ => if let Some(args) = self.editors.get(&entry).cloned() { self.save_editor(args); },
            }
            return;
        }
        if self.files {
            if let Some(path) = self.file_paths.get(&entry).cloned() {
                if path.is_dir() { self.load_files(path); return; }
                match selio::files::open(&path) { Ok(()) => el.exit(), Err(e) => self.error = crate::diagnostic::message("Operation failed", &e) }
            }
            return;
        }
        if !self.passwords {
            if entry == "Files" { self.resume_files(); }
            else if entry == "Set" { self.settings_page(1); }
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
    fn draw(&mut self) -> Result<(), String> {
        self.adjust();
        let window = self.window.as_ref().ok_or("No window")?;
        let size = window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return Ok(()); };
        let rows: Vec<String> = self.cached.iter().skip(self.offset).take(self.visible()).cloned().collect();
        let count = if self.files { self.count } else { self.cached.len() };
        let values: std::collections::HashMap<String, String> = if self.settings == 1 {
            let yes_no = |v: io::Result<bool>| v.map(|v| if v { "Yes" } else { "No" }.to_owned()).unwrap_or_else(|_| "Error".into());
            std::collections::HashMap::from([
                ("Editor", selio::config::editor().map(|args| if args.is_empty() { self.default_editor.clone() } else { shlex::try_join(args.iter().map(String::as_str)).unwrap_or_else(|_| "Invalid".into()) }).unwrap_or_else(|_| "Error".into())),
                ("Hidden files", yes_no(selio::config::hidden("hidden_files"))),
                ("Hidden directories", yes_no(selio::config::hidden("hidden_directories"))),
                ("Password manager", selio::pass::Manager::setting_label().unwrap_or_else(|_| "Error".into())),
                ("Use exclusions", yes_no(selio::config::use_exclusions())),
                ("Excluded directories", selio::config::exclusions().map(|v| v.len().to_string()).unwrap_or_else(|_| "Error".into())),
            ]).into_iter().map(|(key, value)| (key.to_owned(), value)).collect()
        } else {
            let current = match self.settings {
                2 => selio::config::editor().ok().and_then(|args| if args.is_empty() { Some(self.default_editor.clone()) } else { shlex::try_join(args.iter().map(String::as_str)).ok() }),
                4 | 5 => selio::config::hidden(if self.settings == 4 { "hidden_files" } else { "hidden_directories" }).ok().map(|v| if v { "Yes" } else { "No" }.to_owned()),
                10 => selio::config::use_exclusions().ok().map(|v| if v { "Yes" } else { "No" }.to_owned()),
                12 => selio::config::password_manager().ok(),
                _ => None,
            };
            current.into_iter().map(|key| (key, "Current".to_owned())).collect()
        };
        let surface = self.surface.as_mut().ok_or("No surface")?;
        surface.resize(w,h).map_err(|e| e.to_string())?;
        let mut buf = surface.buffer_mut().map_err(|e| e.to_string())?;
        let (w,h) = (w.get() as usize,h.get() as usize);
        buf.fill(0x202124);
        let font = &self.font;
        let hint = if self.help { "F1: Close help" } else { "F1: Help" };
        let hint_x = w.saturating_sub(text_width(font, hint) + 20);
        if self.help {
            header_text(&mut buf,w,h,font,20,"Help",0xc5ad78);
            text(&mut buf,w,h,font,hint_x,31,hint,0xaaaaaa);
            if h >= 48 { buf[46*w..48*w].fill(0x494c50); }
            let mut lines = vec![("Up / Down", "Select result"), ("Backspace / Delete", "Erase last character"), ("Typing", "Search / enter text"), ("Esc", "Back / close"), ("Ctrl+Q", "Quit Selio"), ("F1", "Toggle help")];
            if self.files {
                lines.extend([("Enter", "Open file / enter directory"), ("Alt+Enter", "Open with system application"), ("Alt+Up", "Parent directory"), ("Ctrl+C", "Copy full path and close"), ("F / D", "File / directory"), ("L / !", "Symbolic link / broken link")]);
            } else if self.passwords {
                lines.push(("Enter", "Copy password and close"));
            } else if self.settings != 11 {
                lines.push(("Enter", "Select / confirm"));
            }
            lines.extend([("Mouse wheel", "Move selection"), ("Left click", if self.settings == 11 { "Select directory name" } else { "Activate result" })]);
            let column = lines.iter().map(|(key,_)| text_width(font,key)).max().unwrap_or(0) + 36;
            for (i,(key,description)) in lines.iter().enumerate() {
                let y = 52+i*24;
                if i%2 == 0 { for line in y..(y+24).min(h) { buf[line*w..(line+1)*w].fill(0x292b2e); } }
                text(&mut buf,w,h,font,20,y+18,key,0xefc36b);
                text(&mut buf,w,h,font,column,y+18,description,0xdddddd);
            }
            text(&mut buf,w,h,font,20,h.saturating_sub(12),"F1 / Esc: Close help",0xaaaaaa);
            return buf.present().map_err(|e| e.to_string());
        }
        let scope = self.file_root.as_ref().map(|p| format!("Scope: {}", p.display())).unwrap_or_default();
        let heading = if self.files {&scope} else if self.passwords {"Passwords"} else {match self.settings {1=>"Set",2=>"Set / Editor",3=>"Set / Editor / Manual",4=>"Set / Hidden files",5=>"Set / Hidden directories",7=>"Set / Excluded directories",8=>"Set / Exclusions / Add",9=>"Set / Exclusions / Remove",10=>"Set / Use exclusions",11=>"Set / Current exclusions",12=>"Set / Password manager",13=>"Set / Restore all defaults",_=>"Selio"}};
        let split = if self.files { heading.find(": ").map(|i| i+2) } else { heading.rfind(" / ").map(|i| i+3) };
        if let Some(i) = split {
            header_text(&mut buf,w,h,font,20,&heading[..i],0xa0a4aa);
            header_text(&mut buf,w,h,font,20+text_width_at(font,&heading[..i],19.0),&heading[i..],0xc5ad78);
        } else { header_text(&mut buf,w,h,font,20,heading,0xc5ad78); }
        for y in 0..46.min(h) { buf[y*w+hint_x.saturating_sub(8)..(y+1)*w].fill(0x202124); }
        text(&mut buf,w,h,font,hint_x,31,hint,0xaaaaaa);
        if h >= 48 { buf[46*w..48*w].fill(0x494c50); }
        if w > 40 { for y in 52..80.min(h) { buf[y*w+20..(y+1)*w-20].fill(0x2b2e33); } }
        let prompt = if self.settings == 3 {"Command: "} else if self.settings == 8 {"Name: "} else {"Search: "};
        text(&mut buf,w,h,font,28,72,prompt,0xa0a4aa);
        let query_x = 28 + text_width(font,prompt);
        text(&mut buf,w,h,font,query_x,72,&self.query,0xf0f0f0);
        let caret = query_x.saturating_add(text_width(font,&self.query));
        if self.focused && caret < w.saturating_sub(20) { for y in 57..74.min(h) { buf[y*w+caret] = 0xefc36b; } }
        let value_x = if values.is_empty() { 0 } else {
            28 + self.entries.iter().map(|key| text_width(font,key)).max().unwrap_or(0) + 24
        };
        for (i,row) in rows.iter().enumerate() {
            let y = ROW_TOP+i*26;
            let selected = i+self.offset == self.selected;
            if selected { for line in y..(y+26).min(h) { if w > 40 { buf[line*w+20..(line+1)*w-20].fill(0x465747); } } }
            let destructive = (self.settings == 1 && row == "Restore all defaults") || (self.settings == 13 && row == "Confirm restore all defaults");
            let ranges = if destructive { Vec::new() } else { selio::match_ranges(&self.query,row,false) };
            let prefix = if self.files || self.passwords { row.rfind(['/', '\\']).map_or(0, |i| i+1) } else { 0 };
            if self.files {
                use selio::files::EntryKind::*;
                if let Some(kind) = self.file_kinds.get(row.as_str()) {
                    let (marker, color) = match kind { File => ("F", 0x9acb8b), Directory => ("D", 0x92b5d5), Link => ("L", 0xb69bcf), BrokenLink => ("!", 0xdf8b80) };
                    text(&mut buf,w,h,font,28,y+19,marker,color);
                }
            }
            text_row(&mut buf,w,h,font,if self.files {52} else if self.settings == 11 {20 + text_width(font, "00000000")} else {28},y+19,row,if destructive {0xf0a050} else {0xe2e4e6},&ranges,prefix);
            if let Some(value) = values.get(row.as_str()) { text(&mut buf,w,h,font,value_x,y+19,value,if self.settings == 1 {0xaaaaaa} else {0x9acb8b}); }
        }
        let footer = if self.error.is_empty() { if self.busy { format!("{count} results | Scanning...") } else { format!("{count} results (showing {}) | Enter | Esc", self.cached.len()) } } else { self.error.clone() };
        let footer_top = h.saturating_sub(34);
        if footer_top < h { buf[footer_top*w..(footer_top+1)*w].fill(0x414449); }
        text(&mut buf,w,h,font,20,h.saturating_sub(12),&footer,if self.error.is_empty() {0xb0b4ba} else {0xefc36b});
        buf.present().map_err(|e| e.to_string())
    }
}
impl ApplicationHandler for Picker {
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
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
                    el.set_control_flow(winit::event_loop::ControlFlow::Wait);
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
                if self.files {
                    if self.modifiers.control_key() && !self.modifiers.alt_key() && matches!(&event.logical_key, Key::Character(c) if c.eq_ignore_ascii_case("c")) {
                        if let Some(path)=self.cached.get(self.selected).and_then(|s|self.file_paths.get(s)) { match selio::files::copy_path(path) { Ok(())=>el.exit(), Err(e)=>self.error=crate::diagnostic::message("File operation failed", &e) } }
                        if let Some(w)=&self.window {w.request_redraw();} return;
                    }
                    if self.modifiers.alt_key() && event.logical_key == Key::Named(NamedKey::ArrowUp) { self.parent_scope(); if let Some(w)=&self.window {w.request_redraw();} return; }
                    if self.modifiers.alt_key() && event.logical_key == Key::Named(NamedKey::Enter) {
                        if let Some(path)=self.cached.get(self.selected).and_then(|s|self.file_paths.get(s)) { match selio::files::open_system(path) { Ok(())=>el.exit(), Err(e)=>self.error=crate::diagnostic::message("File operation failed", &e) } }
                        if let Some(w)=&self.window {w.request_redraw();} return;
                    }
                }
                if (self.modifiers.control_key() || self.modifiers.alt_key())
                    && !event.text.as_ref().is_some_and(|s| accepts_text(self.modifiers, s)) { return; }
                match event.logical_key {
                    Key::Named(NamedKey::Escape)=>if self.settings > 0 { self.settings_page(match self.settings { 4 | 5 | 7 | 10 | 12 | 13 => 1, 8 | 9 | 11 => 7, n => n-1 }); } else if self.files || self.passwords { self.menu(); } else { el.exit(); },
                    Key::Named(NamedKey::Enter)=>self.activate(el),
                    Key::Named(NamedKey::ArrowUp)=>self.selected=self.selected.saturating_sub(1),
                    Key::Named(NamedKey::ArrowDown)=>self.selected=self.selected.saturating_add(1),
                    Key::Named(NamedKey::Backspace | NamedKey::Delete)=>{self.query.pop();self.selected=0;self.offset=0;self.refresh();},
                    _=>{if let Some(s)=event.text {if accepts_text(self.modifiers, &s){self.query.push_str(&s);self.selected=0;self.offset=0;self.refresh();}}}
                }
            },
            WindowEvent::CursorMoved{position,..}=>{self.mouse=(position.x,position.y);return;},
            WindowEvent::MouseInput{state:ElementState::Pressed,button:MouseButton::Left,..}=>{
                if !self.help && self.mouse.1>=ROW_TOP as f64 {let row=((self.mouse.1-ROW_TOP as f64)/26.0) as usize; if row<self.visible() && row+self.offset<self.cached.len(){self.selected=row+self.offset;self.activate(el);}}
            },
            WindowEvent::MouseWheel{delta,..}=>{if self.help {return;} let y=match delta{MouseScrollDelta::LineDelta(_,y)=>y as f64,MouseScrollDelta::PixelDelta(p)=>p.y/26.0};if y>0.0{self.selected=self.selected.saturating_sub(y.ceil() as usize);}else{self.selected=self.selected.saturating_add((-y).ceil() as usize);}},
            _=>{}
        }
        if let Some(w)=&self.window {w.request_redraw();}
    }
}
pub fn open(passwords:bool, files:Option<PathBuf>)->io::Result<()> {
    let paths=["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf","/usr/share/fonts/TTF/DejaVuSans.ttf","/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf","C:/Windows/Fonts/segoeui.ttf"];
    let bytes=std::env::var_os("SELIO_FONT").and_then(|p|std::fs::read(p).ok()).or_else(||paths.iter().find_map(|p|std::fs::read(p).ok())).ok_or_else(||io::Error::other("Set SELIO_FONT to a local TrueType font"))?;
    let font=Font::from_bytes(bytes,FontSettings::default()).map_err(io::Error::other)?;
    let mut picker=Picker{window:None,surface:None,font,fatal_error:None,manager:None,password_list:None,default_editor:"System default".into(),copy_result:None,entries:vec!["Passwords".into(), "Files".into(), "Set".into()],query:String::new(),selected:0,offset:0,mouse:(0.0,0.0),error:String::new(),passwords:false,settings:0,editors:Default::default(),files:false,file_root:None,saved_files:None,modifiers:ModifiersState::empty(),focused:false,help:false,search:None,generation:0,busy:false,count:0,cached:Vec::new(),file_paths:Default::default(),file_kinds:Default::default()};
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
