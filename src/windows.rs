//! Native, searchable top-level windows. Application names and workspace labels
//! are transient. A selected identity is revalidated before activation.
use std::io;

#[derive(Clone, Debug)]
pub struct Target {
    pub label: String,
    pub workspace: String,
    id: usize,
    pid: Option<u32>,
}

fn clean(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(any(target_os = "linux", test))]
fn workspace_label(index: Option<u32>, names: &[String]) -> String {
    match index {
        None => "—".into(),
        Some(u32::MAX) => "All".into(),
        Some(n) => names.get(n as usize).filter(|s| !s.is_empty())
            .cloned().unwrap_or_else(|| (u64::from(n) + 1).to_string()),
    }
}

impl Target {
    fn new(id: usize, pid: Option<u32>, title: &str, app: &str, workspace: String) -> Option<Self> {
        let app = clean(app);
        // Prefer the application identity; use a short title only if the
        // operating system supplies no usable application identity.
        let fallback = clean(title);
        let source = if app.is_empty() {
            fallback.rsplit(" — ").next().unwrap_or(&fallback).rsplit(" - ").next().unwrap_or(&fallback)
        } else { &app };
        let label = crate::applications::short_name(source);
        if label.is_empty() { return None; }
        Some(Self { label, workspace, id, pid })
    }

    pub fn activate(&self) -> io::Result<()> { platform::activate(self) }
}

pub fn discover(cancelled: &impl Fn() -> bool) -> io::Result<Vec<Target>> {
    platform::discover(cancelled)
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use x11rb::{connection::Connection, protocol::xproto::{Atom, AtomEnum, ClientMessageEvent,
        ConnectionExt, EventMask, Window}, rust_connection::RustConnection};

    fn unavailable() -> io::Error { io::Error::other("Window switching requires an EWMH-compatible X11 session") }
    fn failed() -> io::Error { io::Error::other("Cannot communicate with the window manager") }
    fn connect() -> io::Result<(RustConnection, Window)> {
        // Do not present an incomplete Xwayland-only list as all Wayland windows.
        if std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s.eq_ignore_ascii_case("wayland"))
            || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|s| !s.is_empty()) {
            return Err(io::Error::other("Windows mode is not available on this Wayland session"));
        }
        let (conn, screen) = x11rb::connect(None).map_err(|_| unavailable())?;
        let root = conn.setup().roots.get(screen).ok_or_else(unavailable)?.root;
        Ok((conn, root))
    }

    fn atom(conn: &RustConnection, name: &str) -> io::Result<Atom> {
        conn.intern_atom(false, name.as_bytes()).map_err(|_| failed())?
            .reply().map(|r| r.atom).map_err(|_| failed())
    }

    fn values(conn: &RustConnection, window: Window, property: Atom, kind: AtomEnum) -> Option<Vec<u32>> {
        let reply = conn.get_property(false, window, property, kind, 0, 16384).ok()?.reply().ok()?;
        if reply.type_ == 0 { return None; }
        let values = reply.value32()?.collect();
        Some(values)
    }

    fn text(conn: &RustConnection, window: Window, property: Atom) -> Option<String> {
        let reply = conn.get_property(false, window, property, AtomEnum::ANY, 0, 2048).ok()?.reply().ok()?;
        if reply.format != 8 { return None; }
        Some(String::from_utf8_lossy(&reply.value).into_owned())
    }

    struct Atoms {
        client_list: Atom, stacking: Atom, name: Atom, pid: Atom, state: Atom,
        skip_taskbar: Atom, kind: Atom, dock: Atom, desktop: Atom, active: Atom,
        workspace: Atom, workspace_names: Atom,
    }
    impl Atoms {
        fn new(c: &RustConnection) -> io::Result<Self> {
            Ok(Self { client_list: atom(c,"_NET_CLIENT_LIST")?, stacking: atom(c,"_NET_CLIENT_LIST_STACKING")?,
                name: atom(c,"_NET_WM_NAME")?, pid: atom(c,"_NET_WM_PID")?, state: atom(c,"_NET_WM_STATE")?,
                skip_taskbar: atom(c,"_NET_WM_STATE_SKIP_TASKBAR")?, kind: atom(c,"_NET_WM_WINDOW_TYPE")?,
                dock: atom(c,"_NET_WM_WINDOW_TYPE_DOCK")?, desktop: atom(c,"_NET_WM_WINDOW_TYPE_DESKTOP")?,
                active: atom(c,"_NET_ACTIVE_WINDOW")?, workspace: atom(c,"_NET_WM_DESKTOP")?,
                workspace_names: atom(c,"_NET_DESKTOP_NAMES")? })
        }
        fn clients(&self, c: &RustConnection, root: Window) -> io::Result<Vec<Window>> {
            if let Some(mut rows) = values(c,root,self.stacking,AtomEnum::WINDOW) {
                rows.reverse(); // topmost first
                Ok(rows)
            } else {
                values(c,root,self.client_list,AtomEnum::WINDOW).ok_or_else(unavailable)
            }
        }
        fn pid(&self, c: &RustConnection, id: Window) -> Option<u32> {
            values(c,id,self.pid,AtomEnum::CARDINAL)?.first().copied()
        }
        fn target(&self, c: &RustConnection, id: Window, names: &[String]) -> Option<Target> {
            let pid = self.pid(c,id);
            if pid == Some(std::process::id()) { return None; }
            let kinds = values(c,id,self.kind,AtomEnum::ATOM).unwrap_or_default();
            if kinds.contains(&self.dock) || kinds.contains(&self.desktop) { return None; }
            if values(c,id,self.state,AtomEnum::ATOM).is_some_and(|s| s.contains(&self.skip_taskbar)) { return None; }
            let class = text(c,id,AtomEnum::WM_CLASS.into()).unwrap_or_default();
            let class = class.split('\0').filter(|s| !s.is_empty()).last().unwrap_or("");
            if class.eq_ignore_ascii_case("selio") { return None; }
            let title = if class.is_empty() {
                text(c,id,self.name).filter(|s| !s.trim().is_empty())
                    .or_else(|| text(c,id,AtomEnum::WM_NAME.into())).unwrap_or_default()
            } else { String::new() };
            let index = values(c,id,self.workspace,AtomEnum::CARDINAL).and_then(|v| v.first().copied());
            Target::new(id as usize,pid,&title,class,workspace_label(index,names))
        }
    }

    pub(super) fn discover(cancelled: &impl Fn() -> bool) -> io::Result<Vec<Target>> {
        let (c, root) = connect()?;
        let a = Atoms::new(&c)?;
        let names: Vec<_> = text(&c,root,a.workspace_names).unwrap_or_default().split('\0').map(clean).collect();
        let mut rows = Vec::new();
        for id in a.clients(&c,root)? {
            if cancelled() { break; }
            if let Some(target) = a.target(&c,id,&names) { rows.push(target); }
        }
        Ok(rows)
    }

    pub(super) fn activate(target: &Target) -> io::Result<()> {
        let (c, root) = connect()?;
        let a = Atoms::new(&c)?;
        let id = u32::try_from(target.id).map_err(|_| failed())?;
        if !a.clients(&c,root)?.contains(&id)
            || a.target(&c,id,&[]).is_none_or(|current| current.pid != target.pid) {
            return Err(io::Error::other("Selected window is no longer available"));
        }
        // EWMH source indication 2 means pager/window switcher.
        let current = values(&c,root,a.active,AtomEnum::WINDOW)
            .and_then(|v| v.first().copied()).unwrap_or(0);
        let event = ClientMessageEvent::new(32,id,a.active,[2,0,current,0,0]);
        c.send_event(false,root,EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,event)
            .map_err(|_| failed())?.check().map_err(|_| failed())?;
        c.flush().map_err(|_| failed())?;
        // A WM is allowed to reject an activation request.
        for _ in 0..25 {
            if values(&c,root,a.active,AtomEnum::WINDOW).is_some_and(|v| v.first() == Some(&id)) { return Ok(()); }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        Err(io::Error::other("Window manager did not activate the selected window"))
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{collections::HashMap, ffi::c_void};
    type Hwnd = isize;
    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(callback: extern "system" fn(Hwnd,isize)->i32, data: isize) -> i32;
        fn IsWindow(hwnd: Hwnd) -> i32;
        fn IsWindowVisible(hwnd: Hwnd) -> i32;
        fn GetWindow(hwnd: Hwnd, command: u32) -> Hwnd;
        fn GetWindowLongPtrW(hwnd: Hwnd, index: i32) -> isize;
        fn GetWindowTextLengthW(hwnd: Hwnd) -> i32;
        fn GetWindowTextW(hwnd: Hwnd, text: *mut u16, max: i32) -> i32;
        fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
        fn IsIconic(hwnd: Hwnd) -> i32;
        fn ShowWindowAsync(hwnd: Hwnd, show: i32) -> i32;
        fn SetForegroundWindow(hwnd: Hwnd) -> i32;
        fn GetForegroundWindow() -> Hwnd;
    }
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmGetWindowAttribute(hwnd: Hwnd, attr: u32, data: *mut u32, size: u32) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn QueryFullProcessImageNameW(process: isize, flags: u32, path: *mut u16, size: *mut u32) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }

    fn app_name(pid: u32) -> String {
        let handle = unsafe { OpenProcess(0x1000, 0, pid) }; // QUERY_LIMITED_INFORMATION
        if handle == 0 { return String::new(); }
        let mut path = vec![0u16; 32768];
        let mut size = path.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut size) };
        unsafe { CloseHandle(handle); }
        if ok == 0 { return String::new(); }
        let path = String::from_utf16_lossy(&path[..size as usize]);
        let name = path.rsplit('\\').next().unwrap_or("");
        // A packaged window may be hosted by a generic shell process.
        if name.eq_ignore_ascii_case("ApplicationFrameHost.exe") { String::new() }
        else { name.to_owned() }
    }

    // Public IVirtualDesktopManager exposes membership and GUIDs, not Task
    // View names or ordering. Group other desktops by GUID in this snapshot.
    #[repr(C)]
    #[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
    struct Guid { a: u32, b: u16, c: u16, d: [u8; 8] }
    const CLSID: Guid = Guid { a: 0xaa509086, b: 0x5ca9, c: 0x4c25, d: [0x8f,0x95,0x58,0x9d,0x3c,0x07,0xb4,0x8a] };
    const IID: Guid = Guid { a: 0xa5cd92ff, b: 0x29be, c: 0x454c, d: [0x8d,0x04,0xd8,0x28,0x79,0xfb,0x3f,0x1b] };
    #[repr(C)]
    struct DesktopVtable {
        query_interface: extern "system" fn(*mut DesktopObject, *const Guid, *mut *mut c_void) -> i32,
        add_ref: extern "system" fn(*mut DesktopObject) -> u32,
        release: extern "system" fn(*mut DesktopObject) -> u32,
        is_current: extern "system" fn(*mut DesktopObject, Hwnd, *mut i32) -> i32,
        get_id: extern "system" fn(*mut DesktopObject, Hwnd, *mut Guid) -> i32,
    }
    #[repr(C)]
    struct DesktopObject { vtable: *const DesktopVtable }
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
        fn CoCreateInstance(clsid: *const Guid, outer: *mut c_void, context: u32,
            iid: *const Guid, object: *mut *mut c_void) -> i32;
        fn CoUninitialize();
    }

    struct Desktops(*mut DesktopObject);
    impl Desktops {
        fn new() -> Option<Self> {
            if unsafe { CoInitializeEx(std::ptr::null_mut(), 2) } < 0 { return None; }
            let mut object = std::ptr::null_mut();
            if unsafe { CoCreateInstance(&CLSID, std::ptr::null_mut(), 5, &IID, &mut object) } < 0 || object.is_null() {
                unsafe { CoUninitialize(); }
                None
            } else { Some(Self(object.cast())) }
        }
        fn membership(&self, hwnd: Hwnd) -> Option<(Guid, bool)> {
            let vtable = unsafe { &*(*self.0).vtable };
            let mut id = Guid::default();
            let mut current = 0;
            if (vtable.get_id)(self.0, hwnd, &mut id) < 0 || (vtable.is_current)(self.0, hwnd, &mut current) < 0 { None }
            else { Some((id, current != 0)) }
        }
    }
    impl Drop for Desktops {
        fn drop(&mut self) {
            unsafe { ((*(*self.0).vtable).release)(self.0); CoUninitialize(); }
        }
    }

    fn pid(hwnd: Hwnd) -> Option<u32> {
        let mut pid = 0;
        (unsafe { GetWindowThreadProcessId(hwnd,&mut pid) } != 0 && pid != 0).then_some(pid)
    }

    fn target(hwnd: Hwnd, membership: Option<(Guid, bool)>, others: &mut HashMap<Guid,usize>) -> Option<Target> {
        let pid = pid(hwnd)?;
        if pid == std::process::id() || unsafe { IsWindowVisible(hwnd) } == 0 { return None; }
        // Ignore tool windows and owned windows unless explicitly app windows.
        let style = unsafe { GetWindowLongPtrW(hwnd,-20) };
        if style & 0x80 != 0 || (unsafe { GetWindow(hwnd,4) } != 0 && style & 0x40000 == 0) { return None; }
        let mut cloaked = 0u32;
        if unsafe { DwmGetWindowAttribute(hwnd,14,&mut cloaked,4) } >= 0 && cloaked != 0 {
            // Include shell-cloaked windows only when we can verify they are
            // on a different virtual desktop; skip other hidden surfaces.
            if cloaked != 2 || !membership.is_some_and(|(_, current)| !current) { return None; }
        }
        let length = unsafe { GetWindowTextLengthW(hwnd) }.clamp(0,8191);
        if length == 0 { return None; }
        let mut buffer = vec![0u16; length as usize + 1];
        let count = unsafe { GetWindowTextW(hwnd,buffer.as_mut_ptr(),buffer.len() as i32) };
        if count <= 0 { return None; }
        let workspace = match membership {
            Some((_, true)) => "Current".to_owned(),
            Some((id, false)) => {
                let next = others.len() + 1;
                format!("Other {}", others.entry(id).or_insert(next))
            },
            None => "—".to_owned(),
        };
        Target::new(hwnd as usize,Some(pid),&String::from_utf16_lossy(&buffer[..count as usize]),&app_name(pid),workspace)
    }

    pub(super) fn discover(cancelled: &impl Fn() -> bool) -> io::Result<Vec<Target>> {
        // EnumWindows calls back synchronously on this same worker thread.
        struct State<'a> { rows: Vec<Target>, cancelled: &'a dyn Fn() -> bool, desktops: Option<Desktops>, others: HashMap<Guid,usize> }
        extern "system" fn collect(hwnd: Hwnd,data: isize) -> i32 {
            let state = unsafe { &mut *(data as *mut State<'_>) };
            if (state.cancelled)() { return 0; }
            let membership = state.desktops.as_ref().and_then(|d| d.membership(hwnd));
            if let Some(row) = target(hwnd, membership, &mut state.others) { state.rows.push(row); }
            1
        }
        let mut state = State { rows: Vec::new(), cancelled, desktops: Desktops::new(), others: HashMap::new() };
        let success = unsafe { EnumWindows(collect,&mut state as *mut State<'_> as isize) };
        if success == 0 && !cancelled() { return Err(io::Error::other("Cannot enumerate desktop windows")); }
        Ok(state.rows)
    }

    pub(super) fn activate(target: &Target) -> io::Result<()> {
        let hwnd = target.id as Hwnd;
        if unsafe { IsWindow(hwnd) } == 0 || pid(hwnd) != target.pid {
            return Err(io::Error::other("Selected window is no longer available"));
        }
        if unsafe { IsIconic(hwnd) } != 0 { unsafe { ShowWindowAsync(hwnd,9); } }
        unsafe { SetForegroundWindow(hwnd); }
        for _ in 0..20 {
            if unsafe { GetForegroundWindow() } == hwnd { return Ok(()); }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        Err(io::Error::other("Windows did not activate the selected window (it may be on another desktop)"))
    }
}

#[cfg(not(any(windows,target_os = "linux")))]
mod platform {
    use super::*;
    pub(super) fn discover(_: &impl Fn() -> bool) -> io::Result<Vec<Target>> { Err(io::Error::other("Windows mode is unsupported")) }
    pub(super) fn activate(_: &Target) -> io::Result<()> { Err(io::Error::other("Windows mode is unsupported")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_application_name_and_identity() {
        let t = Target::new(123,Some(45),"Example\n title — Browser","chromium","2: work".into()).unwrap();
        assert_eq!(t.label,"Chromium");
        assert_eq!(t.workspace,"2: work");
        assert_eq!(t.id,123);
        assert_eq!(t.pid,Some(45));
        assert!(Target::new(123,None,"","","—".into()).is_none());
        assert_eq!(Target::new(123,None,"Document - Example","", "—".into()).unwrap().label,"Example");
        assert_eq!(Target::new(123,None,"Document","googledrivefs.exe", "—".into()).unwrap().label,"Google Drive");
    }
    #[test]
    fn ewmh_names_and_numbers() {
        let names = vec!["1: edutor".to_owned(), "2: selio".to_owned(), String::new()];
        assert_eq!(workspace_label(Some(1),&names),"2: selio");
        assert_eq!(workspace_label(Some(2),&names),"3");
        assert_eq!(workspace_label(Some(3),&names),"4");
        assert_eq!(workspace_label(Some(u32::MAX),&names),"All");
        assert_eq!(workspace_label(None,&names),"—");
    }
}
