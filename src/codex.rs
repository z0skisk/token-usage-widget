use crate::model::{is_auth_error, sanitize_error, used_to_left, ToolQuota, ToolStatus, WindowQuota};
use crate::time;
use serde_json::Value;
use std::io::{self, BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TIMEOUT: Duration = Duration::from_secs(15);

pub fn fetch() -> ToolQuota {
    let now = time::now_unix();
    let mut child = match Command::new("codex")
        .arg("app-server")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    {
        Ok(c) => c,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return ToolQuota::with_status("codex", ToolStatus::Missing);
        }
        Err(e) => {
            return ToolQuota::error("codex", e.to_string());
        }
    };

    let stdin = match child.stdin.take() {
        Some(s) => s,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return ToolQuota::error("codex", "missing stdin pipe");
        }
    };
    let stdout = match child.stdout.take() {
        Some(s) => s,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return ToolQuota::error("codex", "missing stdout pipe");
        }
    };

    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let res = run_protocol(stdin, stdout);
        let _ = tx.send(res);
    });

    let result = match rx.recv_timeout(TIMEOUT) {
        Ok(Ok(val)) => parse_codex_response(&val, now),
        Ok(Err(status)) => ToolQuota::with_status("codex", status),
        Err(mpsc::RecvTimeoutError::Timeout) => ToolQuota::with_status("codex", ToolStatus::Timeout),
        Err(mpsc::RecvTimeoutError::Disconnected) => ToolQuota::error("codex", "no response"),
    };

    let _ = child.kill();
    let _ = child.wait();
    result
}

fn run_protocol<W: Write, R: std::io::Read>(mut stdin: W, stdout: R) -> Result<Value, ToolStatus> {
    let init = r#"{"id":1,"method":"initialize","params":{"clientInfo":{"name":"quota","version":"1"}}}"#;
    stdin
        .write_all(init.as_bytes())
        .and_then(|_| stdin.write_all(b"\n"))
        .and_then(|_| stdin.flush())
        .map_err(|e| ToolStatus::Error(sanitize_error(&e.to_string())))?;

    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader
            .read_line(&mut line)
            .map_err(|e| ToolStatus::Error(sanitize_error(&e.to_string())))?;
        if n == 0 {
            return Err(ToolStatus::Error("codex closed stream".to_string()));
        }
        let Ok(val) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = val.get("id").and_then(Value::as_u64);
        if id == Some(1) {
            let follow = "{\"method\":\"initialized\"}\n{\"id\":2,\"method\":\"account/rateLimits/read\"}\n";
            stdin
                .write_all(follow.as_bytes())
                .and_then(|_| stdin.flush())
                .map_err(|e| ToolStatus::Error(sanitize_error(&e.to_string())))?;
        } else if id == Some(2) {
            return Ok(val);
        }
    }
}

fn parse_window(w: Option<&Value>) -> Option<(WindowQuota, Option<u64>)> {
    let obj = w?.as_object()?;
    let used = obj.get("usedPercent")?.as_f64()?;
    let resets_at = obj
        .get("resetsAt")
        .and_then(Value::as_i64)
        .filter(|&ts| ts > 0);
    let duration_mins = obj.get("windowDurationMins").and_then(Value::as_u64);
    Some((
        WindowQuota {
            left_pct: used_to_left(used),
            resets_at,
        },
        duration_mins,
    ))
}

pub fn parse_codex_response(val: &Value, now: i64) -> ToolQuota {
    if let Some(msg) = val.pointer("/error/message").and_then(Value::as_str) {
        let status = if is_auth_error(msg) {
            ToolStatus::LoggedOut
        } else {
            ToolStatus::Error(sanitize_error(msg))
        };
        return ToolQuota::with_status("codex", status);
    }

    let limits = val
        .pointer("/result/rateLimits")
        .or_else(|| val.pointer("/result/rateLimitsByLimitId/codex"));
    let Some(limits) = limits else {
        return ToolQuota::error("codex", "missing rateLimits");
    };

    let mut five_hour = None;
    let mut weekly = None;

    for (key, fallback_weekly) in [("primary", false), ("secondary", true)] {
        if let Some((win, mins)) = parse_window(limits.get(key)) {
            let is_weekly = match mins {
                Some(m) => m > 1440,
                None => fallback_weekly,
            };
            if is_weekly {
                weekly = Some(win);
            } else {
                five_hour = Some(win);
            }
        }
    }

    if five_hour.is_none() && weekly.is_none() {
        return ToolQuota::with_status("codex", ToolStatus::NoData);
    }

    ToolQuota {
        name: "codex",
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
    fn parses_real_codex_response() {
        let raw = r#"{"id":2,"result":{"rateLimits":{"primary":{"usedPercent":100,"windowDurationMins":300,"resetsAt":1798444782},"secondary":{"usedPercent":16,"windowDurationMins":10080,"resetsAt":1799031582}}}}"#;
        let val: Value = serde_json::from_str(raw).unwrap();
        let q = parse_codex_response(&val, 1_798_437_877);
        assert_eq!(q.status, ToolStatus::Ok);
        assert_eq!(q.five_hour, Some(WindowQuota { left_pct: 0, resets_at: Some(1_798_444_782) }));
        assert_eq!(q.weekly, Some(WindowQuota { left_pct: 84, resets_at: Some(1_799_031_582) }));
        assert!(q.is_exhausted());
        assert!(!q.is_usable());
    }

    #[test]
    fn handles_null_windows() {
        let raw_no_p = r#"{"id":2,"result":{"rateLimits":{"primary":null,"secondary":{"usedPercent":25,"windowDurationMins":10080,"resetsAt":1799031582}}}}"#;
        let q = parse_codex_response(&serde_json::from_str(raw_no_p).unwrap(), 100);
        assert_eq!(q.status, ToolStatus::Ok);
        assert_eq!(q.five_hour, None);
        assert_eq!(q.weekly.unwrap().left_pct, 75);

        let raw_no_s = r#"{"id":2,"result":{"rateLimits":{"primary":{"usedPercent":10,"windowDurationMins":300,"resetsAt":1798444782},"secondary":null}}}"#;
        let q = parse_codex_response(&serde_json::from_str(raw_no_s).unwrap(), 100);
        assert_eq!(q.status, ToolStatus::Ok);
        assert_eq!(q.five_hour.unwrap().left_pct, 90);
        assert_eq!(q.weekly, None);
    }

    #[test]
    fn maps_auth_and_generic_errors() {
        let auth = r#"{"id":2,"error":{"message":"Not logged in. Please sign in."}}"#;
        let q = parse_codex_response(&serde_json::from_str(auth).unwrap(), 100);
        assert_eq!(q.status, ToolStatus::LoggedOut);

        let err = r#"{"id":2,"error":{"message":"backend unavailable"}}"#;
        let q = parse_codex_response(&serde_json::from_str(err).unwrap(), 100);
        assert_eq!(q.status, ToolStatus::Error("backend unavailable".to_string()));
    }
}
