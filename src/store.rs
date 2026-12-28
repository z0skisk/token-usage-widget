use serde_json::{json, Value};
use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING};

pub fn data_dir() -> PathBuf {
    // not under %LOCALAPPDATA%: a packaged host app gets a private copy of new folders there
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".quota-widget")
}

pub fn claude_cache_path() -> PathBuf {
    data_dir().join("claude.json")
}

pub fn widget_config_path() -> PathBuf {
    data_dir().join("config.json")
}

fn to_wide_null(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn atomic_write(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, content)?;

    let src = to_wide_null(&tmp);
    let dst = to_wide_null(path);
    let ok = unsafe { MoveFileExW(src.as_ptr(), dst.as_ptr(), MOVEFILE_REPLACE_EXISTING) };
    if ok == 0 {
        let err = io::Error::last_os_error();
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

pub const ZOOM_MIN: f32 = 0.8;
pub const ZOOM_MAX: f32 = 2.0;
pub const DEFAULT_FONT: &str = "Segoe UI";
pub const FONT_CHOICES: &[&str] = &["Segoe UI", "Bahnschrift", "Tahoma", "Arial", "Consolas"];

pub fn clamp_zoom(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(ZOOM_MIN, ZOOM_MAX)
    } else {
        1.0
    }
}

pub fn round_zoom(v: f32) -> f32 {
    (clamp_zoom(v) * 100.0).round() / 100.0
}

pub fn normalize_font(s: &str) -> Option<&'static str> {
    let trimmed = s.trim();
    FONT_CHOICES
        .iter()
        .copied()
        .find(|f| f.eq_ignore_ascii_case(trimmed))
}

#[derive(Debug, Clone, PartialEq)]
pub struct WidgetConfig {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub pinned: bool,
    pub show_codex: bool,
    pub show_agy: bool,
    pub show_claude: bool,
    pub notify_recovery: bool,
    pub lang: Option<String>,
    pub zoom: f32,
    pub font: Option<String>,
}

impl Default for WidgetConfig {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            pinned: false,
            show_codex: true,
            show_agy: true,
            show_claude: true,
            notify_recovery: true,
            lang: None,
            zoom: 1.0,
            font: None,
        }
    }
}

impl WidgetConfig {
    pub fn shown_mask(&self) -> [bool; 3] {
        [self.show_codex, self.show_agy, self.show_claude]
    }

    pub fn shown_count(&self) -> usize {
        self.shown_mask().into_iter().filter(|&v| v).count()
    }

    fn normalize(&mut self) {
        if !self.show_codex && !self.show_agy && !self.show_claude {
            self.show_codex = true;
        }
        self.zoom = round_zoom(self.zoom);
        self.font = self
            .font
            .as_deref()
            .and_then(normalize_font)
            .map(str::to_string);
    }

    fn parse_lang(val: Option<&Value>) -> Option<String> {
        let s = val?.as_str()?.trim().to_ascii_lowercase();
        match s.as_str() {
            "en" => Some("en".to_string()),
            "vi" => Some("vi".to_string()),
            _ => None,
        }
    }

    fn from_json_str(text: &str) -> Self {
        let Ok(val) = serde_json::from_str::<Value>(text) else {
            return Self::default();
        };
        let mut cfg = Self {
            x: val.get("x").and_then(Value::as_i64).map(|v| v as i32),
            y: val.get("y").and_then(Value::as_i64).map(|v| v as i32),
            pinned: val.get("pinned").and_then(Value::as_bool).unwrap_or(false),
            show_codex: val.get("show_codex").and_then(Value::as_bool).unwrap_or(true),
            show_agy: val.get("show_agy").and_then(Value::as_bool).unwrap_or(true),
            show_claude: val.get("show_claude").and_then(Value::as_bool).unwrap_or(true),
            notify_recovery: val
                .get("notify_recovery")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            lang: Self::parse_lang(val.get("lang")),
            zoom: val
                .get("zoom")
                .and_then(Value::as_f64)
                .map(|v| round_zoom(v as f32))
                .unwrap_or(1.0),
            font: val
                .get("font")
                .and_then(Value::as_str)
                .and_then(normalize_font)
                .map(str::to_string),
        };
        cfg.normalize();
        cfg
    }

    fn to_json_string(&self) -> String {
        json!({
            "x": self.x,
            "y": self.y,
            "pinned": self.pinned,
            "show_codex": self.show_codex,
            "show_agy": self.show_agy,
            "show_claude": self.show_claude,
            "notify_recovery": self.notify_recovery,
            "lang": self.lang,
            "zoom": round_zoom(self.zoom),
            "font": self.font,
        })
        .to_string()
    }

    pub fn load() -> Self {
        let path = widget_config_path();
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        Self::from_json_str(&text)
    }

    pub fn save(&self) -> io::Result<()> {
        atomic_write(&widget_config_path(), self.to_json_string().as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widget_config_roundtrip_and_default_unpinned() {
        let cfg = WidgetConfig {
            x: Some(120),
            y: Some(340),
            pinned: true,
            show_codex: true,
            show_agy: false,
            show_claude: true,
            notify_recovery: false,
            lang: Some("vi".to_string()),
            zoom: 1.25,
            font: Some("Consolas".to_string()),
        };
        let encoded = cfg.to_json_string();
        assert_eq!(WidgetConfig::from_json_str(&encoded), cfg);
        assert_eq!(cfg.shown_mask(), [true, false, true]);
        assert_eq!(cfg.shown_count(), 2);

        let en_cfg = WidgetConfig::from_json_str(r#"{"lang":"EN","zoom":0.5,"font":"bahnschrift"}"#);
        assert_eq!(en_cfg.lang.as_deref(), Some("en"));
        assert_eq!(en_cfg.zoom, ZOOM_MIN);
        assert_eq!(en_cfg.font.as_deref(), Some("Bahnschrift"));

        let bad = WidgetConfig::from_json_str(r#"{"lang":"fr","zoom":3.0,"font":"Comic Sans"}"#);
        assert_eq!(bad.lang, None);
        assert_eq!(bad.zoom, ZOOM_MAX);
        assert_eq!(bad.font, None);

        let legacy = r#"{"x":10,"y":20,"topmost":true}"#;
        let parsed = WidgetConfig::from_json_str(legacy);
        assert_eq!(parsed.x, Some(10));
        assert_eq!(parsed.y, Some(20));
        assert!(!parsed.pinned);
        assert_eq!(parsed.shown_mask(), [true, true, true]);
        assert!(parsed.notify_recovery);
        assert_eq!(parsed.lang, None);
        assert_eq!(parsed.zoom, 1.0);
        assert_eq!(parsed.font, None);

        let all_hidden = r#"{"show_codex":false,"show_agy":false,"show_claude":false}"#;
        let norm = WidgetConfig::from_json_str(all_hidden);
        assert_eq!(norm.shown_mask(), [true, false, false]);
        assert_eq!(norm.shown_count(), 1);

        let def = WidgetConfig::default();
        assert!(!def.pinned);
        assert_eq!(def.shown_mask(), [true, true, true]);
        assert!(def.notify_recovery);
        assert_eq!(def.lang, None);
        assert_eq!(def.zoom, 1.0);
        assert_eq!(def.font, None);
    }
}
