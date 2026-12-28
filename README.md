# token-usage-widget

Lightweight native Win32 system-tray widget (`quota-widget.exe`) and CLI (`quota.exe`) that show remaining usage quota for Codex, agy (Gemini Models), and Claude. Built in Rust with `windows-sys` and `serde_json` only (no WebView, no GUI framework).

<p>
  <img src="screenshots/widget-en-dark.png" alt="Quota widget (English, dark)" width="296">
  <img src="screenshots/widget-en-light.png" alt="Quota widget (English, light)" width="296">
</p>
<p>
  <img src="screenshots/widget-en-dark-pinned.png" alt="Quota widget (English, dark, pinned)" width="296">
  <img src="screenshots/widget-vi-dark.png" alt="Quota widget (Vietnamese, dark)" width="296">
</p>

## Requirements and Limitations

- **Windows only** for now.
- **One account per tool**: displays whatever account each CLI is currently logged into.
- **Command line versions required**, one for each tool you want to see (hide the others in the menu):

  | Tool | Needs | Desktop app alone |
  |---|---|---|
  | Codex | `codex` CLI, logged in | not enough |
  | agy | `agy` CLI, logged in | not enough |
  | Claude | Claude Code CLI (`claude`) with the status line below | numbers do not update |

- How the tools are queried:
  - Codex is queried by running `codex app-server` over stdio (`initialize`, `initialized`, `account/rateLimits/read`).
  - agy is queried by running `agy usage` and reading the `Gemini Models` rows.
  - Child processes run with `CREATE_NO_WINDOW` and a 15-second timeout.
- **Claude setup**: Claude quota comes from Claude Code's terminal status line JSON (`rate_limits.five_hour` and `rate_limits.seven_day`), which is emitted after the first reply of a session. Configure it in `%USERPROFILE%\.claude\settings.json`:

  ```json
  {
    "statusLine": {
      "type": "command",
      "command": "C:/path/to/quota.exe statusline"
    }
  }
  ```

  This replaces any existing `statusLine` command in `settings.json`. The Claude desktop app was not observed to run the status line command, so Claude data requires a Claude Code terminal session.

## Widget (`quota-widget.exe`)

- Starts silently in the system tray (no window until clicked, unless pinned). Single instance: a second launch opens the running instance's popup.
- Crisp per-monitor DPI tray icon showing three vertical bars for the 5-hour remaining percentage of Codex, agy, and Claude (green `> 50%`, amber `20%..=50%`, red `< 20%`, grey when unavailable), plus a short tooltip. Re-adds itself on `TaskbarCreated` and removes itself on quit.
- Left-click the tray icon to toggle the card:
  - **Unpinned**: opens where you last dragged it (tray corner the first time), takes focus, and hides on focus loss, `Esc`, or clicking the tray icon again.
  - **Pinned**: stays visible and always on top without stealing focus, reopens pinned on next launch. Toggle with the header pushpin button or the menu.
- Unpinned cards can be dragged, resized via the bottom-right corner grip (`0.8x..=2.0x`), and reopen where you left them. A pinned card is locked in place: unpin it to move it, or resize it via **Size / Kích cỡ**.
- Right-click the tray icon or card for:
  - **Refresh**
  - **Pin**
  - **Show Codex / Show agy / Show Claude** (hidden tools are omitted from the card, icon, and tooltip, card height shrinks, and hidden tools are not queried; at least one tool stays enabled)
  - **Notify on reset** (default on): shows a tray balloon once when a 5-hour or weekly window of a visible tool recovers from `0%` to `> 0%`, or when its reset time passes (useful for Claude's cached file). Does not notify on startup.
  - **Language / Ngôn ngữ** submenu (`English` / `Tiếng Việt`): defaults to the Windows UI language (Vietnamese if primary LANGID is `0x2A`, otherwise English).
  - **Size / Kích cỡ** submenu (`80%`, `100%`, `125%`, `150%`, `200%`): scales the card proportionally on top of monitor DPI.
  - **Font / Phông chữ** submenu: lists installed fonts from `Segoe UI` (default), `Bahnschrift`, `Tahoma`, `Arial`, `Consolas`.
  - **Start with Windows** (off by default): manages `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\QuotaWidget`.
  - **Quit**
- Refreshes every 5 minutes and 5 seconds after the earliest upcoming reset of a shown tool (even when more than 5 minutes away). Minute countdown redraws stop while hidden; idle CPU stays near zero.
- The header reload button gets new `codex` and `agy` numbers at once; Claude only re-reads the last saved number.
- Flags (useful for scripting/screenshots): `--shot <path.bmp>`, `--theme dark|light`, `--scale <0.5..4.0>`, `--zoom <0.8..2.0>`, `--font <name>`, `--pos <x,y>`, `--pinned`, `--hide codex,agy,claude`, `--lang en|vi`.

## CLI (`quota.exe`)

Run `quota.exe` for a concise summary (always English):

```text
codex left: 5h 72% (15:30) 7d 84% (03/01 09:59)
agy left: 5h 76% (14:59) 7d 59% (03/01 09:11)
claude left: 5h 82% (15:00) 7d 65% (03/01 09:59) [5m ago]
```

Options:

- `quota.exe --json`: prints one compact JSON line with `fetched_at`, `codex_usable`, and per-tool `status`, `usable`, `five_hour`, `weekly`, `updated_at`, `error`.
- `quota.exe --wait codex|agy`: polls and sleeps until the selected tool is usable again (returns early if `missing` or `logged_out`).
- `quota.exe statusline`: reads Claude Code status line JSON from stdin, updates the local cache when `rate_limits` are present, and prints a one-line summary.
- `quota.exe --help` / `-h`: prints usage help.

Exit codes:

- Default and `--json`: `0` if Codex is usable, `1` otherwise.
- `--wait codex|agy`: `0` when usable, `1` if missing or logged out, `2` for missing/invalid target name.
- `statusline` and `--help`: `0`.
- Unknown option: `2`.

## Download

Tagged releases attach `token-usage-widget-windows-x64.zip` with both programs on the repository's Releases page.

## Build from Source

Requires the Rust MSVC toolchain and Visual Studio C++ Build Tools (Desktop development with C++). From PowerShell:

```powershell
cargo test --release
cargo build --release
```

Binaries are written to `target\release\quota.exe` and `target\release\quota-widget.exe`.

## Data Storage

- `%USERPROFILE%\.quota-widget\config.json`: saved window position, `pinned`, `show_codex`, `show_agy`, `show_claude`, `notify_recovery`, optional `lang` (`"en"` or `"vi"`), `zoom` (`0.8..=2.0`), and optional `font`.
- `%USERPROFILE%\.quota-widget\claude.json`: cached Claude `saved_at`, `five_hour`, and `seven_day` percentages and reset timestamps (expired windows are ignored).
- `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\QuotaWidget`: created only when **Start with Windows** is enabled.

## Privacy

- Does not read, print, or store login tokens or credentials.
- Makes no network calls of its own; it only runs the local `codex` and `agy` CLIs and reads the local Claude cache file.
- Error messages displayed from child processes are truncated to 60 characters and long opaque segments (28+ non-whitespace chars) are replaced with `[redacted]`.

## Uninstall

1. Disable **Start with Windows** from the tray menu (or delete `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\QuotaWidget`).
2. Quit the widget from the tray menu.
3. If configured, remove the `statusLine` entry pointing to `quota.exe statusline` from `%USERPROFILE%\.claude\settings.json`.
4. Delete `quota.exe`, `quota-widget.exe`, and `%USERPROFILE%\.quota-widget`.

## License

[MIT](LICENSE)
