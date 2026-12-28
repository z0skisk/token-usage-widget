use crate::model::{is_auth_error, sanitize_error, ToolQuota, ToolStatus, WindowQuota};
use crate::time;
use std::io::{self, Read};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TIMEOUT: Duration = Duration::from_secs(15);

pub fn fetch() -> ToolQuota {
    let now = time::now_unix();
    let mut child = match Command::new("agy")
        .arg("usage")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    {
        Ok(c) => c,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return ToolQuota::with_status("agy", ToolStatus::Missing);
        }
        Err(e) => {
            return ToolQuota::error("agy", e.to_string());
        }
    };

    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();

    let (tx, rx) = mpsc::channel();
    let err_handle = std::thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut s) = stderr.take() {
            let _ = s.read_to_string(&mut buf);
        }
        buf
    });
    std::thread::spawn(move || {
        let mut out = String::new();
        if let Some(mut s) = stdout.take() {
            let _ = s.read_to_string(&mut out);
        }
        let err = err_handle.join().unwrap_or_default();
        let _ = tx.send((out, err));
    });

    let (stdout_text, stderr_text) = match rx.recv_timeout(TIMEOUT) {
        Ok(pair) => pair,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            let _ = child.kill();
            let _ = child.wait();
            return ToolQuota::with_status("agy", ToolStatus::Timeout);
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            let _ = child.kill();
            let _ = child.wait();
            return ToolQuota::error("agy", "no output");
        }
    };

    let status = child.wait();
    match status {
        Ok(exit) if exit.success() => parse_agy_usage(&stdout_text, now),
        Ok(_) => {
            let msg = if stderr_text.trim().is_empty() {
                stdout_text.trim()
            } else {
                stderr_text.trim()
            };
            if is_auth_error(msg) {
                ToolQuota::with_status("agy", ToolStatus::LoggedOut)
            } else {
                ToolQuota::error("agy", msg)
            }
        }
        Err(e) => ToolQuota::error("agy", e.to_string()),
    }
}

pub fn parse_agy_usage(stdout: &str, now: i64) -> ToolQuota {
    let mut five_hour = None;
    let mut weekly = None;

    for line in stdout.lines() {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 3 {
            continue;
        }
        if cols[0].trim() != "Gemini Models" {
            continue;
        }
        let label = cols[1].trim().to_ascii_lowercase();
        let pct_str = cols[2].trim().trim_end_matches('%').trim();
        let Ok(pct_f) = pct_str.parse::<f64>() else {
            continue;
        };
        if !pct_f.is_finite() {
            continue;
        }
        let left_pct = pct_f.round().clamp(0.0, 100.0) as u8;
        let resets_at = cols
            .get(3)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .and_then(time::parse_iso8601_utc);

        let win = WindowQuota { left_pct, resets_at };
        if label.contains("five hour") {
            five_hour = Some(win);
        } else if label.contains("weekly") {
            weekly = Some(win);
        }
    }

    if five_hour.is_none() && weekly.is_none() {
        if is_auth_error(stdout) {
            return ToolQuota::with_status("agy", ToolStatus::LoggedOut);
        }
        let msg = if stdout.trim().is_empty() {
            "no Gemini data"
        } else {
            "missing Gemini Models"
        };
        return ToolQuota::with_status("agy", ToolStatus::Error(sanitize_error(msg)));
    }

    ToolQuota {
        name: "agy",
        status: ToolStatus::Ok,
        five_hour,
        weekly,
        updated_at: Some(now),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_agy_usage_output() {
        let sample = "\
Gemini Models\tWeekly Limit Remaining\t59%\t2027-01-03T02:11:50Z
Gemini Models\tFive Hour Limit Remaining\t76%\t2026-12-28T07:59:39Z
Claude and GPT models\tWeekly Limit Remaining\t100%\t
Claude and GPT models\tFive Hour Limit Remaining\t100%\t
";
        let q = parse_agy_usage(sample, 1_798_437_877);
        assert_eq!(q.status, ToolStatus::Ok);
        assert_eq!(
            q.five_hour,
            Some(WindowQuota {
                left_pct: 76,
                resets_at: Some(1_798_444_779)
            })
        );
        assert_eq!(
            q.weekly,
            Some(WindowQuota {
                left_pct: 59,
                resets_at: Some(1_798_942_310)
            })
        );
    }

    #[test]
    fn handles_empty_reset_and_missing_group() {
        let no_reset = "Gemini Models\tFive Hour Limit Remaining\t88%\t\n";
        let q = parse_agy_usage(no_reset, 100);
        assert_eq!(q.status, ToolStatus::Ok);
        assert_eq!(q.five_hour, Some(WindowQuota { left_pct: 88, resets_at: None }));
        assert_eq!(q.weekly, None);

        let other_only = "Claude and GPT models\tWeekly Limit Remaining\t100%\t\n";
        let q = parse_agy_usage(other_only, 100);
        assert!(matches!(q.status, ToolStatus::Error(_)));

        let auth = "Please sign in with agy login";
        let q = parse_agy_usage(auth, 100);
        assert_eq!(q.status, ToolStatus::LoggedOut);
    }
}
