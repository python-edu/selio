#![cfg_attr(windows, windows_subsystem = "windows")]

// A single listener serves all registered modes. IDs must be unique.
#[cfg(any(windows, test))]
const HOTKEYS: [(i32, u32, &str, &str); 5] = [
    (1, 0x50, "Alt+P", "pass"),
    (2, 0x46, "Alt+F", "files"),
    (3, 0x41, "Alt+A", "apps"),
    (4, 0x44, "Alt+D", "windows"),
    (5, 0x4f, "Alt+O", "pick-clipboard"),
];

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
        fn SetTimer(hwnd: *mut c_void, id: usize, milliseconds: u32, callback: Option<unsafe extern "system" fn(*mut c_void, u32, usize, u32)>) -> usize;
        fn KillTimer(hwnd: *mut c_void, id: usize) -> i32;
        fn MessageBoxW(hwnd: *mut c_void, text: *const u16, title: *const u16, flags: u32) -> i32;
    }
    let null = std::ptr::null_mut();
    let notify = |text: &str| {
        let text: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        let title: Vec<u16> = "Selio".encode_utf16().chain(Some(0)).collect();
        unsafe { MessageBoxW(null, text.as_ptr(), title.as_ptr(), 0x10); }
    };
    let launch = |mode: Option<&str>| -> std::io::Result<std::process::Child> {
        let exe = std::env::current_exe()?.with_file_name("selio.exe");
        let mut cmd = Command::new(exe);
        cmd.creation_flags(0x08000000).arg("--foreground"); // CREATE_NO_WINDOW
        if let Some(mode) = mode { cmd.arg(mode); }
        cmd.spawn()
    };
    if std::env::args().nth(1).as_deref() != Some("--hotkey") {
        if launch(None).is_err() { notify("Cannot start Selio."); }
        return;
    }
    // MOD_ALT | MOD_NOREPEAT. A conflict must not disable the other shortcut.
    let mut registered = Vec::new();
    let mut conflicts = Vec::new();
    for (id, key, label, _) in HOTKEYS[..4].iter().copied() {
        if unsafe { RegisterHotKey(null, id, 0x4001, key) } == 0 {
            conflicts.push(label);
        } else {
            registered.push(id);
        }
    }
    for label in conflicts {
        notify(&format!("Cannot register {label}. The shortcut may already be in use."));
    }
    // Alt+O is opt-in. Track the setting throughout the installed listener
    // session; switching back to System default releases the shortcut.
    let (pick_id, pick_key, pick_label, _) = HOTKEYS[4];
    let mut wanted = false;
    let sync_pick = |wanted: &mut bool, registered: &mut Vec<i32>| {
        let enabled = selio::config::clipboard_picker_enabled();
        if enabled == *wanted { return; }
        *wanted = enabled;
        if enabled {
            if unsafe { RegisterHotKey(null, pick_id, 0x4001, pick_key) } == 0 {
                notify(&format!("Cannot register {pick_label}. The shortcut may already be in use. Toggle the clipboard picker off and on to retry."));
            } else { registered.push(pick_id); }
        } else if registered.contains(&pick_id) {
            unsafe { UnregisterHotKey(null, pick_id); }
            registered.retain(|&id| id != pick_id);
        }
    };
    sync_pick(&mut wanted, &mut registered);
    let timer = unsafe { SetTimer(null, 0, 1000, None) };
    if timer == 0 {
        notify("Cannot watch clipboard picker setting. Restart the Selio listener after changing it.");
        if registered.is_empty() { return; }
    }
    let mut msg: Message = unsafe { std::mem::zeroed() };
    let mut picker: Option<std::process::Child> = None;
    while unsafe { GetMessageW(&mut msg, null, 0, 0) } > 0 {
        if msg.message == 0x0113 && msg.wparam == timer { // WM_TIMER
            sync_pick(&mut wanted, &mut registered);
            continue;
        }
        if msg.message != 0x0312 { continue; } // WM_HOTKEY
        let Some((id, _, _, mode)) = HOTKEYS.iter().find(|(id, _, _, _)| *id as usize == msg.wparam) else { continue; };
        if !registered.contains(id) { continue; }
        if *id == pick_id && !selio::config::clipboard_picker_enabled() { continue; }
        if picker.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None))) { continue; }
        match launch(Some(mode)) {
            Ok(child) => picker = Some(child),
            Err(_) => notify(&format!("Cannot start Selio {mode}.")),
        }
    }
    if timer != 0 { unsafe { KillTimer(null, timer); } }
    for id in registered { unsafe { UnregisterHotKey(null, id); } }
}

#[cfg(not(windows))]
fn main() {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hotkeys_have_distinct_ids_and_modes() {
        assert_eq!(HOTKEYS[0], (1, 0x50, "Alt+P", "pass"));
        assert_eq!(HOTKEYS[1], (2, 0x46, "Alt+F", "files"));
        assert_eq!(HOTKEYS[2], (3, 0x41, "Alt+A", "apps"));
        assert_eq!(HOTKEYS[3], (4, 0x44, "Alt+D", "windows"));
        assert_eq!(HOTKEYS[4], (5, 0x4f, "Alt+O", "pick-clipboard"));
        for (i, left) in HOTKEYS.iter().enumerate() {
            for right in &HOTKEYS[i+1..] {
                assert_ne!(left.0, right.0);
                assert_ne!(left.1, right.1);
                assert_ne!(left.3, right.3);
            }
        }
    }
}
