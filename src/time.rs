use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

const WINDOWS_TICK: i64 = 10_000_000;
const SEC_TO_UNIX_EPOCH: i64 = 11_644_473_600;

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Howard Hinnant's civil-from-date conversion to days since 1970-01-01.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// Parses `YYYY-MM-DDTHH:MM:SSZ` (with optional fractional seconds) into UTC unix seconds.
pub fn parse_iso8601_utc(s: &str) -> Option<i64> {
    let s = s.trim();
    let core = s.strip_suffix('Z')?;
    let (date, time) = core.split_once('T')?;
    let mut d_it = date.split('-');
    let year: i64 = d_it.next()?.parse().ok()?;
    let month: u32 = d_it.next()?.parse().ok()?;
    let day: u32 = d_it.next()?.parse().ok()?;
    if d_it.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let time_no_frac = time.split('.').next()?;
    let mut t_it = time_no_frac.split(':');
    let hour: i64 = t_it.next()?.parse().ok()?;
    let min: i64 = t_it.next()?.parse().ok()?;
    let sec: i64 = t_it.next()?.parse().ok()?;
    if t_it.next().is_some() || !(0..=23).contains(&hour) || !(0..=59).contains(&min) || !(0..=60).contains(&sec) {
        return None;
    }

    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3_600 + min * 60 + sec)
}

/// Returns local `(year, month, day, hour, minute)` for a unix timestamp.
pub fn unix_to_local_parts(unix: i64) -> Option<(u16, u16, u16, u16, u16)> {
    let ticks = unix.checked_add(SEC_TO_UNIX_EPOCH)?.checked_mul(WINDOWS_TICK)?;
    if ticks < 0 {
        return None;
    }
    let ft = FILETIME {
        dwLowDateTime: (ticks as u64 & 0xFFFF_FFFF) as u32,
        dwHighDateTime: ((ticks as u64) >> 32) as u32,
    };
    let mut utc = SYSTEMTIME {
        wYear: 0,
        wMonth: 0,
        wDayOfWeek: 0,
        wDay: 0,
        wHour: 0,
        wMinute: 0,
        wSecond: 0,
        wMilliseconds: 0,
    };
    let mut local = utc;
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc) == 0 {
            return None;
        }
        if SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0 {
            return None;
        }
    }
    Some((local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute))
}

pub fn format_hhmm(unix: i64) -> String {
    match unix_to_local_parts(unix) {
        Some((_, _, _, h, m)) => format!("{h:02}:{m:02}"),
        None => "--:--".to_string(),
    }
}

pub fn format_cli_reset(resets_at: i64, now: i64) -> String {
    let Some((ry, rm, rd, rh, rmin)) = unix_to_local_parts(resets_at) else {
        return "?".to_string();
    };
    if let Some((ny, nm, nd, _, _)) = unix_to_local_parts(now) {
        if (ry, rm, rd) == (ny, nm, nd) {
            return format!("{rh:02}:{rmin:02}");
        }
    }
    format!("{rd:02}/{rm:02} {rh:02}:{rmin:02}")
}

pub fn format_cli_age(saved_at: i64, now: i64) -> String {
    let diff = (now - saved_at).max(0);
    if diff < 60 {
        "<1m".to_string()
    } else if diff < 3_600 {
        format!("{}m", diff / 60)
    } else if diff < 86_400 {
        format!("{}h", diff / 3_600)
    } else {
        format!("{}d", diff / 86_400)
    }
}

pub fn format_en_remaining(resets_at: i64, now: i64) -> String {
    let diff = resets_at - now;
    if diff <= 0 {
        return "0m".to_string();
    }
    if diff < 3_600 {
        let m = (diff + 59) / 60;
        format!("{m}m")
    } else if diff < 86_400 {
        let h = diff / 3_600;
        let m = (diff % 3_600) / 60;
        if m == 0 {
            format!("{h}h")
        } else {
            format!("{h}h {m}m")
        }
    } else {
        let d = diff / 86_400;
        let h = (diff % 86_400) / 3_600;
        if h == 0 {
            format!("{d}d")
        } else {
            format!("{d}d {h}h")
        }
    }
}

pub fn format_en_age(saved_at: i64, now: i64) -> String {
    let diff = (now - saved_at).max(0);
    if diff < 60 {
        "just now".to_string()
    } else if diff < 3_600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86_400 {
        format!("{}h ago", diff / 3_600)
    } else {
        format!("{}d ago", diff / 86_400)
    }
}

pub fn format_vi_remaining(resets_at: i64, now: i64) -> String {
    let diff = resets_at - now;
    if diff <= 0 {
        return "0p".to_string();
    }
    if diff < 3_600 {
        let m = (diff + 59) / 60;
        format!("{m}p")
    } else if diff < 86_400 {
        let h = diff / 3_600;
        let m = (diff % 3_600) / 60;
        if m == 0 {
            format!("{h}g")
        } else {
            format!("{h}g {m}p")
        }
    } else {
        let d = diff / 86_400;
        let h = (diff % 86_400) / 3_600;
        if h == 0 {
            format!("{d}n")
        } else {
            format!("{d}n {h}g")
        }
    }
}

pub fn format_vi_age(saved_at: i64, now: i64) -> String {
    let diff = (now - saved_at).max(0);
    if diff < 60 {
        "vừa xong".to_string()
    } else if diff < 3_600 {
        format!("{}p trước", diff / 60)
    } else if diff < 86_400 {
        format!("{}g trước", diff / 3_600)
    } else {
        format!("{}n trước", diff / 86_400)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_iso8601_utc() {
        assert_eq!(parse_iso8601_utc("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso8601_utc("2026-12-28T07:59:39Z"), Some(1_798_444_779));
        assert_eq!(parse_iso8601_utc("2027-01-03T02:11:50.123Z"), Some(1_798_942_310));
        assert_eq!(parse_iso8601_utc(""), None);
        assert_eq!(parse_iso8601_utc("not-a-date"), None);
    }

    #[test]
    fn formats_cli_age() {
        assert_eq!(format_cli_age(100, 130), "<1m");
        assert_eq!(format_cli_age(100, 100 + 5 * 60), "5m");
        assert_eq!(format_cli_age(100, 100 + 3 * 3600), "3h");
        assert_eq!(format_cli_age(100, 100 + 2 * 86400), "2d");
    }

    #[test]
    fn formats_vi_remaining_and_age() {
        assert_eq!(format_vi_remaining(100, 120), "0p");
        assert_eq!(format_vi_remaining(100 + 61, 100), "2p");
        assert_eq!(format_vi_remaining(100 + 7200, 100), "2g");
        assert_eq!(format_vi_remaining(100 + 7200 + 900, 100), "2g 15p");
        assert_eq!(format_vi_remaining(100 + 86400, 100), "1n");
        assert_eq!(format_vi_remaining(100 + 86400 * 5 + 3600 * 13, 100), "5n 13g");

        assert_eq!(format_vi_age(100, 110), "vừa xong");
        assert_eq!(format_vi_age(100, 100 + 720), "12p trước");
        assert_eq!(format_vi_age(100, 100 + 7200), "2g trước");
        assert_eq!(format_vi_age(100, 100 + 172800), "2n trước");
    }

    #[test]
    fn formats_en_remaining_and_age() {
        assert_eq!(format_en_remaining(100, 120), "0m");
        assert_eq!(format_en_remaining(100 + 61, 100), "2m");
        assert_eq!(format_en_remaining(100 + 7200, 100), "2h");
        assert_eq!(format_en_remaining(100 + 7200 + 900, 100), "2h 15m");
        assert_eq!(format_en_remaining(100 + 86400, 100), "1d");
        assert_eq!(format_en_remaining(100 + 86400 * 5 + 3600 * 13, 100), "5d 13h");

        assert_eq!(format_en_age(100, 110), "just now");
        assert_eq!(format_en_age(100, 100 + 720), "12m ago");
        assert_eq!(format_en_age(100, 100 + 7200), "2h ago");
        assert_eq!(format_en_age(100, 100 + 172800), "2d ago");
    }
}
