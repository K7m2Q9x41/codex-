use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct CodexError {
    pub kind: ErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    NotFound,
    Timeout,
    Io,
    Rpc,
}

impl CodexError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }
}

impl std::fmt::Display for CodexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

pub fn sanitize_error(text: &str) -> String {
    let mut chars = text.chars().peekable();
    let mut pending = Vec::<char>::new();
    let mut result = String::new();

    while let Some(c) = chars.next() {
        pending.push(c);
        if pending.len() == 36 {
            let s: String = pending.iter().collect();
            if is_uuid(&s) {
                result.push_str("当前对话");
                pending.clear();
            } else {
                result.extend(pending.drain(..));
            }
        }
    }
    result.extend(pending);

    let first_line = result.lines().next().unwrap_or("").to_string();
    let mut cleaned = String::with_capacity(first_line.len());
    let bytes = first_line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            if j > start && j < bytes.len() && bytes[j] == b'"' {
                let mut k = j + 1;
                while k < bytes.len() && bytes[k] == b' ' {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b':' {
                    i = k + 1;
                    continue;
                }
            }
        }
        let ch = first_line[i..].chars().next().unwrap();
        if ch == '{' || ch == '}' || ch == '[' || ch == ']' {
            cleaned.push(' ');
        } else {
            cleaned.push(ch);
        }
        i += ch.len_utf8();
    }
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(90).collect()
}

fn is_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 36 {
        return false;
    }
    for (i, &ch) in b.iter().enumerate() {
        if i == 8 || i == 13 || i == 18 || i == 23 {
            if ch != b'-' {
                return false;
            }
        } else if !ch.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

pub fn find_codex() -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let names = ["codex.exe", "codex.cmd", "codex.bat", "codex"];
    for dir in std::env::split_paths(&path_var) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

struct ProcessState {
    child: Child,
    stdin: ChildStdin,
    rx: Arc<Mutex<Receiver<Value>>>,
}

pub struct CodexClient {
    executable: Option<PathBuf>,
    process: Mutex<Option<ProcessState>>,
    call_lock: Mutex<()>,
    next_id: Mutex<u64>,
}

impl CodexClient {
    pub fn new(executable: Option<PathBuf>) -> Arc<Self> {
        Arc::new(Self {
            executable,
            process: Mutex::new(None),
            call_lock: Mutex::new(()),
            next_id: Mutex::new(0),
        })
    }

    fn alloc_id(&self) -> u64 {
        let mut id = self.next_id.lock().unwrap();
        *id += 1;
        *id
    }

    fn ensure_started(&self) -> Result<(), CodexError> {
        {
            let guard = self.process.lock().unwrap();
            if guard.is_some() {
                return Ok(());
            }
        }
        let exe = self.executable.as_deref().ok_or_else(|| {
            CodexError::new(ErrorKind::NotFound, "找不到 Codex 命令")
        })?;
        let mut cmd = Command::new(exe);
        cmd.args(["app-server", "--stdio"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW: the GUI-subsystem parent has no console to
            // inherit, so the console child would otherwise pop up a window
            // on every spawn.
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| CodexError::new(ErrorKind::Io, e.to_string()))?;
        let stdin = child.stdin.take().ok_or_else(|| {
            CodexError::new(ErrorKind::Io, "无法打开 Codex 输入管道")
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            CodexError::new(ErrorKind::Io, "无法打开 Codex 输出管道")
        })?;
        let (tx, rx) = mpsc::channel::<Value>();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                if let Ok(value) = serde_json::from_str::<Value>(&line) {
                    if value.get("id").is_some() {
                        if tx.send(value).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        *self.process.lock().unwrap() = Some(ProcessState { child, stdin, rx: Arc::new(Mutex::new(rx)) });
        let init_id = self.alloc_id();
        self.write_request(init_id, "initialize", Some(json!({
            "clientInfo": { "name": "codex-quota-ball-rust", "version": "2.0.0" }
        })))?;
        self.wait_response(init_id, Duration::from_secs(12))?;
        self.notify("initialized", json!({}))?;
        Ok(())
    }

    fn write_request(&self, id: u64, method: &str, params: Option<Value>) -> Result<(), CodexError> {
        let mut guard = self.process.lock().unwrap();
        let state = guard.as_mut().ok_or_else(|| CodexError::new(ErrorKind::Io, "Codex 服务未启动"))?;
        let mut msg = json!({"jsonrpc": "2.0", "id": id, "method": method});
        if let Some(params) = params {
            msg["params"] = params;
        }
        let line = format!("{}\n", serde_json::to_string(&msg).unwrap());
        state.stdin.write_all(line.as_bytes())
            .and_then(|_| state.stdin.flush())
            .map_err(|e| CodexError::new(ErrorKind::Io, e.to_string()))
    }

    fn notify(&self, method: &str, params: Value) -> Result<(), CodexError> {
        let mut guard = self.process.lock().unwrap();
        if let Some(state) = guard.as_mut() {
            let msg = json!({"jsonrpc": "2.0", "method": method, "params": params});
            let line = format!("{}\n", serde_json::to_string(&msg).unwrap());
            let _ = state.stdin.write_all(line.as_bytes()).and_then(|_| state.stdin.flush());
        }
        Ok(())
    }

    fn wait_response(&self, id: u64, timeout: Duration) -> Result<Value, CodexError> {
        let deadline = Instant::now() + timeout;
        loop {
            let rx = {
                let guard = self.process.lock().unwrap();
                guard.as_ref().map(|s| Arc::clone(&s.rx))
            };
            let Some(rx) = rx else {
                return Err(CodexError::new(ErrorKind::Io, "Codex 服务未启动"));
            };
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(CodexError::new(ErrorKind::Timeout, "Codex 接口超时"));
            }
            let incoming = rx.lock().unwrap().recv_timeout(remaining.min(Duration::from_millis(300)));
            match incoming {
                Ok(response) => {
                    if response.get("id").and_then(|v| v.as_u64()) != Some(id) {
                        continue;
                    }
                    if let Some(error) = response.get("error") {
                        let message = error.get("message").and_then(|v| v.as_str()).unwrap_or("Codex 请求失败");
                        return Err(CodexError::new(ErrorKind::Rpc, sanitize_error(message)));
                    }
                    return Ok(response.get("result").cloned().unwrap_or(Value::Null));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    *self.process.lock().unwrap() = None;
                    return Err(CodexError::new(ErrorKind::Io, "Codex 服务已断开"));
                }
            }
        }
    }

    pub fn call(&self, method: &str, params: Option<Value>, timeout: Duration) -> Result<Value, CodexError> {
        let _lock = self.call_lock.lock().unwrap();
        self.ensure_started()?;
        let id = self.alloc_id();
        self.write_request(id, method, params)?;
        self.wait_response(id, timeout)
    }

    pub fn read_limits(&self) -> Result<Value, CodexError> {
        self.call("account/rateLimits/read", Some(json!({"excludeResetCreditDetails": true})), Duration::from_secs(15))
    }

    pub fn send_message(&self, thread_id: &str) -> Result<(), CodexError> {
        self.call("thread/resume", Some(json!({"threadId": thread_id})), Duration::from_secs(20))?;
        self.call(
            "turn/start",
            Some(json!({
                "threadId": thread_id,
                "input": [{"type": "text", "text": "111"}],
                "summary": "concise"
            })),
            Duration::from_secs(20),
        )?;
        Ok(())
    }

    pub fn close(&self) {
        if let Some(mut state) = self.process.lock().unwrap().take() {
            let _ = state.child.kill();
            let _ = state.child.wait();
        }
    }
}

pub fn find_automation() -> Option<Automation> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let base = home.join(".codex").join("automations");
    let entries = std::fs::read_dir(base).ok()?;
    for entry in entries.flatten() {
        let path = entry.path().join("automation.toml");
        if !path.is_file() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        if !text.contains("111") || !text.contains("小时") {
            continue;
        }
        return Some(Automation {
            active: find_toml_string(&text, "status").as_deref() == Some("ACTIVE"),
            target: find_toml_string(&text, "target_thread_id").unwrap_or_default(),
        });
    }
    None
}

fn find_toml_string(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(key) {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('=') {
                let rest = rest.trim().trim_matches('"');
                return Some(rest.to_string());
            }
        }
    }
    None
}

#[derive(Debug, Clone, Default)]
pub struct Automation {
    pub active: bool,
    pub target: String,
}

pub fn pick_primary(data: &Value) -> Option<&Value> {
    let by_id = data.get("rateLimitsByLimitId").and_then(|v| v.as_object());
    let codex = by_id.and_then(|m| m.get("codex")).or_else(|| data.get("rateLimits"));
    codex.and_then(|c| c.get("primary")).filter(|p| p.is_object())
}
