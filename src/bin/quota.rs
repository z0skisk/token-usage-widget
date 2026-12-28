use quota_widget::model::{ToolQuota, ToolStatus, WindowQuota};
use quota_widget::{agy, claude, codex, fetch_all, store, time};
use serde_json::{json, Value};
use std::io::{self, Read, Write};
use std::time::Duration;

fn format_window(label: &str, w: WindowQuota, now: i64) -> String {
    match w.resets_at {
        Some(ts) => format!("{label} {}% ({})", w.left_pct, time::format_cli_reset(ts, now)),
        None => format!("{label} {}%", w.left_pct),
    }
}

fn format_tool_line(q: &ToolQuota, now: i64) -> String {
    let label = match q.name {
        "codex" => "codex",
        "agy" => "agy",
        "claude" => "claude",
        other => other,
    };

    match &q.status {
        ToolStatus::Ok => {
            let mut parts = vec![format!("{label} left:")];
            if let Some(w) = q.five_hour {
                parts.push(format_window("5h", w, now));
            }
            if let Some(w) = q.weekly {
                parts.push(format_window("7d", w, now));
            }
            if q.name == "claude" {
                if let Some(saved_at) = q.updated_at {
                    parts.push(format!("[{} ago]", time::format_cli_age(saved_at, now)));
                }
            }
            parts.join(" ")
        }
        ToolStatus::NoData => format!("{label}: no data"),
        ToolStatus::Missing => format!("{label}: missing"),
        ToolStatus::LoggedOut => format!("{label}: logged out"),
        ToolStatus::Timeout => format!("{label}: timeout"),
        ToolStatus::Error(msg) => format!("{label}: error ({msg})"),
    }
}

fn window_json(w: Option<WindowQuota>) -> Value {
    match w {
        Some(w) => json!({ "left_pct": w.left_pct, "resets_at": w.resets_at }),
        None => Value::Null,
    }
}

fn tool_json(q: &ToolQuota) -> Value {
    let error = match &q.status {
        ToolStatus::Error(msg) => Value::String(msg.clone()),
        _ => Value::Null,
    };
    json!({
        "status": q.status.code(),
        "usable": q.is_usable(),
        "five_hour": window_json(q.five_hour),
        "weekly": window_json(q.weekly),
        "updated_at": q.updated_at,
        "error": error,
    })
}

fn run_statusline() -> i32 {
    let mut input = String::new();
    let _ = io::stdin().read_to_string(&mut input);
    let now = time::now_unix();
    let line = claude::handle_statusline(&input, &store::claude_cache_path(), now);
    println!("{line}");
    let _ = io::stdout().flush();
    0
}

fn run_wait(target: &str) -> i32 {
    let fetch_one: fn() -> ToolQuota = match target {
        "codex" => codex::fetch,
        "agy" => agy::fetch,
        _ => {
            eprintln!("usage: quota --wait codex|agy");
            return 2;
        }
    };

    loop {
        let q = fetch_one();
        let now = time::now_unix();
        println!("{}", format_tool_line(&q, now));
        let _ = io::stdout().flush();

        if q.is_usable() {
            return 0;
        }
        match q.status {
            ToolStatus::Missing | ToolStatus::LoggedOut => return 1,
            ToolStatus::Ok => {
                let wait_secs = q
                    .exhausted_reset_max()
                    .map(|end| (end - now + 30).max(60))
                    .unwrap_or(60);
                std::thread::sleep(Duration::from_secs(wait_secs as u64));
            }
            ToolStatus::Timeout | ToolStatus::NoData | ToolStatus::Error(_) => {
                std::thread::sleep(Duration::from_secs(60));
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        None => {
            let snap = fetch_all();
            let now = snap.fetched_at;
            println!("{}", format_tool_line(&snap.codex, now));
            println!("{}", format_tool_line(&snap.agy, now));
            println!("{}", format_tool_line(&snap.claude, now));
            let _ = io::stdout().flush();
            if snap.codex.is_usable() { 0 } else { 1 }
        }
        Some("--json") => {
            let snap = fetch_all();
            let out = json!({
                "fetched_at": snap.fetched_at,
                "codex_usable": snap.codex.is_usable(),
                "codex": tool_json(&snap.codex),
                "agy": tool_json(&snap.agy),
                "claude": tool_json(&snap.claude),
            });
            println!("{out}");
            let _ = io::stdout().flush();
            if snap.codex.is_usable() { 0 } else { 1 }
        }
        Some("--wait") => {
            let Some(target) = args.get(1) else {
                eprintln!("usage: quota --wait codex|agy");
                std::process::exit(2);
            };
            run_wait(target)
        }
        Some("statusline") => run_statusline(),
        Some("--help") | Some("-h") => {
            println!("quota              show codex, agy, claude quota left");
            println!("quota --json       one-line compact json");
            println!("quota --wait NAME  wait until codex|agy is usable");
            println!("quota statusline   save Claude status line JSON from stdin");
            0
        }
        Some(other) => {
            eprintln!("unknown option: {other}");
            2
        }
    };
    std::process::exit(code);
}
