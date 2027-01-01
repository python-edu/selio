//! Software-rendered desktop picker.
use std::{io, path::PathBuf, rc::Rc};
use winit::{application::ApplicationHandler, event::{WindowEvent, ElementState, MouseButton, MouseScrollDelta}, event_loop::{ActiveEventLoop, EventLoop}, keyboard::{Key, NamedKey, ModifiersState}, window::{Window, WindowId}};
use fontdue::{Font, FontSettings};

mod render;
mod text_edit;
mod shortcuts;
use shortcuts::Action;
use text_edit::{TextEdit, Input, Effect, Pointer, Area};
mod settings;
mod editor;
mod view;
mod background;
mod updater;
mod pick;
#[cfg(windows)]
mod pick_clipboard;
mod file_tabs;
mod download_date;
mod sync;
mod ssh_askpass;
pub(crate) use ssh_askpass::open as open_ssh_askpass;
#[cfg(feature = "password-edit")]
mod management;
#[cfg(feature = "password-edit")]
mod field;
#[cfg(feature = "password-edit")]
mod generator;
#[cfg(feature = "password-edit")]
mod delete;
use background::{PasswordList, ApplicationList, WindowList, ListJob};

const HEADER_EXTRA: usize = 14;
const ROW_TOP: usize = 74 + HEADER_EXTRA;
const WINDOW_COLUMNS_HEIGHT: usize = 26;
const FILE_SCOPE_HEIGHT: usize = 26;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page { Menu, Files, Drives, Passwords, Sync, Repository, PasswordSettings, SyncSetup, Applications, Windows, Settings(SettingsPage), #[cfg(feature = "password-edit")] Manage }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsPage {
    Root, Editor, ManualEditor, HiddenFiles, HiddenDirectories, Exclusions,
    AddExclusion, RemoveExclusion, UseExclusions, CurrentExclusions,
    PasswordManager, GlobalFileChooser, RestoreDefaults,
}

impl SettingsPage {
    fn parent(self) -> Page {
        use SettingsPage::*;
        match self {
            Root => Page::Menu,
            ManualEditor => Page::Settings(Editor),
            AddExclusion | RemoveExclusion | CurrentExclusions => Page::Settings(Exclusions),
            Editor | HiddenFiles | HiddenDirectories | Exclusions | UseExclusions
            | PasswordManager | GlobalFileChooser | RestoreDefaults => Page::Settings(Root),
        }
    }
}

struct Picker {
    pick: Option<pick::State>,
    updater: Option<updater::Updater>,
    sync: sync::State,
    daily_pull: Option<std::process::Child>,
    password_refresh_pending: bool,
    #[cfg(feature = "password-edit")]
    management: management::Browser,
    #[cfg(feature = "password-edit")]
    password_bookmark: Option<management::Bookmark>,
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
    application_list: Option<ApplicationList>,
    application_launch: Option<std::thread::JoinHandle<io::Result<()>>>,
    applications: Vec<selio::applications::Application>,
    application_rows: Vec<usize>,
    window_list: Option<WindowList>,
    windows: Vec<selio::windows::Target>,
    window_rows: Vec<usize>,
    window_discovery_error: Option<String>,
    default_editor: String,
    copy_result: Option<std::process::Child>,
    entries: Vec<String>,
    query: TextEdit,
    selected: usize,
    offset: usize,
    mouse: (f64, f64),
    error: String,
    page: Page,
    direct_mode: bool,
    editors: std::collections::HashMap<String, Vec<String>>,
    editor_completion: Option<editor::Completion>,
    file_root: Option<PathBuf>,
    file_tabs: file_tabs::State,
    network_list: Option<std::sync::mpsc::Receiver<io::Result<Vec<PathBuf>>>>,
    modifiers: ModifiersState,
    focused: bool,
    help: bool,
    help_offset: usize,
    shortcuts: shortcuts::Bindings,
    shortcut_warning: bool,
    search: Option<selio::file_search::Search>,
    search_settings: Option<selio::search::Settings>,
    compiled_search: Option<selio::search::Query>,
    generation: u64,
    search_busy: bool,
    count: usize,
    cached: Vec<String>,
    file_rows: Vec<(PathBuf, selio::files::EntryKind)>,
    file_dates: Vec<String>,
}
// Escape closes a direct invocation only at its root picker, not when
// cancelling a temporary page, help, a confirmation or a pending copy.
fn direct_escape_quits(direct_mode: bool, page: Page, temporary: bool) -> bool {
    direct_mode && matches!(page, Page::Files | Page::Passwords | Page::Applications | Page::Windows) && !temporary
}

// Only the password browse list clears its search before leaving.
fn password_search_active(page: Page, query: &str) -> bool {
    page == Page::Passwords && !query.is_empty()
}

fn quit_shortcut(key: &Key, modifiers: ModifiersState, escape_quits: bool) -> bool {
    shortcuts::ctrl(key, modifiers, "q")
        || (escape_quits && modifiers.is_empty() && *key == Key::Named(NamedKey::Escape))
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
            Page::SyncSetup => "Value: ",
            Page::Settings(SettingsPage::AddExclusion) => "Name: ",
            _ => "Search: ",
        }
    }

    fn query_area(page: Page, font: &render::ScaledFont, width: usize, shift: usize) -> Area {
        let prompt = Self::query_prompt(page);
        let px = |n: f32| (n * font.scale).round() as usize;
        Area { left: px(28.0) + render::text_width(font, prompt), right: width.saturating_sub(px(28.0)),
            top: px((54 + shift) as f32), row_height: px(24.0).max(1), baseline: px(18.0), rows: 1 }
    }

    fn query_pointer(&mut self, action: Pointer) -> bool {
        if self.help || self.copy_result.is_some() || matches!(self.page,Page::Sync|Page::Repository) { return false; }
        let Some(window) = &self.window else { return false; };
        let font = render::ScaledFont { font: &self.font, scale: (window.scale_factor()*self.gui_scale) as f32 };
        let shift = self.file_scope_height();
        let area = Self::query_area(self.page, &font, window.inner_size().width as usize, shift);
        let mut point = self.mouse;
        if matches!(action, Pointer::Press(_)) {
            let px = |n: f32| (n*font.scale).round() as usize;
            if area.right > area.left && point.0 >= px(20.0) as f64 && point.0 < (window.inner_size().width as usize).saturating_sub(px(20.0)) as f64
                && point.1 >= px((52 + shift) as f32) as f64 && point.1 < px((80 + shift) as f32) as f64 {
                point.0 = point.0.clamp(area.left as f64,(area.right-1) as f64);
                point.1 = point.1.clamp(area.top as f64,(area.top+area.row_height-1) as f64);
            }
        }
        let handled = self.query.pointer(action, point, area, &font, false);
        if handled && matches!(action, Pointer::Press(_)) {
            if let Some(pick) = &mut self.pick { pick.list_focused = false; }
            if self.editor_completion.take().is_some() { self.error.clear(); }
        }
        handled
    }

    fn reset_page(&mut self, page: Page) {
        if let Some(pick) = &mut self.pick { pick.end_range(); pick.list_focused = page == Page::Files; }
        self.page = page;
        self.application_list = None;
        self.applications.clear();
        self.application_rows.clear();
        self.window_list = None;
        self.windows.clear();
        self.window_rows.clear();
        self.window_discovery_error = None;
        self.editor_completion = None;
        self.query.clear(); self.selected = 0; self.offset = 0;
        self.entries.clear(); self.error.clear();
        self.search_settings = None; self.compiled_search = None;
    }

    fn load(&mut self) { self.load_passwords(Page::Passwords); }
    fn load_passwords(&mut self, page: Page) {
        self.sync = Default::default();
        #[cfg(feature = "password-edit")]
        { self.password_bookmark = None; }
        self.reset_page(page);
        self.manager = None;
        if page == Page::Passwords {
            self.search_settings = selio::config::password_search_settings().ok();
        }
        self.password_refresh_pending=false;
        self.start_password_list();
        self.refresh();
    }

    // Local listing never waits for Git or the network. The same worker
    // can refresh the existing list after a startup transfer finishes.
    fn start_password_list(&mut self) {
        let (sender, receiver) = std::sync::mpsc::channel();
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let token = cancelled.clone();
        let worker = std::thread::spawn(move || {
            let result = selio::pass::Manager::selected().and_then(|manager| {
                let initialized=manager.initialize_password_defaults().is_ok();
                let entries=manager.entries_until(&|| token.load(std::sync::atomic::Ordering::Relaxed))?;
                Ok((entries,manager,initialized))
            });
            let _ = sender.send(result);
        });
        self.password_list = Some(ListJob { receiver, cancelled, worker: Some(worker) });
    }
    fn load_applications(&mut self) {
        self.reset_page(Page::Applications);
        self.search_settings = selio::config::search_settings(selio::search::Profile::Selector).ok();
        let (sender, receiver) = std::sync::mpsc::channel();
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let token = cancelled.clone();
        let worker = std::thread::spawn(move || {
            let result = selio::applications::discover_progressive(
                &|| token.load(std::sync::atomic::Ordering::Relaxed),
                |apps| {let _=sender.send(Ok(background::ApplicationBatch{apps,complete:false}));},
            );
            let _=sender.send(result.map(|apps|background::ApplicationBatch{apps,complete:true}));
        });
        self.application_list = Some(ListJob { receiver, cancelled, worker: Some(worker) });
        self.refresh();
    }

    fn load_windows(&mut self) {
        self.reset_page(Page::Windows);
        self.search_settings = selio::config::search_settings(selio::search::Profile::Selector).ok();
        let (sender, receiver) = std::sync::mpsc::channel();
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let token = cancelled.clone();
        let worker = std::thread::spawn(move || {
            let result = selio::windows::discover(&|| token.load(std::sync::atomic::Ordering::Relaxed));
            let _ = sender.send(result);
        });
        self.window_list = Some(ListJob { receiver, cancelled, worker: Some(worker) });
        self.refresh();
    }

    fn switch_app_page(&mut self) {
        let query = self.query.as_str().to_owned();
        match self.page {
            Page::Applications => self.load_windows(),
            Page::Windows => self.load_applications(),
            _ => return,
        }
        if !query.is_empty() { self.query.set(query); self.refresh(); }
    }

    fn load_files(&mut self, root: PathBuf) {
        self.reset_page(Page::Files);
        self.file_tabs.remember_root(&root);
        self.file_root = Some(root.clone());
        self.cached.clear(); self.file_rows.clear(); self.file_dates.clear(); self.count = 0; self.search_busy = true; self.generation = 0;
        self.search = None;
        self.search_settings = selio::config::search_settings(selio::search::Profile::Files).ok();
        if let Some(settings) = self.search_settings {
            self.search = Some(if self.file_tabs.tab.dated() {
                selio::file_search::Search::start_downloads(root, settings)
            } else {
                selio::file_search::Search::start(root, settings)
            });
        }
        self.refresh();
    }
    fn file_scope_height(&self) -> usize {
        if matches!(self.page, Page::Files | Page::SyncSetup | Page::PasswordSettings) || (self.page == Page::Passwords && self.sync.configured()) { return FILE_SCOPE_HEIGHT; }
        #[cfg(feature = "password-edit")]
        if self.page == Page::Manage { return FILE_SCOPE_HEIGHT; }
        0
    }

    fn set_file_source(&mut self, tab: file_tabs::Tab) {
        self.file_tabs.tab = tab;
        self.file_tabs.source_error = None;
        match tab {
            file_tabs::Tab::Files => {
                match self.file_tabs.files_root.clone().map(Ok).unwrap_or_else(std::env::current_dir) {
                    Ok(root) => { self.load_files(root); return; }
                    Err(e) => { self.file_tabs.source_error = Some(e.to_string()); }
                }
            }
            file_tabs::Tab::Downloads => match selio::pick_sources::downloads() {
                Ok(root) => { self.load_files(root); return; }
                Err(e) => { self.file_tabs.source_error = Some(e.to_string()); }
            },
            file_tabs::Tab::Recent | file_tabs::Tab::Network => {}
        }
        self.reset_page(Page::Files);
        self.file_root = None;
        self.cached.clear(); self.file_rows.clear(); self.file_dates.clear(); self.count = 0;
        self.search = None; self.generation = 0; self.search_busy = false;
        self.search_settings = selio::config::search_settings(selio::search::Profile::Files).ok();
        if tab == file_tabs::Tab::Recent {
            if let Some(settings) = self.search_settings {
                self.search = Some(selio::file_search::Search::start_recent(settings));
                self.search_busy = true;
            }
        }
        if tab == file_tabs::Tab::Network && self.network_list.is_none() {
            let (sender, receiver) = std::sync::mpsc::channel();
            // The GUI never joins this worker: a disconnected mount/provider
            // may temporarily block a native call. Only one job per picker.
            std::thread::spawn(move || { let _ = sender.send(selio::network::shares()); });
            self.network_list = Some(receiver);
        }
        self.refresh();
    }

    fn network_active(&self) -> bool {
        self.page == Page::Files && self.file_tabs.tab == file_tabs::Tab::Network
    }

    fn network_discovered(&mut self, result: io::Result<Vec<PathBuf>>) {
        if !self.network_active() { return; }
        let query = self.query.as_str().to_owned();
        match result {
            Ok(roots) => {
                self.file_tabs.network_roots = roots;
                if let Some(scope) = self.file_tabs.current_share_scope() {
                    self.load_files(scope);
                    self.restore_file_query(query);
                } else {
                    self.file_tabs.network_share = None;
                    self.file_tabs.network_scope = None;
                    match self.file_tabs.network_roots.as_slice() {
                        [] => {
                            self.file_tabs.source_error = Some(format!("No connected network shares | {}: retry", self.shortcuts.label(Action::Locations)));
                            self.refresh();
                        }
                        [root] => {
                            let root = root.clone();
                            self.file_tabs.select_share(root.clone());
                            self.load_files(root);
                            self.restore_file_query(query);
                        }
                        _ => self.show_network_shares(),
                    }
                }
            }
            Err(e) => {
                self.file_tabs.network_roots.clear();
                self.file_tabs.source_error = Some(crate::diagnostic::message("Network share discovery failed", &e));
                self.refresh();
            }
        }
    }

    fn show_network_shares(&mut self) {
        if self.network_list.is_some() { return; }
        let entries = self.file_tabs.share_entries();
        if entries.is_empty() {
            let query = self.query.as_str().to_owned();
            self.set_file_source(file_tabs::Tab::Network);
            self.restore_file_query(query);
            return;
        }
        self.file_tabs.suspend(self.query.as_str());
        self.search = None; self.search_busy = false; self.count = 0;
        self.file_rows.clear(); self.file_dates.clear();
        self.reset_page(Page::Drives);
        self.entries = entries.into_iter().map(|(label, _)| label).collect();
        self.refresh();
    }

    fn switch_file_tab(&mut self, tab: file_tabs::Tab) {
        if self.file_tabs.tab == tab { return; }
        let query = self.query.as_str().to_owned();
        self.set_file_source(tab);
        self.restore_file_query(query);
    }

    fn restore_file_query(&mut self, query: String) {
        if !query.is_empty() {
            self.query.set(query);
            if let Some(pick) = &mut self.pick { pick.list_focused = false; }
            self.refresh();
        }
    }

    fn enter_file_directory(&mut self, directory: PathBuf) {
        if !self.network_active() {
            self.file_tabs.tab = file_tabs::Tab::Files;
        }
        self.load_files(directory);
    }

    fn parent_scope(&mut self) {
        if self.network_active() && self.file_root == self.file_tabs.network_share {
            self.show_network_shares();
            return;
        }
        if let Some(parent) = self.file_root.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf()) {
            self.enter_file_directory(parent);
        }
    }
    fn refresh(&mut self) {
        if matches!(self.page, Page::Files | Page::Passwords | Page::Applications | Page::Windows) {
            self.cached.clear(); self.file_rows.clear(); self.file_dates.clear(); self.application_rows.clear(); self.window_rows.clear(); self.count = 0;
            self.compiled_search = None;
            if self.page == Page::Files {
                if let Some(error) = self.file_tabs.source_error.as_ref() {
                    self.error = error.clone();
                    return;
                }
            }
            if self.page == Page::Windows {
                if let Some(error) = &self.window_discovery_error {
                    self.error = error.clone();
                    return;
                }
            }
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
            if self.page == Page::Applications {
                let result = compiled.search(self.applications.iter().map(|app| app.name.as_str()), &std::sync::atomic::AtomicBool::new(false))
                    .expect("uncancelled application search");
                self.count = result.total_matches;
                self.application_rows = result.hits.into_iter().map(|h| h.index).collect();
                self.cached = self.application_rows.iter().map(|&i| self.applications[i].label.clone()).collect();
            }
            if self.page == Page::Windows {
                if self.query.trim().is_empty() {
                    // Browse rows in snapshot order: IDs must appear 1, 2, 3...
                    self.count = self.windows.len();
                    self.window_rows = (0..self.count).collect();
                } else if let Some(index) = numeric_window_index(&self.query, self.windows.len()) {
                    // A numeric-only query addresses the original 1-based ID,
                    // not the workspace or a substring of the application name.
                    self.window_rows = index.into_iter().collect();
                    self.count = self.window_rows.len();
                } else {
                    let result = compiled.search(self.windows.iter().map(|window| window.label.as_str()), &std::sync::atomic::AtomicBool::new(false))
                        .expect("uncancelled window search");
                    self.count = result.total_matches;
                    self.window_rows = result.hits.into_iter().map(|h| h.index).collect();
                }
                self.cached = self.window_rows.iter().map(|&i| self.windows[i].label.clone()).collect();
            }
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
            if !matches!(self.page,Page::Menu|Page::PasswordSettings) { rows.sort_by(|a,b| {
                let restore = |s: &str| self.page == Page::Settings(SettingsPage::Root) && s == "Restore all defaults";
                restore(a.1).cmp(&restore(b.1)).then_with(|| a.0.cmp(&b.0)).then_with(|| selio::natural_cmp(a.1,b.1))
            }); }
            self.cached = rows.into_iter().map(|(_,s)| s.clone()).collect();
        }
    }
    fn dated_columns(&self) -> bool { self.page == Page::Files && self.file_tabs.tab.dated() }
    fn row_top(&self) -> usize { ROW_TOP + self.file_scope_height() + if self.page == Page::Windows || self.dated_columns() { WINDOW_COLUMNS_HEIGHT } else { 0 } }
    fn visible(&self) -> usize { self.window.as_ref().map(|w| ((w.inner_size().height as usize).saturating_sub(((self.row_top() + 42) as f64 * (w.scale_factor() * self.gui_scale)).round() as usize) / (26.0 * (w.scale_factor() * self.gui_scale)).round().max(1.0) as usize).max(1)).unwrap_or(1) }
    fn adjust(&mut self) {
        self.selected = self.selected.min(self.cached.len().saturating_sub(1));
        if self.selected < self.offset { self.offset = self.selected; }
        if self.selected >= self.offset + self.visible() { self.offset = self.selected + 1 - self.visible(); }
    }
    fn menu(&mut self) {
        self.sync = Default::default();
        if self.page == Page::Files {
            self.file_tabs.suspend(self.query.as_str());
        }
        self.password_list = None;
        self.password_refresh_pending = false;
        self.search = None;
        self.search_busy = false; self.count = 0;
        self.file_rows.clear(); self.file_dates.clear();
        self.reset_page(Page::Menu);
        self.entries = menu_entries();
        self.refresh();
    }

    fn show_drives(&mut self) {
        if self.network_active() { self.show_network_shares(); return; }
        let entries = match selio::files::locations() {
            Ok(entries) => entries,
            Err(e) => { self.error = crate::diagnostic::message("Location listing failed", &e); return; }
        };
        if self.page == Page::Files {
            self.file_tabs.suspend(self.query.as_str());
        }
        self.search = None;
        self.search_busy = false; self.count = 0;
        self.file_rows.clear(); self.file_dates.clear();
        self.reset_page(Page::Drives);
        self.entries = entries;
        self.refresh();
    }
    fn resume_files(&mut self, location: Option<PathBuf>) {
        if self.page == Page::Drives && self.file_tabs.tab == file_tabs::Tab::Network {
            let (_, query) = self.file_tabs.resume(None);
            if let Some(root) = location { self.file_tabs.select_share(root); }
            if let Some(scope) = self.file_tabs.current_share_scope() {
                self.load_files(scope);
            } else {
                // Cancelling the first share selection returns to the empty
                // Network tab, rather than immediately reopening the list.
                self.reset_page(Page::Files);
                self.file_root = None;
                self.search = None; self.search_busy = false;
                self.file_tabs.source_error = Some(format!("Choose a network share | {}", self.shortcuts.label(Action::Locations)));
                self.search_settings = selio::config::search_settings(selio::search::Profile::Files).ok();
                self.refresh();
            }
            self.restore_file_query(query);
            return;
        }
        let (tab, query) = self.file_tabs.resume(location);
        self.set_file_source(tab);
        self.restore_file_query(query);
    }
    fn confirm_pick(&mut self, el: &ActiveEventLoop, force: bool) {
        let row = self.file_rows.get(self.selected).cloned();
        if !force {
            if let Some((path, _)) = &row {
                if path.is_dir() {
                    self.enter_file_directory(path.clone()); return;
                }
            }
        }
        let Some(pick) = &mut self.pick else { return; };
        match pick.confirm(row.as_ref()) {
            Ok(true) => {
                #[cfg(windows)]
                if pick.clipboard {
                    let result = self.window.as_ref().ok_or_else(|| io::Error::other("No clipboard owner window"))
                        .and_then(|window| pick_clipboard::copy(window, pick.accepted.as_deref().unwrap_or_default()));
                    if let Err(e) = result {
                        pick.accepted = None;
                        self.error = format!("Clipboard copy failed: {e}");
                        return;
                    }
                }
                el.exit();
            }
            Ok(false) => self.error = "Select a file first".into(),
            Err(e) => self.error = e.to_string(),
        }
    }

    fn pick_move(&mut self, next: usize, extend: bool) {
        if self.file_rows.is_empty() { return; }
        let from = self.selected.min(self.file_rows.len()-1);
        let next = next.min(self.file_rows.len()-1);
        if let Some(pick) = &mut self.pick {
            pick.list_focused = true;
            if extend { pick.extend(&self.file_rows, from, next); }
            else { pick.end_range(); }
        }
        self.selected = next;
    }

    fn pick_click(&mut self, index: usize) {
        let Some(row) = self.file_rows.get(index) else { return; };
        let Some(pick) = &mut self.pick else { return; };
        if self.modifiers == ModifiersState::SHIFT { pick.extend(&self.file_rows, self.selected.min(self.file_rows.len()-1), index); }
        else if self.modifiers == ModifiersState::CONTROL { pick.toggle(row); }
        else if self.modifiers.is_empty() { pick.select(row); }
        else { return; }
        pick.list_focused = true;
        self.selected = index;
        self.error.clear();
    }

    fn activate(&mut self, el: &ActiveEventLoop) {
        if self.page == Page::Files && self.pick.is_some() { self.confirm_pick(el, false); return; }
        if matches!(self.page, Page::Settings(_)) { self.activate_settings(); return; }
        if matches!(self.page, Page::PasswordSettings | Page::SyncSetup) { self.activate_password_setting(); return; }
        if matches!(self.page,Page::Sync|Page::Repository) {return;}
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
            if self.file_tabs.tab == file_tabs::Tab::Network {
                if let Some((_, root)) = self.file_tabs.share_entries().into_iter().find(|(label, _)| label == &entry) {
                    self.resume_files(Some(root));
                }
            } else {
                self.resume_files(Some(PathBuf::from(entry)));
            }
            return;
        }
        if self.page == Page::Windows {
            if self.application_launch.is_none() {
                if let Some(window) = self.window_rows.get(self.selected).and_then(|&i| self.windows.get(i)).cloned() {
                    self.error = "Activating window...".into();
                    self.application_launch = Some(std::thread::spawn(move || window.activate()));
                }
            }
            return;
        }
        if self.page == Page::Applications {
            if self.application_launch.is_none() {
                if let Some(app) = self.application_rows.get(self.selected).and_then(|&i| self.applications.get(i)).cloned() {
                    self.error = "Launching application...".into();
                    self.application_launch = Some(std::thread::spawn(move || app.launch()));
                }
            }
            return;
        }
        if self.page == Page::Files {
            if let Some(path) = self.file_rows.get(self.selected).map(|(path, _)| path.clone()) {
                if path.is_dir() { self.enter_file_directory(path); return; }
                match selio::files::open(&path) {
                    Ok(()) => el.exit(),
                    Err(e) => {
                        crate::diagnostic::record("File opening failed", Some(e.kind()));
                        self.error = e.to_string();
                    }
                }
            }
            return;
        }
        if self.page != Page::Passwords {
            if entry == "Files" { self.resume_files(None); }
            else if entry == "Applications" { self.load_applications(); }
            else if entry == "Running apps" { self.load_windows(); }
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
                .with_title(if self.pick.as_ref().is_some_and(|p| p.clipboard) { "Selio — Copy files" } else if self.pick.is_some() { "Selio — Select files" } else { "Selio" })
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
        // Help is a real modal overlay in every context. No key or pointer
        // event may activate a hidden action behind it.
        if let WindowEvent::KeyboardInput { event, is_synthetic: false, .. } = &event {
            if self.focused && event.state == ElementState::Pressed {
                // A held action must never activate the next view/confirmation.
                if event.repeat && matches!(event.logical_key, Key::Named(NamedKey::Escape | NamedKey::Enter | NamedKey::F1)) { return; }
                if shortcuts::plain(event, self.modifiers, NamedKey::F1) {
                    self.help = !self.help;
                    self.help_offset = 0;
                    self.query.stop_drag();
                    #[cfg(feature = "password-edit")]
                    if let Some(field) = &mut self.field { field.stop_drag(); }
                    if let Some(w) = &self.window { w.request_redraw(); }
                    return;
                }
                if self.help && !shortcuts::ctrl(&event.logical_key, self.modifiers, "q") {
                    if shortcuts::plain(event, self.modifiers, NamedKey::Escape) { self.help = false; }
                    else if shortcuts::plain(event, self.modifiers, NamedKey::ArrowUp) { self.help_offset = self.help_offset.saturating_sub(1); }
                    else if shortcuts::plain(event, self.modifiers, NamedKey::ArrowDown) { self.help_offset = self.help_offset.saturating_add(1); }
                    if let Some(w) = &self.window { w.request_redraw(); }
                    return;
                }
            }
        }
        if self.help && matches!(&event, WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::CursorMoved { .. }) { return; }
        // A confirmed provider/Git configuration write is short and must
        // finish before the user switches stores or closes the process.
        if self.sync.manual_transfer_busy() && matches!(&event,WindowEvent::CloseRequested) {return;}
        if self.sync.setting_busy() && matches!(&event,WindowEvent::CloseRequested | WindowEvent::KeyboardInput{..} | WindowEvent::MouseInput{..} | WindowEvent::MouseWheel{..}) {return;}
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
            let temporary = self.help || self.copy_result.is_some() || self.application_launch.is_some();
            #[cfg(feature = "password-edit")]
            let temporary = temporary || self.field.is_some() || self.deletion.is_some();
            // Holding Escape must not clear the query and then close the
            // window through a repeated key event.
            if !temporary && self.page == Page::Passwords && self.focused
                && event.state == ElementState::Pressed
                && shortcuts::plain(event, self.modifiers, NamedKey::Escape)
            {
                if event.repeat { return; }
                if password_search_active(self.page, &self.query) {
                    self.query.clear();
                    self.selected = 0;
                    self.offset = 0;
                    self.error.clear();
                    self.refresh();
                    if let Some(w) = &self.window { w.request_redraw(); }
                    return;
                }
            }
            // A marked file set is cancelled before a direct picker exits.
            // Temporary views (especially Locations) keep their own Escape.
            if !temporary && self.page == Page::Files && self.focused
                && event.state == ElementState::Pressed
                && shortcuts::plain(event, self.modifiers, NamedKey::Escape)
                && self.pick.as_mut().is_some_and(|pick| pick.clear_selection())
            {
                self.error.clear();
                if let Some(w) = &self.window { w.request_redraw(); }
                return;
            }
            if self.focused && event.state == ElementState::Pressed
                && quit_shortcut(&event.logical_key, self.modifiers, direct_escape_quits(self.direct_mode, self.page, temporary))
            {
                if self.sync.manual_transfer_busy() {return;}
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
                if self.focused && event.state == ElementState::Pressed && shortcuts::plain(event, self.modifiers, NamedKey::Escape) {
                    self.cancel_copy(); self.error = "Copy cancelled".into();
                    if let Some(w) = &self.window { w.request_redraw(); }
                    return;
                }
            }
        }
        if self.copy_result.is_some() && matches!(&event, WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. }) { return; }
        if self.application_launch.is_some() && matches!(&event, WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. }) { return; }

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
                if self.page==Page::Sync && (self.sync.confirming_push() || self.sync.confirming_pull()) {
                    if !event.repeat && self.modifiers.is_empty() {
                        match event.logical_key {
                            Key::Named(NamedKey::Enter) if self.sync.confirming_pull()=>self.confirm_pull(),
                            Key::Named(NamedKey::Escape) if self.sync.confirming_pull()=>self.cancel_pull(),
                            Key::Named(NamedKey::Enter)=>self.confirm_push(),
                            Key::Named(NamedKey::Escape)=>self.cancel_push(),
                            _=>{}
                        }
                    }
                    if let Some(w)=&self.window {w.request_redraw();}
                    return;
                }
                if self.page==Page::Sync && !event.repeat && shortcuts::ctrl(&event.logical_key,self.modifiers,"p") {
                    self.prepare_push();
                    if let Some(w)=&self.window {w.request_redraw();}
                    return;
                }
                if self.page == Page::Files
                    && (self.modifiers.is_empty() || self.modifiers == ModifiersState::SHIFT)
                    && event.logical_key == Key::Named(NamedKey::Tab) {
                    if !event.repeat {
                        let tab = self.file_tabs.tab.next(self.modifiers.shift_key());
                        self.switch_file_tab(tab);
                    }
                    if let Some(w) = &self.window { w.request_redraw(); }
                    return;
                }
                if self.page == Page::Files && self.pick.is_some() {
                    let movement = match &event.logical_key {
                        Key::Named(NamedKey::ArrowUp) => Some(self.selected.saturating_sub(1)),
                        Key::Named(NamedKey::ArrowDown) => Some(self.selected.saturating_add(1)),
                        _ => None,
                    };
                    let handled = if let Some(next) = movement.filter(|_| self.modifiers.is_empty() || self.modifiers == ModifiersState::SHIFT) {
                        self.pick_move(next, self.modifiers.shift_key()); true
                    } else if (self.modifiers.is_empty() || self.modifiers == ModifiersState::CONTROL)
                        && self.pick.as_ref().is_some_and(|pick| pick.space_toggles(self.modifiers == ModifiersState::CONTROL))
                        && (matches!(&event.logical_key, Key::Character(c) if c.as_str() == " ")
                            || event.logical_key == Key::Named(NamedKey::Space)
                            || event.physical_key == winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Space)) {
                        if !event.repeat {
                            if let (Some(pick), Some(row)) = (&mut self.pick, self.file_rows.get(self.selected)) {
                                pick.toggle(row);
                                pick.list_focused = true;
                                self.error.clear();
                            }
                        }
                        true
                    } else if self.modifiers == ModifiersState::CONTROL && event.logical_key == Key::Named(NamedKey::Enter) {
                        if !event.repeat { self.confirm_pick(el, true); } true
                    } else { false };
                    if handled { if let Some(w) = &self.window { w.request_redraw(); } return; }
                }
                if self.page==Page::PasswordSettings && self.modifiers.is_empty()
                    && matches!(event.logical_key,Key::Named(NamedKey::ArrowLeft|NamedKey::ArrowRight)) {
                    if !event.repeat {self.cycle_settings_group(event.logical_key==Key::Named(NamedKey::ArrowRight));}
                    if let Some(w)=&self.window {w.request_redraw();}
                    return;
                }
                if password_tabs_visible(self.page)
                    && (self.modifiers.is_empty() || self.modifiers == ModifiersState::SHIFT)
                    && event.logical_key == Key::Named(NamedKey::Tab) {
                    if !event.repeat { self.cycle_password_tab(self.modifiers.shift_key()); }
                    if let Some(w) = &self.window { w.request_redraw(); }
                    return;
                }
                if matches!(self.page, Page::Applications | Page::Windows)
                    && shortcuts::plain(&event,self.modifiers,NamedKey::Tab) {
                    if !event.repeat { self.switch_app_page(); }
                    if let Some(w) = &self.window { w.request_redraw(); }
                    return;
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
                if matches!(self.page,Page::Sync|Page::Repository) {
                    use sync::AuditAction;
                    if self.modifiers.is_empty() {
                        match event.logical_key {
                            Key::Named(NamedKey::Enter) if self.page==Page::Repository && !event.repeat => self.sync_action(AuditAction::Check),
                            Key::Named(NamedKey::Enter) if self.page==Page::Sync && !event.repeat => self.manual_pull(),
                            Key::Named(NamedKey::ArrowLeft) if self.page==Page::Repository => self.sync.switch_view(false),
                            Key::Named(NamedKey::ArrowRight) if self.page==Page::Repository => self.sync.switch_view(true),
                            Key::Named(NamedKey::Escape) => self.close_sync(),
                            Key::Named(NamedKey::ArrowUp) => self.sync.scroll=self.sync.scroll.saturating_sub(1),
                            Key::Named(NamedKey::ArrowDown) => self.sync.scroll=self.sync.scroll.saturating_add(1),
                            Key::Named(NamedKey::PageUp) => self.sync.scroll=self.sync.scroll.saturating_sub(8),
                            Key::Named(NamedKey::PageDown) => self.sync.scroll=self.sync.scroll.saturating_add(8),
                            Key::Named(NamedKey::Home) => self.sync.scroll=0,
                            Key::Named(NamedKey::End) => self.sync.scroll=usize::MAX,
                            _ => {}
                        }
                    }
                    if let Some(w)=&self.window {w.request_redraw();}
                    return;
                }
                match self.query.key(&event, self.modifiers, Input::Query, false) {
                    Ok(Effect::Ignored) => {}
                    Ok(effect) => {
                        if let Some(pick) = &mut self.pick { pick.list_focused = false; }
                        if self.editor_completion.take().is_some() || effect == Effect::Changed {
                            self.error.clear();
                        }
                        if effect == Effect::Changed {
                            if let Some(pick) = &mut self.pick { pick.end_range(); }
                            self.selected = 0; self.offset = 0; self.refresh();
                        }
                        if let Some(w)=&self.window {w.request_redraw();} return;
                    }
                    Err(error) => {
                        self.error = error.into();
                        if let Some(w)=&self.window {w.request_redraw();} return;
                    }
                }
                // Text selection takes precedence (notably Ctrl+C in Files).
                if let Some(action) = self.shortcuts.picker_action(self.page, &event.logical_key, self.modifiers) {
                    if !event.repeat {
                        match action {
                            Action::Locations => self.show_drives(),
                            Action::Parent => self.parent_scope(),
                            Action::CopyPath => {
                                if self.pick.is_some() { return; }
                                if let Some(path) = self.file_rows.get(self.selected).map(|(path, _)| path) {
                                    match selio::files::copy_path(path) {
                                        Ok(()) => el.exit(),
                                        Err(e) => self.error = crate::diagnostic::message("File operation failed", &e),
                                    }
                                }
                            }
                            Action::OpenSystem => {
                                if self.pick.is_some() { return; }
                                if let Some(path) = self.file_rows.get(self.selected).map(|(path, _)| path) {
                                    match selio::files::open_system(path) {
                                        Ok(()) => el.exit(),
                                        Err(e) => {
                                            crate::diagnostic::record("System file opening failed", Some(e.kind()));
                                            self.error = e.to_string();
                                        }
                                    }
                                }
                            }
                            #[cfg(feature = "password-edit")]
                            Action::DeletePassword => self.request_delete(),
                            #[cfg(feature = "password-edit")]
                            Action::EditPassword => self.edit_selected_password(),
                            #[cfg(feature = "password-edit")]
                            Action::NewPassword => self.begin_password_management(),
                            _ => {}
                        }
                    }
                    if let Some(w) = &self.window { w.request_redraw(); }
                    return;
                }
                if !self.modifiers.is_empty() { return; }
                match event.logical_key {
                    Key::Named(NamedKey::Escape)=>{
                        if matches!(self.page, Page::Sync | Page::Repository | Page::PasswordSettings | Page::SyncSetup) { self.close_sync(); if let Some(w)=&self.window {w.request_redraw();} return; }
                        #[cfg(feature = "password-edit")]
                        if self.page == Page::Manage { self.manage_back(); if let Some(w)=&self.window {w.request_redraw();} return; }

                        if self.page == Page::Drives {
                            if self.file_tabs.suspended() { self.resume_files(None); } else { self.menu(); }
                            if let Some(w)=&self.window {w.request_redraw();} return;
                        }
                        if let Page::Settings(page) = self.page { match page.parent() { Page::Settings(parent) => self.settings_page(parent), _ => self.menu() } } else if matches!(self.page, Page::Files | Page::Passwords | Page::Applications | Page::Windows) { self.menu(); } else { el.exit(); }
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
                        if self.password_delete_hit(size.width as usize,size.height as usize,&font,self.mouse) {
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

                if !self.help && password_tabs_visible(self.page) {
                    if let Some(w) = &self.window {
                        let font = render::ScaledFont { font: &self.font, scale: scale as f32 };
                        let (x, y) = self.mouse;
                        let boundary = header_hint_x(w.inner_size().width as usize, scale, render::text_width(&font, self.help_hint()));
                        if y >= 0.0 && y < (46.0 * scale).round() {
                            if let Some((tab,_,_)) = password_tab_positions(&font).into_iter().find(|(_,start,width)|
                                x >= *start as f64 && x < (*start+*width).min(boundary) as f64) {
                                self.select_password_tab(tab);
                                if let Some(w)=&self.window { w.request_redraw(); }
                                return;
                            }
                        }
                    }
                }
                if self.page==Page::PasswordSettings && self.mouse.1 >= (48.0*scale).round() && self.mouse.1 < (76.0*scale).round() {
                    let group=self.window.as_ref().and_then(|_| {
                        let font=render::ScaledFont{font:&self.font,scale:scale as f32};
                        sync::settings_tab_positions(&font).into_iter().find(|(_,x,width)| self.mouse.0>=*x as f64 && self.mouse.0<(*x+*width) as f64).map(|(g,_,_)|g)
                    });
                    if let Some(group)=group {self.select_settings_group(group);}
                    if let Some(w)=&self.window {w.request_redraw();}
                    return;
                }
                if self.page==Page::Sync {return;}
                if self.page == Page::Repository {
                    let action = self.window.as_ref().and_then(|w| {
                        if self.mouse.1 < (54.0*scale).round() || self.mouse.1 >= (82.0*scale).round() { return None; }
                        let font = render::ScaledFont {font:&self.font,scale:scale as f32};
                        sync::audit_buttons(&font).into_iter().find(|(_,range)| self.mouse.0 >= range.start as f64 && self.mouse.0 < range.end.min(w.inner_size().width as usize) as f64).map(|(action,_)|action)
                    });
                    if let Some(action) = action {self.sync_action(action);}
                    if let Some(w)=&self.window {w.request_redraw();}
                    return;
                }
                if !self.help && matches!(self.page, Page::Applications | Page::Windows) {
                    if let Some(w) = &self.window {
                        let font = render::ScaledFont { font: &self.font, scale: scale as f32 };
                        let (_, second) = app_tab_positions(&font);
                        let x = self.mouse.0;
                        let y = self.mouse.1;
                        let boundary = header_hint_x(w.inner_size().width as usize,scale,render::text_width(&font,self.help_hint()));
                        let first_start = (20.0 * scale).round();
                        let end = (second + render::text_width_at(&font,"Running apps",19.0)) as f64;
                        if y >= 0.0 && y < (46.0 * scale).round() && x >= first_start && x < end.min(boundary as f64) {
                            if (x < second as f64 && self.page == Page::Windows) || (x >= second as f64 && self.page == Page::Applications) {
                                self.switch_app_page();
                            }
                            if let Some(w) = &self.window { w.request_redraw(); }
                            return;
                        }
                    }
                }
                if self.page == Page::Files {
                    if let Some(w) = &self.window {
                        let font = render::ScaledFont { font: &self.font, scale: scale as f32 };
                        let (x, y) = self.mouse;
                        if y >= 0.0 && y < (46.0 * scale).round() {
                            let boundary = header_hint_x(w.inner_size().width as usize, scale, render::text_width(&font, self.help_hint()));
                            let tab = file_tab_positions(&font).into_iter().find(|(_, start, width)| {
                                x >= *start as f64 && x < (*start + *width).min(boundary) as f64
                            }).map(|(tab, _, _)| tab);
                            if let Some(tab) = tab { self.switch_file_tab(tab); }
                            if let Some(w) = &self.window { w.request_redraw(); }
                            return;
                        }
                    }
                }
                if !self.help && self.page == Page::Files {
                    if let Some(w) = &self.window {
                        let (x, y) = scope_header_bounds(w.inner_size().width as usize, scale);
                        if self.mouse.0 >= x.start as f64 && self.mouse.0 < x.end as f64
                            && self.mouse.1 >= y.start as f64 && self.mouse.1 < y.end as f64 {
                            self.show_drives();
                            if let Some(w) = &self.window { w.request_redraw(); }
                            return;
                        }
                    }
                }
                if self.page == Page::Files && self.pick.is_some() {
                    if let Some(w) = &self.window {
                        let size = w.inner_size();
                        let x = self.mouse.0;
                        let y = self.mouse.1;
                        if x >= f64::from(size.width) - 132.0*scale && x < f64::from(size.width) - 20.0*scale
                            && y >= f64::from(size.height) - 31.0*scale && y < f64::from(size.height) - 3.0*scale {
                            self.confirm_pick(el, true);
                            if let Some(w) = &self.window { w.request_redraw(); }
                            return;
                        }
                    }
                }
                let top = (self.row_top() as f64 * scale).round();
                if !self.help && self.mouse.1>=top {
                    let row=((self.mouse.1-top)/(26.0 * scale).round().max(1.0)) as usize;
                    if row<self.visible() && row+self.offset<self.cached.len(){
                        let index = row+self.offset;
                        if self.page == Page::Files && self.pick.is_some() { self.pick_click(index); }
                        else {
                            self.selected=index;
                            // Never copy a secret merely by clicking a row,
                            // including a click that restores window focus.
                            if self.page != Page::Passwords { self.activate(el); }
                        }
                    }
                }
            },
            WindowEvent::MouseWheel{delta,..} if matches!(self.page,Page::Sync|Page::Repository) => {
                let scale = self.window.as_ref().map_or(1.0, |w|w.scale_factor()*self.gui_scale);
                let y = match delta {MouseScrollDelta::LineDelta(_,y)=>y as f64,MouseScrollDelta::PixelDelta(p)=>p.y/(27.0*scale).max(1.0)};
                if y>0.0 {self.sync.scroll=self.sync.scroll.saturating_sub(y.ceil() as usize);} else {self.sync.scroll=self.sync.scroll.saturating_add((-y).ceil() as usize);}
            },
            WindowEvent::MouseWheel{delta,..}=>{if self.help {return;} if let Some(pick) = &mut self.pick { pick.end_range(); pick.list_focused = self.page == Page::Files; } let y=match delta{MouseScrollDelta::LineDelta(_,y)=>y as f64,MouseScrollDelta::PixelDelta(p)=>p.y/(26.0 * self.window.as_ref().map_or(1.0, |w| w.scale_factor() * self.gui_scale)).round().max(1.0)};if y>0.0{self.selected=self.selected.saturating_sub(y.ceil() as usize);}else{self.selected=self.selected.saturating_add((-y).ceil() as usize);}},
            _=>{}
        }
        if let Some(w)=&self.window {w.request_redraw();}
    }
}
/// Some(None) means an ID query without a matching row (zero, out of range
/// or overflow). None means search by name using the selected search mode.
fn numeric_window_index(query: &str, len: usize) -> Option<Option<usize>> {
    let query = query.trim();
    if query.is_empty() || !query.bytes().all(|b| b.is_ascii_digit()) { return None; }
    Some(query.parse::<usize>().ok().and_then(|n| n.checked_sub(1)).filter(|&i| i < len))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PasswordTab { Browse, Manage, Sync, Repository, Settings }
impl PasswordTab {
    const ALL: [Self; 5] = [Self::Browse, Self::Manage, Self::Sync, Self::Repository, Self::Settings];
    fn label(self) -> &'static str { match self { Self::Browse => "Passwords", Self::Manage => "Manage passwords", Self::Sync => "Sync", Self::Repository => "Repository", Self::Settings => "Settings" } }
    fn enabled(self) -> bool { self != Self::Manage || cfg!(feature = "password-edit") }
    fn active(page: Page) -> Option<Self> {
        match page {
            Page::Passwords => Some(Self::Browse),
            #[cfg(feature = "password-edit")]
            Page::Manage => Some(Self::Manage),
            Page::Sync => Some(Self::Sync),
            Page::Repository=>Some(Self::Repository),
            Page::PasswordSettings|Page::SyncSetup=>Some(Self::Settings),
            _ => None,
        }
    }
}
fn password_tabs_visible(page: Page) -> bool { PasswordTab::active(page).is_some() }
fn password_tab_positions(font: &render::ScaledFont) -> Vec<(PasswordTab,usize,usize)> {
    let mut left = (20.0 * font.scale).round() as usize;
    PasswordTab::ALL.into_iter().map(|tab| {
        let width = render::text_width_at(font,tab.label(),16.0);
        let row = (tab,left,width);
        left += width + (20.0*font.scale).round() as usize;
        row
    }).collect()
}
impl Picker {
    fn select_password_tab(&mut self, tab: PasswordTab) {
        if !tab.enabled() || self.sync.confirming_push() || self.sync.confirming_pull() || self.password_list.is_some() || self.sync.manual_transfer_busy() || self.sync.setting_busy() || PasswordTab::active(self.page)==Some(tab) { return; }
        if self.daily_pull.is_some() {
            self.error = "Automatic download in progress; passwords can still be copied".into();
            return;
        }
        let target = match tab {
            PasswordTab::Sync=>Some(Page::Sync),
            PasswordTab::Repository=>Some(Page::Repository),
            PasswordTab::Settings=>Some(Page::PasswordSettings),
            _=>None,
        };
        if let Some(page)=target {self.open_password_subpage(page);return;}
        if self.page==Page::SyncSetup {self.close_sync();}
        if matches!(self.page,Page::Sync|Page::Repository|Page::PasswordSettings){self.close_sync();}
        match tab {
            PasswordTab::Browse=>{
                #[cfg(feature="password-edit")]
                if self.page==Page::Manage {self.return_to_passwords();}
            }
            PasswordTab::Manage=>{
                #[cfg(feature="password-edit")]
                if self.page==Page::Passwords {self.begin_password_management();}
            }
            _=>{}
        }
    }
    fn cycle_password_tab(&mut self, reverse: bool) {
        let Some(active) = PasswordTab::active(self.page) else { return; };
        let idx = PasswordTab::ALL.iter().position(|tab| *tab==active).unwrap_or(0);
        for step in 1..PasswordTab::ALL.len() {
            let next = PasswordTab::ALL[(idx + if reverse { PasswordTab::ALL.len()-step } else { step }) % PasswordTab::ALL.len()];
            if next.enabled() { self.select_password_tab(next); return; }
        }
    }
}

fn app_tab_positions(font: &render::ScaledFont) -> (usize,usize) {
    let left = (20.0 * font.scale).round() as usize;
    let second = left + render::text_width_at(font,"Applications",19.0) + (36.0 * font.scale).round() as usize;
    (left, second)
}

fn file_tab_positions(font: &render::ScaledFont) -> Vec<(file_tabs::Tab, usize, usize)> {
    let mut left = (20.0 * font.scale).round() as usize;
    file_tabs::Tab::ALL.into_iter().map(|tab| {
        let width = render::text_width_at(font, tab.label(), 19.0);
        let row = (tab, left, width);
        left += width + (36.0 * font.scale).round() as usize;
        row
    }).collect()
}

// Shared header geometry. The scope row is below the tabs and help hint.
fn header_hint_x(width: usize, scale: f64, hint_width: usize) -> usize {
    width.saturating_sub(hint_width.saturating_add((20.0 * scale).round() as usize))
}

fn scope_header_bounds(width: usize, scale: f64) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
    let px = |n: f64| (n * scale).round() as usize;
    (px(20.0)..width.saturating_sub(px(20.0)), px(48.0)..px((48 + FILE_SCOPE_HEIGHT) as f64))
}

fn menu_entries() -> Vec<String> {
    vec!["Passwords".into(), "Files".into(), "Applications".into(), "Running apps".into(), "Set".into()]
}
pub fn open(passwords:bool, files:Option<PathBuf>)->io::Result<()> {
    open_impl(passwords, files, None, None, None).map(|_| ())
}

pub fn open_update_result(status: &str, version: &str) -> io::Result<()> {
    open_impl(false, None, Some((status, version)), None, None).map(|_| ())
}

pub fn open_applications() -> io::Result<()> {
    open_impl(false, None, None, Some(Page::Applications), None).map(|_| ())
}

pub fn open_windows() -> io::Result<()> {
    open_impl(false, None, None, Some(Page::Windows), None).map(|_| ())
}

pub fn open_pick(root: PathBuf, multiple: bool) -> io::Result<()> {
    let paths = open_impl(false, Some(root), None, None, Some(pick::State::new(multiple)))?;
    if let Some(paths) = paths { pick::write_paths(io::stdout().lock(), &paths)?; }
    Ok(())
}

#[cfg(windows)]
pub fn open_pick_clipboard() -> io::Result<()> {
    let mut pick = pick::State::new(true);
    pick.clipboard = true;
    open_impl(false, Some(selio::files::home()?), None, None, Some(pick)).map(|_| ())
}

fn load_font() -> io::Result<Font> {
    let paths=["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf","/usr/share/fonts/TTF/DejaVuSans.ttf","/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf","C:/Windows/Fonts/segoeui.ttf"];
    let bytes=std::env::var_os("SELIO_FONT").and_then(|p|std::fs::read(p).ok()).or_else(||paths.iter().find_map(|p|std::fs::read(p).ok())).ok_or_else(||io::Error::other("Set SELIO_FONT to a local TrueType font"))?;
    Font::from_bytes(bytes,FontSettings::default()).map_err(io::Error::other)
}

pub fn daily_password_pull()->io::Result<()> {sync::daily_pull()}

fn spawn_daily_pull()->Option<std::process::Child> {
    if !selio::config::password_check_settings().ok()?.0 || !sync::daily_worker_needed() {return None;}
    let mut command=std::process::Command::new(std::env::current_exe().ok()?);
    command.arg("--daily-password-pull").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // A short-lived task survives closing the UI; no background service.
        unsafe {command.pre_exec(|| {if libc::setsid()==-1 {Err(io::Error::last_os_error())}else{Ok(())}});}
    }
    #[cfg(windows)]
    {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
    command.spawn().ok()
}

fn open_impl(passwords:bool, files:Option<PathBuf>, update_result: Option<(&str, &str)>, apps: Option<Page>, pick: Option<pick::State>)->io::Result<Option<Vec<PathBuf>>> {
    let font=load_font()?;
    let gui_scale = selio::config::gui_scale().unwrap_or_else(|e| {
        crate::diagnostic::record("Invalid GUI scale configuration", Some(e.kind()));
        selio::config::default_gui_scale()
    });
    let (shortcuts, shortcut_warning) = match shortcuts::Bindings::load() {
        Ok(bindings) => (bindings, false),
        Err(e) => {
            crate::diagnostic::record("Invalid shortcuts configuration", Some(e.kind()));
            (shortcuts::Bindings::default(), true)
        }
    };
    let daily_pull=if update_result.is_none(){spawn_daily_pull()}else{None};
    let mut picker=Picker{pick,updater:None,sync:Default::default(),daily_pull,password_refresh_pending:false,gui_scale,shortcuts,shortcut_warning,help_offset:0,#[cfg(feature = "password-edit")] management:Default::default(),#[cfg(feature = "password-edit")] password_bookmark:None,#[cfg(feature = "password-edit")] field:None,#[cfg(feature = "password-edit")] deletion:None,window:None,surface:None,font,fatal_error:None,manager:None,password_list:None,application_list:None,application_launch:None,applications:Vec::new(),application_rows:Vec::new(),window_list:None,windows:Vec::new(),window_rows:Vec::new(),window_discovery_error:None,default_editor:"System default".into(),copy_result:None,entries:menu_entries(),query:TextEdit::default(),selected:0,offset:0,mouse:(0.0,0.0),error:String::new(),page:Page::Menu,direct_mode:passwords || files.is_some() || apps.is_some(),editors:Default::default(),editor_completion:None,file_root:None,file_tabs:Default::default(),network_list:None,modifiers:ModifiersState::empty(),focused:false,help:false,search:None,search_settings:None,compiled_search:None,generation:0,search_busy:false,count:0,cached:Vec::new(),file_rows:Vec::new(),file_dates:Vec::new()};
    picker.refresh();
    if passwords {picker.load();}
    match apps { Some(Page::Applications) => picker.load_applications(), Some(Page::Windows) => picker.load_windows(), _ => {} }
    if let Some(root) = files {picker.load_files(root);}
    if let Some((status, version)) = update_result { picker.open_update_result(status, version); }
    EventLoop::new().map_err(|e|io::Error::other(e.to_string()))?.run_app(&mut picker).map_err(|e|io::Error::other(e.to_string()))?;
    match picker.fatal_error.take() { Some(error) => Err(io::Error::other(error)), None => Ok(picker.pick.take().and_then(|state| state.accepted)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope_header_geometry_excludes_tabs_help_and_query() {
        assert_eq!(scope_header_bounds(720, 1.0), (20..700, 48..74));
        assert_eq!(scope_header_bounds(900, 1.25), (25..875, 60..93));
        assert_eq!(scope_header_bounds(1440, 2.0), (40..1400, 96..148));
        let (x, y) = scope_header_bounds(720, 1.0);
        assert!(x.contains(&200) && y.contains(&60));
        assert!(!x.contains(&710) && !y.contains(&25) && !y.contains(&78));
        assert!(scope_header_bounds(10, 1.0).0.is_empty());
    }
    #[test]
    fn direct_escape_preserves_subview_cancellation() {
        for page in [Page::Files, Page::Passwords, Page::Applications, Page::Windows] {
            assert!(direct_escape_quits(true, page, false));
            assert!(!direct_escape_quits(false, page, false));
            // Help, copy and any pending confirmation take precedence.
            assert!(!direct_escape_quits(true, page, true));
        }
        assert!(!direct_escape_quits(true, Page::Drives, false));
        assert!(!direct_escape_quits(true, Page::Menu, false));
        assert!(!direct_escape_quits(true, Page::Settings(SettingsPage::Root), false));
        let esc = Key::Named(NamedKey::Escape);
        let q = Key::Character("q".into());
        assert!(!quit_shortcut(&esc, ModifiersState::empty(), direct_escape_quits(true, Page::Drives, false)));
        assert!(quit_shortcut(&q, ModifiersState::CONTROL, direct_escape_quits(true, Page::Drives, false)));
    }
    #[test]
    fn password_search_escape_is_contextual() {
        assert!(password_search_active(Page::Passwords, "test"));
        assert!(!password_search_active(Page::Passwords, ""));
        assert!(!password_search_active(Page::Files, "test"));
        assert!(!password_search_active(Page::Sync, "test"));
    }
    #[test]
    fn escape_quits_only_direct_invocation_and_ctrl_q_quits_both() {
        let esc = Key::Named(NamedKey::Escape);
        let q = Key::Character("q".into());
        let none = ModifiersState::empty();
        assert!(quit_shortcut(&esc, none, true));
        assert!(!quit_shortcut(&esc, none, false));
        assert!(!quit_shortcut(&esc, ModifiersState::CONTROL, true));
        assert!(quit_shortcut(&q, ModifiersState::CONTROL, true));
        assert!(quit_shortcut(&q, ModifiersState::CONTROL, false));
        assert!(!quit_shortcut(&q, none, true));
    }
    #[test]
    fn numeric_window_ids_are_stable_and_exact() {
        assert_eq!(numeric_window_index("3", 12), Some(Some(2)));
        assert_eq!(numeric_window_index(" 03 ", 12), Some(Some(2)));
        assert_eq!(numeric_window_index("0", 12), Some(None));
        assert_eq!(numeric_window_index("13", 12), Some(None));
        assert_eq!(numeric_window_index("999999999999999999999999999999", 12), Some(None));
        assert_eq!(numeric_window_index("Chrome", 12), None);
        assert_eq!(numeric_window_index("workspace 3", 12), None);
        assert_eq!(numeric_window_index("", 12), None);
    }
    #[test]
    fn main_menu_order() {
        assert_eq!(menu_entries(), vec!["Passwords", "Files", "Applications", "Running apps", "Set"]);
    }
    #[test]
    fn settings_navigation() {
        use SettingsPage::*;
        assert_eq!(Root.parent(), Page::Menu);
        assert_eq!(ManualEditor.parent(), Page::Settings(Editor));
        for page in [AddExclusion, RemoveExclusion, CurrentExclusions] {
            assert_eq!(page.parent(), Page::Settings(Exclusions));
        }
        for page in [Editor, HiddenFiles, HiddenDirectories, Exclusions, UseExclusions, PasswordManager, GlobalFileChooser, RestoreDefaults] {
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
