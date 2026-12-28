use crate::model::{used_to_left, ToolQuota, ToolStatus, WindowQuota};
use crate::store;
use crate::time;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

fn parse_statusline_window(w: Option<&Value>) -> Option<WindowQuota> {
    let obj = w?.as_object()?;
    let used = obj.get("used_percentage")?.as_f64()?;
    let resets_at = obj
        .get("resets_at")
        .and_then(Value::as_i64)
        .filter(|&ts| ts > 0);
    Some(WindowQuota {
        left_pct: used_to_left(used),
        resets_at,
    })
}

pub fn parse_statusline_json(input: &str) -> Option<(Option<WindowQuota>, Option<WindowQuota>)> {
    let val: Value = serde_json::from_str(input).ok()?;
    let fh = parse_statusline_window(val.pointer("/rate_limits/five_hour"));
    let wk = parse_statusline_window(val.pointer("/rate_limits/seven_day"));
    if fh.is_none() && wk.is_none() {
        return None;
    }
    Some((fh, wk))
}

fn format_window_short(label: &str, w: WindowQuota, now: i64) -> String {
    match w.resets_at {
        Some(ts) => format!("{label} {}% ({})", w.left_pct, time::format_cli_reset(ts, now)),
        None => format!("{label} {}%", w.left_pct),
    }
}

fn format_statusline_summary(
    fh: Option<WindowQuota>,
    wk: Option<WindowQuota>,
    now: i64,
    age_from: Option<i64>,
) -> String {
    let mut parts = vec!["Claude".to_string()];
    if let Some(w) = fh {
        parts.push(format_window_short("5h", w, now));
    }
    if let Some(w) = wk {
        parts.push(format_window_short("7d", w, now));
    }
    if let Some(saved_at) = age_from {
        parts.push(format!("[{} ago]", time::format_cli_age(saved_at, now)));
    }
    parts.join(" ")
}

fn window_to_json(w: Option<WindowQuota>) -> Value {
    match w {
        Some(w) => json!({ "left_pct": w.left_pct, "resets_at": w.resets_at }),
        None => Value::Null,
    }
}

fn window_from_cache(v: Option<&Value>) -> Option<WindowQuota> {
    let obj = v?.as_object()?;
    let left_pct = obj.get("left_pct")?.as_u64()?.min(100) as u8;
    let resets_at = obj
        .get("resets_at")
        .and_then(Value::as_i64)
        .filter(|&ts| ts > 0);
    Some(WindowQuota { left_pct, resets_at })
}

pub fn handle_statusline(input: &str, cache_path: &Path, now: i64) -> String {
    if let Some((fh, wk)) = parse_statusline_json(input) {
        let payload = json!({
            "saved_at": now,
            "five_hour": window_to_json(fh),
            "seven_day": window_to_json(wk),
        });
        let _ = store::atomic_write(cache_path, payload.to_string().as_bytes());
        return format_statusline_summary(fh, wk, now, None);
    }

    let cached = load_from_path(cache_path);
    if cached.status == ToolStatus::Ok {
        format_statusline_summary(cached.five_hour, cached.weekly, now, cached.updated_at)
    } else {
        "Claude: no limit data".to_string()
    }
}

pub fn load_from_path(path: &Path) -> ToolQuota {
    let Ok(text) = fs::read_to_string(path) else {
        return ToolQuota::with_status("claude", ToolStatus::NoData);
    };
    let Ok(val) = serde_json::from_str::<Value>(&text) else {
        return ToolQuota::error("claude", "invalid cache");
    };
    let saved_at = val.get("saved_at").and_then(Value::as_i64);
    let fh = window_from_cache(val.get("five_hour"));
    let wk = window_from_cache(val.get("seven_day"));
    if fh.is_none() && wk.is_none() {
        return ToolQuota::with_status("claude", ToolStatus::NoData);
    }
    ToolQuota {
        name: "claude",
        status: ToolStatus::Ok,
        five_hour: fh,
        weekly: wk,
        updated_at: saved_at,
    }
}

pub fn load_default() -> ToolQuota {
    let mut q = load_from_path(&store::claude_cache_path());
    let now = time::now_unix();
    let live = |w: &WindowQuota| w.resets_at.is_none_or(|t| t > now);
    q.five_hour = q.five_hour.filter(live);
    q.weekly = q.weekly.filter(live);
    if q.status == ToolStatus::Ok && q.five_hour.is_none() && q.weekly.is_none() {
        q.status = ToolStatus::NoData;
    }
    q
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_cache_path(tag: &str) -> PathBuf {
        let pid = std::process::id();
        std::env::temp_dir().join(format!("quota_widget_test_{pid}_{tag}.json"))
    }

    #[test]
    fn saves_and_loads_valid_statusline() {
        let path = temp_cache_path("valid");
        let _ = fs::remove_file(&path);

        let input = r#"{"rate_limits":{"five_hour":{"used_percentage":18.4,"resets_at":1798444782},"seven_day":{"used_percentage":35,"resets_at":1799031582}}}"#;
        let line = handle_statusline(input, &path, 1_798_437_877);
        assert!(line.starts_with("Claude 5h 82%"));
        assert!(line.contains("7d 65%"));

        let loaded = load_from_path(&path);
        assert_eq!(loaded.status, ToolStatus::Ok);
        assert_eq!(loaded.updated_at, Some(1_798_437_877));
        assert_eq!(loaded.five_hour.unwrap().left_pct, 82);
        assert_eq!(loaded.weekly.unwrap().left_pct, 65);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn missing_rate_limits_does_not_overwrite_cache() {
        let path = temp_cache_path("preserve");
        let _ = fs::remove_file(&path);

        let first = r#"{"rate_limits":{"five_hour":{"used_percentage":20,"resets_at":1798444782}}}"#;
        let _ = handle_statusline(first, &path, 1_000);

        let empty = r#"{"model":{"display_name":"Sonnet"}}"#;
        let line = handle_statusline(empty, &path, 1_600);
        assert!(line.contains("5h 80%"));
        assert!(line.contains("10m ago"));

        let loaded = load_from_path(&path);
        assert_eq!(loaded.updated_at, Some(1_000));
        assert_eq!(loaded.five_hour.unwrap().left_pct, 80);
        assert_eq!(loaded.weekly, None);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn missing_file_returns_no_data() {
        let path = temp_cache_path("missing");
        let _ = fs::remove_file(&path);
        assert_eq!(load_from_path(&path).status, ToolStatus::NoData);
        assert_eq!(handle_statusline("{}", &path, 100), "Claude: no limit data");
    }
}
