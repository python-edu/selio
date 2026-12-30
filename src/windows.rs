//! Native, searchable top-level windows. Window titles remain in memory and
//! are never logged. A selected identity is revalidated before activation.
use std::io;

#[derive(Clone, Debug)]
pub struct Target {
    pub label: String,
    id: usize,
    pid: Option<u32>,
}

fn clean(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Target {
    fn new(id: usize, pid: Option<u32>, title: &str, app: &str) -> Option<Self> {
        let title = clean(title);
        let app = clean(app);
        let label = match (title.is_empty(), app.is_empty()) {
            (true, true) => return None,
            (true, false) => app,
            (false, true) => title,
            (false, false) if title.eq_ignore_ascii_case(&app) => title,
            (false, false) => format!("{title} — {app}"),
        };
        Some(Self { label, id, pid })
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
    }
    impl Atoms {
        fn new(c: &RustConnection) -> io::Result<Self> {
            Ok(Self { client_list: atom(c,"_NET_CLIENT_LIST")?, stacking: atom(c,"_NET_CLIENT_LIST_STACKING")?,
                name: atom(c,"_NET_WM_NAME")?, pid: atom(c,"_NET_WM_PID")?, state: atom(c,"_NET_WM_STATE")?,
                skip_taskbar: atom(c,"_NET_WM_STATE_SKIP_TASKBAR")?, kind: atom(c,"_NET_WM_WINDOW_TYPE")?,
                dock: atom(c,"_NET_WM_WINDOW_TYPE_DOCK")?, desktop: atom(c,"_NET_WM_WINDOW_TYPE_DESKTOP")?,
                active: atom(c,"_NET_ACTIVE_WINDOW")? })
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
        fn target(&self, c: &RustConnection, id: Window) -> Option<Target> {
            let pid = self.pid(c,id);
            if pid == Some(std::process::id()) { return None; }
            let kinds = values(c,id,self.kind,AtomEnum::ATOM).unwrap_or_default();
            if kinds.contains(&self.dock) || kinds.contains(&self.desktop) { return None; }
            if values(c,id,self.state,AtomEnum::ATOM).is_some_and(|s| s.contains(&self.skip_taskbar)) { return None; }
            let class = text(c,id,AtomEnum::WM_CLASS.into()).unwrap_or_default();
            let class = class.split('\0').filter(|s| !s.is_empty()).last().unwrap_or("");
            if class.eq_ignore_ascii_case("selio") { return None; }
            let title = text(c,id,self.name).filter(|s| !s.trim().is_empty())
                .or_else(|| text(c,id,AtomEnum::WM_NAME.into())).unwrap_or_default();
            Target::new(id as usize,pid,&title,class)
        }
    }

    pub(super) fn discover(cancelled: &impl Fn() -> bool) -> io::Result<Vec<Target>> {
        let (c, root) = connect()?;
        let a = Atoms::new(&c)?;
        let mut rows = Vec::new();
        for id in a.clients(&c,root)? {
            if cancelled() { break; }
            if let Some(target) = a.target(&c,id) { rows.push(target); }
        }
        Ok(rows)
    }

    pub(super) fn activate(target: &Target) -> io::Result<()> {
        let (c, root) = connect()?;
        let a = Atoms::new(&c)?;
        let id = u32::try_from(target.id).map_err(|_| failed())?;
        if !a.clients(&c,root)?.contains(&id)
            || a.target(&c,id).is_none_or(|current| current.pid != target.pid) {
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

    fn pid(hwnd: Hwnd) -> Option<u32> {
        let mut pid = 0;
        (unsafe { GetWindowThreadProcessId(hwnd,&mut pid) } != 0 && pid != 0).then_some(pid)
    }

    fn target(hwnd: Hwnd) -> Option<Target> {
        let pid = pid(hwnd)?;
        if pid == std::process::id() || unsafe { IsWindowVisible(hwnd) } == 0 { return None; }
        // Ignore tool windows and owned windows unless explicitly app windows.
        let style = unsafe { GetWindowLongPtrW(hwnd,-20) };
        if style & 0x80 != 0 || (unsafe { GetWindow(hwnd,4) } != 0 && style & 0x40000 == 0) { return None; }
        let mut cloaked = 0u32;
        if unsafe { DwmGetWindowAttribute(hwnd,14,&mut cloaked,4) } >= 0 && cloaked != 0 { return None; }
        let length = unsafe { GetWindowTextLengthW(hwnd) }.clamp(0,8191);
        if length == 0 { return None; }
        let mut buffer = vec![0u16; length as usize + 1];
        let count = unsafe { GetWindowTextW(hwnd,buffer.as_mut_ptr(),buffer.len() as i32) };
        if count <= 0 { return None; }
        Target::new(hwnd as usize,Some(pid),&String::from_utf16_lossy(&buffer[..count as usize]),"")
    }

    pub(super) fn discover(cancelled: &impl Fn() -> bool) -> io::Result<Vec<Target>> {
        // EnumWindows calls back synchronously on this same worker thread.
        struct State<'a> { rows: Vec<Target>, cancelled: &'a dyn Fn() -> bool }
        extern "system" fn collect(hwnd: Hwnd,data: isize) -> i32 {
            let state = unsafe { &mut *(data as *mut State<'_>) };
            if (state.cancelled)() { return 0; }
            if let Some(row) = target(hwnd) { state.rows.push(row); }
            1
        }
        let mut state = State { rows: Vec::new(), cancelled };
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
        if unsafe { SetForegroundWindow(hwnd) } == 0 && unsafe { GetForegroundWindow() } != hwnd {
            return Err(io::Error::other("Windows did not grant foreground activation"));
        }
        Ok(())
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
    fn titles_preserve_identity_and_remove_control_characters() {
        let target = Target::new(123,Some(45),"Example\n title","Browser").unwrap();
        assert_eq!(target.label,"Example title — Browser");
        assert_eq!(target.id,123);
        assert_eq!(target.pid,Some(45));
        assert!(Target::new(123,None,"","").is_none());
        assert_eq!(Target::new(123,None,"Browser","browser").unwrap().label,"Browser");
    }
}
