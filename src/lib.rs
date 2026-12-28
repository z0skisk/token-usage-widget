pub mod agy;
pub mod claude;
pub mod codex;
pub mod model;
pub mod store;
pub mod time;

use model::{QuotaSnapshot, ToolQuota, ToolStatus};

pub fn fetch_selected(show_codex: bool, show_agy: bool, show_claude: bool) -> QuotaSnapshot {
    let (codex, agy, claude) = std::thread::scope(|s| {
        let codex_handle = show_codex.then(|| s.spawn(codex::fetch));
        let agy_handle = show_agy.then(|| s.spawn(agy::fetch));
        let claude_data = if show_claude {
            claude::load_default()
        } else {
            ToolQuota::with_status("claude", ToolStatus::NoData)
        };
        let codex_data = match codex_handle {
            Some(h) => h
                .join()
                .unwrap_or_else(|_| ToolQuota::error("codex", "worker panicked")),
            None => ToolQuota::with_status("codex", ToolStatus::NoData),
        };
        let agy_data = match agy_handle {
            Some(h) => h
                .join()
                .unwrap_or_else(|_| ToolQuota::error("agy", "worker panicked")),
            None => ToolQuota::with_status("agy", ToolStatus::NoData),
        };
        (codex_data, agy_data, claude_data)
    });

    QuotaSnapshot {
        codex,
        agy,
        claude,
        fetched_at: time::now_unix(),
    }
}

pub fn fetch_all() -> QuotaSnapshot {
    fetch_selected(true, true, true)
}
