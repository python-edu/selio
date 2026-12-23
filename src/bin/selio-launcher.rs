#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    use std::{ffi::c_void, os::windows::process::CommandExt, process::Command};
    #[repr(C)]
    struct Message { hwnd: *mut c_void, message: u32, wparam: usize, lparam: isize, time: u32, x: i32, y: i32, private: u32 }
    #[link(name = "user32")]
    extern "system" {
        fn RegisterHotKey(hwnd: *mut c_void, id: i32, modifiers: u32, key: u32) -> i32;
        fn UnregisterHotKey(hwnd: *mut c_void, id: i32) -> i32;
        fn GetMessageW(msg: *mut Message, hwnd: *mut c_void, min: u32, max: u32) -> i32;
        fn MessageBoxW(hwnd: *mut c_void, text: *const u16, title: *const u16, flags: u32) -> i32;
    }
    let null = std::ptr::null_mut();
    let notify = |text: &str| {
        let text: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        let title: Vec<u16> = "Selio".encode_utf16().chain(Some(0)).collect();
        unsafe { MessageBoxW(null, text.as_ptr(), title.as_ptr(), 0x10); }
    };
    let launch = |passwords: bool| -> std::io::Result<std::process::Child> {
        let exe = std::env::current_exe()?.with_file_name("selio.exe");
        let mut cmd = Command::new(exe);
        cmd.creation_flags(0x08000000).arg("--foreground"); // CREATE_NO_WINDOW
        if passwords { cmd.arg("pass"); }
        cmd.spawn()
    };
    if std::env::args().nth(1).as_deref() != Some("--hotkey") {
        if launch(false).is_err() { notify("Cannot start Selio."); }
        return;
    }
    // MOD_ALT | MOD_NOREPEAT; VK_P
    if unsafe { RegisterHotKey(null, 1, 0x4001, 0x50) } == 0 {
        notify("Cannot register Alt+P. The shortcut may already be in use.");
        return;
    }
    let mut msg: Message = unsafe { std::mem::zeroed() };
    let mut picker: Option<std::process::Child> = None;
    while unsafe { GetMessageW(&mut msg, null, 0, 0) } > 0 {
        if msg.message != 0x0312 { continue; } // WM_HOTKEY
        if picker.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None))) { continue; }
        match launch(true) {
            Ok(child) => picker = Some(child),
            Err(_) => notify("Cannot start Selio passwords."),
        }
    }
    unsafe { UnregisterHotKey(null, 1); }
}

#[cfg(not(windows))]
fn main() {}
