//! Connected network storage, as exposed by the operating system.
//! Never browse the LAN, prompt for credentials, or connect a new share.
use std::{io, path::PathBuf};

pub fn shares() -> io::Result<Vec<PathBuf>> {
    let mut roots = native_shares()?;
    roots.retain(|p| p.is_absolute() && !crate::files::system_excluded(p));
    roots.sort();
    roots.dedup();
    Ok(roots)
}

#[cfg(target_os = "linux")]
fn native_shares() -> io::Result<Vec<PathBuf>> {
    Ok(cifs_mounts(&std::fs::read("/proc/self/mountinfo")?))
}

// mountinfo represents raw native paths, including literal backslashes and
// non-UTF-8 names. Decode once, not as chained string replacements.
#[cfg(target_os = "linux")]
fn cifs_mounts(info: &[u8]) -> Vec<PathBuf> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let mut roots = Vec::new();
    for line in info.split(|b| *b == b'\n') {
        let fields: Vec<_> = line.split(|b| *b == b' ').collect();
        let Some(separator) = fields.iter().position(|f| *f == b"-") else { continue; };
        if separator < 6 { continue; }
        let Some(kind) = fields.get(separator + 1) else { continue; };
        if *kind != b"cifs" && *kind != b"smb3" { continue; }
        let raw = fields[4];
        let mut path = Vec::new();
        let mut i = 0;
        let mut valid = true;
        while i < raw.len() {
            if raw[i] != b'\\' {
                path.push(raw[i]); i += 1;
            } else {
                let value = match raw.get(i..i+4) {
                    Some(b"\\040") => b' ',
                    Some(b"\\011") => b'\t',
                    Some(b"\\012") => b'\n',
                    Some(b"\\134") => b'\\',
                    _ => { valid = false; break; }
                };
                path.push(value); i += 4;
            }
        }
        if valid && !path.contains(&0) && path.starts_with(b"/") && path != b"/" {
            roots.push(PathBuf::from(OsString::from_vec(path)));
        }
    }
    roots.sort();
    roots.dedup();
    roots
}

#[cfg(windows)]
fn native_shares() -> io::Result<Vec<PathBuf>> {
    use std::{ffi::OsStr, os::windows::ffi::OsStrExt};
    #[link(name = "kernel32")]
    extern "system" { fn GetDriveTypeW(root: *const u16) -> u32; }
    const DRIVE_REMOTE: u32 = 4;
    // Assigned drive letters only, not remembered connections or network
    // discovery. GetDriveTypeW also classifies non-SMB network drives.
    let mut shares = Vec::new();
    for drive in crate::files::logical_drives()? {
        let root: Vec<u16> = OsStr::new(&drive).encode_wide().chain(Some(0)).collect();
        if unsafe { GetDriveTypeW(root.as_ptr()) } == DRIVE_REMOTE {
            shares.push(PathBuf::from(drive));
        }
    }
    Ok(shares)
}

#[cfg(target_os = "macos")]
fn native_shares() -> io::Result<Vec<PathBuf>> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    // Query the cached mount table into our own buffer. MNT_NOWAIT avoids
    // requesting fresh metadata from possibly disconnected servers.
    let flags = libc::MNT_NOWAIT as libc::c_int;
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, flags) };
    if count < 0 { return Err(io::Error::last_os_error()); }
    let capacity = (count as usize).saturating_add(32);
    let bytes_len = capacity.checked_mul(std::mem::size_of::<libc::statfs>())
        .and_then(|n| libc::c_int::try_from(n).ok()).ok_or_else(|| io::Error::other("Mount table too large"))?;
    let mut mounts = Vec::<libc::statfs>::with_capacity(capacity);
    let count = unsafe { libc::getfsstat(mounts.as_mut_ptr(), bytes_len, flags) };
    if count < 0 { return Err(io::Error::last_os_error()); }
    if count as usize >= capacity { return Err(io::Error::other("Mount table changed; retry")); }
    // getfsstat initialized exactly this many statfs records.
    unsafe { mounts.set_len(count as usize); }
    let bytes = |s: &[libc::c_char]| s.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect::<Vec<_>>();
    let mut roots = Vec::new();
    for mount in &mounts {
        if bytes(&mount.f_fstypename) == b"smbfs" {
            roots.push(PathBuf::from(OsString::from_vec(bytes(&mount.f_mntonname))));
        }
    }
    Ok(roots)
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn native_shares() -> io::Result<Vec<PathBuf>> {
    Err(io::Error::other("Network storage discovery unavailable on this system"))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    #[test]
    fn mount_table_filters_and_preserves_native_paths() {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};
        let info = b"10 1 0:40 / /mnt/wymiana rw - cifs //server/share rw\n\
                     11 1 0:41 / /mnt/space\\040name rw - smb3 //server/share rw\n\
                     12 1 0:42 / /mnt/backslash\\134040 rw - cifs //server/share rw\n\
                     13 1 0:43 / /mnt/\xff rw - cifs //server/share rw\n\
                     14 1 0:44 / /mnt/nfs rw - nfs server:/share rw\n\
                     15 1 0:45 / /mnt/auto rw - autofs systemd rw\n\
                     16 1 0:46 / /mnt/wymiana rw - cifs //server/share rw\n\
                     17 1 0:47 / /mnt/bad\\000 rw - cifs //server/share rw\n";
        let paths = cifs_mounts(info);
        assert_eq!(paths.len(), 4);
        assert!(paths.contains(&PathBuf::from("/mnt/wymiana")));
        assert!(paths.contains(&PathBuf::from("/mnt/space name")));
        assert!(paths.contains(&PathBuf::from("/mnt/backslash\\040")));
        assert!(paths.contains(&PathBuf::from(OsString::from_vec(b"/mnt/\xff".to_vec()))));
    }
}
