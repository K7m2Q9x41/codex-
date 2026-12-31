use crate::codex::{self, Automation, CodexClient, CodexError, ErrorKind};
use chrono::{Local, TimeZone};
use egui::Context;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const POLL_SECONDS: u64 = 30;
const SEND_ERROR_TTL: Duration = Duration::from_secs(60);

pub type SharedState = Arc<Mutex<AppState>>;
pub type RepaintHub = Arc<Mutex<Vec<Context>>>;

pub struct AppState {
    pub client: Arc<CodexClient>,
    pub automation: Option<Automation>,
    pub remaining: i32,
    pub used: i32,
    pub reset_at: f64,
    pub has_usage: bool,
    pub read_failed: bool,
    pub read_error: String,
    pub send_status: String,
    pub send_error: String,
    pub send_error_at: Option<Instant>,
    pub is_refreshing: bool,
    pub is_sending: bool,
    pub details_open: bool,
    pub countdown: String,
    pub reset_label: String,
    pub last_sent_reset: f64,
    pub revision: u64,
    pub repaints: RepaintHub,
}

impl AppState {
    pub fn new(repaints: RepaintHub) -> Self {
        let automation = codex::find_automation();
        let default_status = default_send_status(automation.as_ref());
        let last_sent_reset = read_last_sent_reset();
        let codex_path = codex::find_codex();
        debug_log(&format!(
            "startup: codex = {}",
            codex_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "NOT FOUND on PATH".into())
        ));
        Self {
            client: CodexClient::new(codex_path),
            automation,
            remaining: 0,
            used: 0,
            reset_at: 0.0,
            has_usage: false,
            read_failed: true,
            read_error: String::new(),
            send_status: default_status,
            send_error: String::new(),
            send_error_at: None,
            is_refreshing: false,
            is_sending: false,
            details_open: false,
            countdown: "--:--".into(),
            reset_label: "重置 --:--".into(),
            last_sent_reset,
            revision: 0,
            repaints,
        }
    }

    pub fn mark_dirty(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        request_repaints(&self.repaints);
    }

    pub fn channel(&self) -> String {
        if self.automation.as_ref().is_some_and(|a| a.active) {
            "已有 Codex 定时任务".into()
        } else {
            "悬浮球本地发送".into()
        }
    }

    pub fn status_color_key(&self) -> &'static str {
        if self.read_failed { "progressError" }
        else if self.remaining >= 60 { "progressNormal" }
        else if self.remaining >= 30 { "progressWarn" }
        else { "progressLow" }
    }

    pub fn percent_color_key(&self) -> &'static str {
        if self.read_failed { "textMuted" }
        else if self.remaining < 30 { "textDanger" }
        else if self.remaining < 60 { "textWarn" }
        else { "textAccent" }
    }

    pub fn tick_clock(&mut self) {
        if self.reset_at <= 0.0 {
            return;
        }
        let now = now_epoch();
        let countdown = format_duration(self.reset_at - now);
        let reset_label = format!("重置 {}", format_reset(self.reset_at));
        if countdown != self.countdown || reset_label != self.reset_label {
            self.countdown = countdown;
            self.reset_label = reset_label;
            self.mark_dirty();
        }
    }

    fn apply_usage(&mut self, used: i32, reset_at: f64, manual: bool) -> Option<(String, bool)> {
        let old_reset = self.reset_at;
        self.used = used.clamp(0, 100);
        self.remaining = 100 - self.used;
        self.reset_at = reset_at;
        self.has_usage = true;
        self.read_failed = false;
        self.read_error.clear();
        let now = now_epoch();
        let countdown = format_duration(reset_at - now);
        let reset_label = format!("重置 {}", format_reset(reset_at));
        let _texts_changed = countdown != self.countdown || reset_label != self.reset_label;
        self.countdown = countdown;
        self.reset_label = reset_label;

        let send_error_expired = self.send_error_at.is_some_and(|t| t.elapsed() > SEND_ERROR_TTL);
        if manual || self.send_error.is_empty() || send_error_expired {
            self.send_error.clear();
            if !self.is_sending {
                self.send_status = default_send_status(self.automation.as_ref());
            }
        } else if !self.is_sending {
            self.send_status = "发送失败".into();
        }
        self.mark_dirty();

        if old_reset > 0.0 && reset_at != old_reset && now >= old_reset {
            return Some((format!("{:.0}", old_reset), self.automation.as_ref().is_some_and(|a| a.active)));
        }
        None
    }
}

pub fn request_repaints(hub: &RepaintHub) {
    let contexts = hub.lock().unwrap();
    for ctx in contexts.iter() {
        ctx.request_repaint();
    }
}

pub fn spawn_background(state: SharedState, stop: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let mut last_poll = Instant::now() - Duration::from_secs(POLL_SECONDS - 1);
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(500));
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let should_poll = last_poll.elapsed() >= Duration::from_secs(POLL_SECONDS);
            if should_poll {
                last_poll = Instant::now();
                let s = Arc::clone(&state);
                std::thread::spawn(move || refresh(s, false));
            }
            let mut guard = state.lock().unwrap();
            guard.tick_clock();
        }
    });
}

pub fn refresh(state: SharedState, manual: bool) {
    {
        let mut guard = state.lock().unwrap();
        if guard.is_refreshing {
            return;
        }
        guard.is_refreshing = true;
        guard.mark_dirty();
    }
    let result = (|| -> Result<Value, CodexError> {
        let client = Arc::clone(&state.lock().unwrap().client);
        let data = client.read_limits()?;
        let primary = codex::pick_primary(&data).ok_or_else(|| {
            CodexError::new(ErrorKind::Rpc, "没有取得 5 小时窗口")
        })?;
        let used = primary.get("usedPercent").and_then(|v| v.as_f64()).unwrap_or(0.0) as i32;
        let reset_at = primary.get("resetsAt").and_then(|v| v.as_f64()).ok_or_else(|| {
            CodexError::new(ErrorKind::Rpc, "没有取得 5 小时窗口")
        })?;
        Ok(serde_json::json!({ "used": used, "reset_at": reset_at }))
    })();

    let trigger_send = {
        let mut guard = state.lock().unwrap();
        match result {
            Ok(value) => {
                let used = value["used"].as_i64().unwrap_or(0) as i32;
                let reset_at = value["reset_at"].as_f64().unwrap_or(0.0);
                guard.apply_usage(used, reset_at, manual)
            }
            Err(err) => {
                debug_log(&format!("refresh failed ({}): {}", match err.kind { ErrorKind::NotFound => "not-found", ErrorKind::Timeout => "timeout", ErrorKind::Io => "io", ErrorKind::Rpc => "rpc" }, err.message));
                guard.read_failed = true;
                guard.read_error = friendly_read_error(&err);
                guard.mark_dirty();
                None
            }
        }
    };
    {
        let mut guard = state.lock().unwrap();
        guard.is_refreshing = false;
        guard.mark_dirty();
    }
    if let Some((old_reset, automation_active)) = trigger_send {
        let should_send = {
            let mut guard = state.lock().unwrap();
            if let Ok(v) = old_reset.parse::<f64>() {
                if v <= guard.last_sent_reset {
                    None
                } else {
                    guard.last_sent_reset = v;
                    write_last_sent_reset(v);
                    if automation_active {
                        guard.send_status = "由定时任务发送".into();
                        guard.mark_dirty();
                        None
                    } else {
                        let target = guard.automation.as_ref().map(|a| a.target.clone()).unwrap_or_default();
                        if !target.is_empty() && !guard.is_sending {
                            guard.is_sending = true;
                            guard.send_status = "自动发送中…".into();
                            guard.mark_dirty();
                            Some(target)
                        } else {
                            None
                        }
                    }
                }
            } else {
                None
            }
        };
        if let Some(target) = should_send {
            let s = Arc::clone(&state);
            std::thread::spawn(move || send_worker(s, target, true));
        }
    }
}

pub fn send_test(state: SharedState) {
    let target = {
        let mut guard = state.lock().unwrap();
        if guard.is_sending {
            return;
        }
        if guard.automation.as_ref().is_some_and(|a| a.active) {
            guard.send_error.clear();
            guard.send_error_at = None;
            guard.send_status = "由定时任务发送".into();
            guard.mark_dirty();
            return;
        }
        let target = guard.automation.as_ref().map(|a| a.target.clone()).unwrap_or_default();
        if target.is_empty() {
            guard.send_error = "没有找到目标 Codex 对话".into();
            guard.send_error_at = Some(Instant::now());
            guard.send_status = "发送失败".into();
            guard.mark_dirty();
            return;
        }
        guard.is_sending = true;
        guard.send_status = "测试发送中…".into();
        guard.mark_dirty();
        target
    };
    let s = Arc::clone(&state);
    std::thread::spawn(move || send_worker(s, target, false));
}

fn send_worker(state: SharedState, target: String, auto: bool) {
    let client = Arc::clone(&state.lock().unwrap().client);
    let result = client.send_message(&target);
    let mut guard = state.lock().unwrap();
    match result {
        Ok(()) => {
            guard.send_error.clear();
            guard.send_error_at = None;
            guard.send_status = if auto { "已自动发送 111" } else { "测试已发送" }.into();
        }
        Err(err) => {
            guard.send_error = format!("发送失败：{}", friendly_send_error(&err));
            guard.send_error_at = Some(Instant::now());
            guard.send_status = "发送失败".into();
        }
    }
    guard.is_sending = false;
    guard.mark_dirty();
}

fn default_send_status(automation: Option<&Automation>) -> String {
    if automation.is_some_and(|a| a.active) {
        "由定时任务发送".into()
    } else {
        "重置后自动发送".into()
    }
}

pub fn friendly_read_error(err: &CodexError) -> String {
    let raw = err.message.to_lowercase();
    let original = &err.message;
    if err.kind == ErrorKind::NotFound || raw.contains("找不到 codex") || raw.contains("未找到 codex") {
        return "未找到 Codex 命令，请检查安装".into();
    }
    if err.kind == ErrorKind::Timeout || raw.contains("timeout") || original.contains("超时") {
        return "Codex 响应超时，正在重试".into();
    }
    if ["login", "auth", "unauthorized", "token", "401", "403"].iter().any(|t| raw.contains(t))
        || original.contains("登录")
    {
        return "尚未登录 Codex".into();
    }
    if original.contains("没有取得 5 小时窗口")
        || original.contains("rateLimitsByLimitId")
        || original.contains("rateLimits")
    {
        return "暂未获取到额度数据，正在重试".into();
    }
    if raw.contains("json") || raw.contains("expecting value") || raw.contains("decode") {
        return "Codex 返回格式异常，正在重试".into();
    }
    "额度读取失败，请稍后重试".into()
}

pub fn friendly_send_error(err: &CodexError) -> String {
    let message = codex::sanitize_error(&err.message);
    let lowered = message.to_lowercase();
    if lowered.contains("already") && (lowered.contains("turn") || lowered.contains("running")) {
        return "当前 Codex 对话正在执行，请稍后再试".into();
    }
    if err.kind == ErrorKind::Timeout || lowered.contains("timeout") || message.contains("超时") {
        return "Codex 响应超时，正在重试".into();
    }
    if ["login", "auth", "unauthorized", "401", "403"].iter().any(|t| lowered.contains(t))
        || message.contains("登录")
    {
        return "尚未登录 Codex".into();
    }
    if message.is_empty() { "发送失败，请稍后重试".into() } else { message }
}

pub fn format_duration(seconds: f64) -> String {
    let mut secs = (seconds.max(0.0) as i64).max(0);
    if secs > 0 {
        secs = (secs as f64 / 60.0).ceil() as i64 * 60;
    }
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    format!("{:02}:{:02}", hours, minutes)
}

pub fn format_reset(timestamp: f64) -> String {
    if timestamp <= 0.0 {
        return "--:--".into();
    }
    match Local.timestamp_opt(timestamp as i64, 0).single() {
        Some(dt) => dt.format("%H:%M").to_string(),
        None => "--:--".into(),
    }
}

pub fn now_epoch() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

fn config_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    let dir = PathBuf::from(appdata).join("CodexQuotaBall");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("CodexQuotaBall.ini"))
}

/// Append a diagnostic line to %APPDATA%\CodexQuotaBall\debug.log.
/// The GUI subsystem has no console, so this is the only way to
/// inspect runtime errors. Capped at ~64 KB to avoid unbounded growth.
pub fn debug_log(message: &str) {
    let Some(appdata) = std::env::var_os("APPDATA") else { return };
    let dir = PathBuf::from(appdata).join("CodexQuotaBall");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join("debug.log");
    // Trim: keep only the tail when the file grows too large.
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 64 * 1024 {
            if let Ok(text) = std::fs::read_to_string(&path) {
                let tail: String = text.chars().skip(text.chars().count() / 2).collect();
                let _ = std::fs::write(&path, tail);
            }
        }
    }
    let stamp = chrono::Local::now().format("%m-%d %H:%M:%S");
    let line = format!("[{}] {}\r\n", stamp, message);
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }
}

fn read_last_sent_reset() -> f64 {
    let Some(path) = config_path() else { return 0.0 };
    let Ok(text) = std::fs::read_to_string(path) else { return 0.0 };
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix("lastSentReset") {
            if let Some(rest) = rest.trim_start().strip_prefix('=') {
                return rest.trim().parse::<f64>().unwrap_or(0.0);
            }
        }
    }
    0.0
}

fn write_last_sent_reset(value: f64) {
    let Some(path) = config_path() else { return };
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
    let line = format!("lastSentReset={:.0}", value);
    let mut found = false;
    for existing in text.lines() {
        if existing.trim_start().starts_with("lastSentReset=") {
            found = true;
            break;
        }
    }
    if found {
        text = text
            .lines()
            .map(|l| if l.trim_start().starts_with("lastSentReset=") { line.clone() } else { l.to_string() })
            .collect::<Vec<_>>()
            .join("\r\n");
    } else {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&line);
        text.push('\n');
    }
    let _ = std::fs::write(path, text);
}

/// Single-instance guard backed by a named Win32 mutex. The OS releases the
/// mutex automatically when the process exits — immune to stale lock files
/// and PID reuse that break lock-file + pid-alive schemes.
#[cfg(windows)]
pub struct InstanceGuard {
    handle: windows::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

#[cfg(windows)]
pub fn acquire_instance_lock() -> Option<InstanceGuard> {
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::PCWSTR;
    let name: Vec<u16> = "Local\\CodexQuotaBallSingleInstance\0".encode_utf16().collect();
    let handle = unsafe { CreateMutexW(None, true, PCWSTR(name.as_ptr())) }.ok()?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            let _ = CloseHandle(handle);
        }
        return None;
    }
    Some(InstanceGuard { handle })
}

#[cfg(not(windows))]
pub struct InstanceGuard;

#[cfg(not(windows))]
pub fn acquire_instance_lock() -> Option<InstanceGuard> {
    Some(InstanceGuard)
}
