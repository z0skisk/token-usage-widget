#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowQuota {
    /// Remaining quota percentage in 0..=100.
    pub left_pct: u8,
    /// Unix timestamp in seconds when the window resets.
    pub resets_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolStatus {
    Ok,
    NoData,
    Missing,
    LoggedOut,
    Timeout,
    Error(String),
}

impl ToolStatus {
    pub fn code(&self) -> &'static str {
        match self {
            ToolStatus::Ok => "ok",
            ToolStatus::NoData => "no_data",
            ToolStatus::Missing => "missing",
            ToolStatus::LoggedOut => "logged_out",
            ToolStatus::Timeout => "timeout",
            ToolStatus::Error(_) => "error",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ToolQuota {
    pub name: &'static str,
    pub status: ToolStatus,
    pub five_hour: Option<WindowQuota>,
    pub weekly: Option<WindowQuota>,
    pub updated_at: Option<i64>,
}

impl ToolQuota {
    pub fn with_status(name: &'static str, status: ToolStatus) -> Self {
        Self {
            name,
            status,
            five_hour: None,
            weekly: None,
            updated_at: None,
        }
    }

    pub fn error(name: &'static str, msg: impl AsRef<str>) -> Self {
        Self::with_status(name, ToolStatus::Error(sanitize_error(msg.as_ref())))
    }

    pub fn is_exhausted(&self) -> bool {
        self.five_hour.is_some_and(|w| w.left_pct == 0)
            || self.weekly.is_some_and(|w| w.left_pct == 0)
    }

    pub fn is_usable(&self) -> bool {
        self.status == ToolStatus::Ok && !self.is_exhausted()
    }

    pub fn next_reset_after(&self, now: i64) -> Option<i64> {
        [self.five_hour, self.weekly]
            .into_iter()
            .flatten()
            .filter_map(|w| w.resets_at)
            .filter(|&ts| ts > now)
            .min()
    }

    pub fn exhausted_reset_max(&self) -> Option<i64> {
        [self.five_hour, self.weekly]
            .into_iter()
            .flatten()
            .filter(|w| w.left_pct == 0)
            .filter_map(|w| w.resets_at)
            .max()
    }
}

#[derive(Debug, Clone)]
pub struct QuotaSnapshot {
    pub codex: ToolQuota,
    pub agy: ToolQuota,
    pub claude: ToolQuota,
    pub fetched_at: i64,
}

pub fn used_to_left(used: f64) -> u8 {
    if !used.is_finite() {
        return 0;
    }
    if used >= 100.0 {
        0
    } else if used <= 0.0 {
        100
    } else {
        (100.0 - used).round().clamp(1.0, 100.0) as u8
    }
}

pub fn is_auth_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    [
        "login",
        "logged out",
        "not logged in",
        "unauthenticated",
        "unauthorized",
        "sign in",
        "auth",
        "credential",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

pub fn sanitize_error(msg: &str) -> String {
    let line = msg.lines().next().unwrap_or("").trim();
    if line.is_empty() {
        return "unknown error".to_string();
    }
    // Redact long opaque segments that could resemble tokens.
    let mut out = String::with_capacity(line.len().min(60));
    for word in line.split_whitespace() {
        if !out.is_empty() {
            if out.len() + 1 >= 60 {
                break;
            }
            out.push(' ');
        }
        let is_token_like = word.len() >= 28 && word.chars().all(|c| !c.is_whitespace());
        let piece = if is_token_like { "[redacted]" } else { word };
        for ch in piece.chars() {
            if out.chars().count() >= 60 {
                break;
            }
            out.push(ch);
        }
    }
    if out.is_empty() {
        "unknown error".to_string()
    } else {
        out
    }
}
