//! Windows-only clipboard bridge. No foreign window inspection, injection,
//! synthetic input, or replacement of system dialogs.
use std::{ffi::c_void, io, path::PathBuf};
use winit::{raw_window_handle::{HasWindowHandle, RawWindowHandle}, window::Window};

const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const GMEM_MOVEABLE: u32 = 0x0002;

#[link(name = "user32")]
extern "system" {
    fn OpenClipboard(hwnd: *mut c_void) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(format: u32, memory: *mut c_void) -> *mut c_void;
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
    fn GlobalLock(memory: *mut c_void) -> *mut c_void;
    fn GlobalUnlock(memory: *mut c_void) -> i32;
    fn GlobalFree(memory: *mut c_void) -> *mut c_void;
}

// Both formats describe the same absolute paths; no file content is read.
// CF_HDROP uses a DROPFILES header followed by double-NUL UTF-16 paths.
// The text fallback uses quoted paths, understood by the File name field
// of standard Windows Open dialogs when multi-selection is supported.
fn payload(paths: &[PathBuf]) -> io::Result<(Vec<u8>, Vec<u8>)> {
    if paths.is_empty() { return Err(io::Error::other("No files selected")); }
    let mut drop = Vec::new();
    for field in [20u32, 0, 0, 0, 1] { drop.extend_from_slice(&field.to_le_bytes()); }
    let mut text = String::new();
    for path in paths {
        let path_text = path.to_str().filter(|s| !s.contains(['\0', '"']))
            .filter(|_| path.is_absolute())
            .ok_or_else(|| io::Error::other("Invalid Windows file path"))?;
        if !text.is_empty() { text.push(' '); }
        text.push('"'); text.push_str(path_text); text.push('"');
        for word in path_text.encode_utf16().chain(Some(0)) { drop.extend_from_slice(&word.to_le_bytes()); }
    }
    drop.extend_from_slice(&0u16.to_le_bytes());
    let text = text.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect();
    Ok((drop, text))
}

struct Memory(*mut c_void);
impl Drop for Memory {
    fn drop(&mut self) {
        if !self.0.is_null() { unsafe { GlobalFree(self.0); } }
    }
}
impl Memory {
    fn new(bytes: &[u8]) -> io::Result<Self> {
        let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) };
        if handle.is_null() { return Err(io::Error::last_os_error()); }
        let memory = Self(handle);
        let out = unsafe { GlobalLock(handle) };
        if out.is_null() { return Err(io::Error::last_os_error()); }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out.cast::<u8>(), bytes.len());
            GlobalUnlock(handle);
        }
        Ok(memory)
    }
    fn publish(&mut self, format: u32) -> io::Result<()> {
        if unsafe { SetClipboardData(format, self.0) }.is_null() {
            return Err(io::Error::last_os_error());
        }
        // The system owns the handle after a successful SetClipboardData.
        self.0 = std::ptr::null_mut();
        Ok(())
    }
}

struct Clipboard;
impl Drop for Clipboard {
    fn drop(&mut self) { unsafe { CloseClipboard(); } }
}
impl Clipboard {
    fn open(hwnd: *mut c_void) -> io::Result<Self> {
        for _ in 0..10 {
            if unsafe { OpenClipboard(hwnd) } != 0 { return Ok(Self); }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        Err(io::Error::other("Clipboard is busy; try again"))
    }
}

pub(super) fn copy(window: &Window, paths: &[PathBuf]) -> io::Result<()> {
    // Use our own live window as clipboard owner on the GUI thread:
    // OpenClipboard(NULL) followed by EmptyClipboard is not sufficient.
    let handle = window.window_handle().map_err(io::Error::other)?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Err(io::Error::other("Windows clipboard owner unavailable"));
    };
    let (drop_bytes, text_bytes) = payload(paths)?;
    let copy_effect_name: Vec<u16> = "Preferred DropEffect".encode_utf16().chain(Some(0)).collect();
    let effect_format = unsafe { RegisterClipboardFormatW(copy_effect_name.as_ptr()) };
    if effect_format == 0 { return Err(io::Error::last_os_error()); }
    // Allocate all formats before replacing the previous clipboard. Explicitly
    // prefer COPY, never MOVE or cut, when Explorer consumes the file list.
    let mut files = Memory::new(&drop_bytes)?;
    let mut text = Memory::new(&text_bytes)?;
    let mut effect = Memory::new(&1u32.to_le_bytes())?;
    let _clipboard = Clipboard::open(handle.hwnd.get() as *mut c_void)?;
    if unsafe { EmptyClipboard() } == 0 { return Err(io::Error::last_os_error()); }
    effect.publish(effect_format)?;
    files.publish(CF_HDROP)?;
    text.publish(CF_UNICODETEXT)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn words(bytes: &[u8]) -> Vec<u16> {
        bytes.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect()
    }
    #[test]
    fn native_file_list_and_quoted_text_are_exact() {
        let paths = [PathBuf::from(r"C:\Users\BH\some file.txt"), PathBuf::from(r"W:\zażółć.pdf")];
        let (drop, text) = payload(&paths).unwrap();
        assert_eq!(&drop[..20], &[20,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1,0,0,0]);
        let expected = paths.iter().flat_map(|p| p.to_str().unwrap().encode_utf16().chain(Some(0))).chain(Some(0)).collect::<Vec<_>>();
        assert_eq!(words(&drop[20..]), expected);
        assert_eq!(words(&text), r#""C:\Users\BH\some file.txt" "W:\zażółć.pdf""#.encode_utf16().chain(Some(0)).collect::<Vec<_>>());
        assert!(payload(&[]).is_err());
        assert!(payload(&[PathBuf::from("relative.txt")]).is_err());
    }
}
