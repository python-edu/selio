//! Format the cached scan timestamp in local time, without new dependencies.
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn label(date: Option<selio::file_search::DownloadDate>) -> String {
    let Some(date) = date else { return "—".into(); };
    let Some((year, month, day, hour, minute, _)) = local_parts(date.time) else { return "—".into(); };
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}{}", if date.created { "*" } else { "" })
}

pub(super) fn timestamp_seconds(time: SystemTime) -> String {
    let Some((year,month,day,hour,minute,second))=local_parts(time) else {return "—".into();};
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

type Parts = (i32, i32, i32, i32, i32, i32);

#[cfg(unix)]
fn local_parts(time: SystemTime) -> Option<Parts> {
    let seconds = match time.duration_since(UNIX_EPOCH) {
        Ok(d) => i128::from(d.as_secs()),
        Err(e) => -i128::from(e.duration().as_secs()) - (if e.duration().subsec_nanos() != 0 { 1 } else { 0 }),
    };
    let stamp: libc::time_t = seconds.try_into().ok()?;
    let mut out = std::mem::MaybeUninit::<libc::tm>::uninit();
    // localtime_r writes the supplied tm and returns null for an invalid time.
    let tm = unsafe {
        if libc::localtime_r(&stamp, out.as_mut_ptr()).is_null() { return None; }
        out.assume_init()
    };
    Some((tm.tm_year.checked_add(1900)?, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec))
}

#[cfg(windows)]
fn local_parts(time: SystemTime) -> Option<Parts> {
    #[repr(C)]
    struct FileTime { low: u32, high: u32 }
    #[repr(C)]
    #[derive(Default)]
    struct DateTime {
        year: u16, month: u16, weekday: u16, day: u16,
        hour: u16, minute: u16, second: u16, millis: u16,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn FileTimeToSystemTime(file: *const FileTime, utc: *mut DateTime) -> i32;
        fn SystemTimeToTzSpecificLocalTimeEx(zone: *const std::ffi::c_void, utc: *const DateTime, local: *mut DateTime) -> i32;
    }
    // Windows FILETIME counts 100ns intervals since 1601-01-01 UTC.
    let ticks = match time.duration_since(UNIX_EPOCH) {
        Ok(d) => i128::try_from(d.as_nanos() / 100).ok()?,
        Err(e) => -i128::try_from(e.duration().as_nanos().div_ceil(100)).ok()?,
    } + 116_444_736_000_000_000;
    let ticks: u64 = ticks.try_into().ok()?;
    let file = FileTime { low: ticks as u32, high: (ticks >> 32) as u32 };
    let mut utc = DateTime::default();
    let mut local = DateTime::default();
    // Pass null for the system's active dynamic time zone; UTC conversion
    // and DST rules are handled by Windows.
    unsafe {
        if FileTimeToSystemTime(&file, &mut utc) == 0 ||
            SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(), &utc, &mut local) == 0 { return None; }
    }
    Some((local.year.into(), local.month.into(), local.day.into(), local.hour.into(), local.minute.into(), local.second.into()))
}

#[cfg(not(any(unix, windows)))]
fn local_parts(_: SystemTime) -> Option<Parts> { None }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn date_label_marks_fallback_and_unknown() {
        let time = UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let date = selio::file_search::DownloadDate { time, created: false };
        let text = label(Some(date));
        assert_eq!(text.len(), 16);
        assert_eq!(timestamp_seconds(time).len(),19);
        assert!(timestamp_seconds(time).starts_with(&text));
        assert_eq!(&text[4..5], "-");
        assert_eq!(&text[7..8], "-");
        assert_eq!(&text[10..11], " ");
        assert_eq!(&text[13..14], ":");
        assert_eq!(label(Some(selio::file_search::DownloadDate { created: true, ..date })), format!("{text}*"));
        assert_eq!(label(None), "—");
    }
}
