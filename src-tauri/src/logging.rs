//! 日志系统：文件日志 + 内存环形缓冲 + 前端事件推送。
//! 隐私要求：这里只记录主机/端口级别的信息，不记录完整 URL、Cookie 或认证信息。

use std::{
    collections::VecDeque,
    fs,
    path::Path,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use tauri::{AppHandle, Emitter};

use crate::types::LogEntry;

const CAPACITY: usize = 800;

pub struct LogBuffer {
    inner: Mutex<VecDeque<LogEntry>>,
    emitter: Mutex<Option<AppHandle>>,
}

impl Default for LogBuffer {
    fn default() -> Self {
        Self { inner: Mutex::new(VecDeque::with_capacity(CAPACITY)), emitter: Mutex::new(None) }
    }
}

fn now_string() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// 简单的自增秒级时间戳（用于监控采样）。
pub fn now_ts() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

impl LogBuffer {
    pub fn attach(&self, app: AppHandle) {
        if let Ok(mut guard) = self.emitter.lock() {
            *guard = Some(app);
        }
    }

    pub fn push(&self, level: &str, message: impl Into<String>) {
        let message = message.into();
        let entry = LogEntry { ts: now_string(), level: level.to_string(), message: message.clone() };
        match level {
            "error" => tracing::error!("{message}"),
            "warn" => tracing::warn!("{message}"),
            "debug" => tracing::debug!("{message}"),
            _ => tracing::info!("{message}"),
        }
        if let Ok(mut guard) = self.inner.lock() {
            if guard.len() >= CAPACITY {
                guard.pop_front();
            }
            guard.push_back(entry.clone());
        }
        if let Ok(guard) = self.emitter.lock() {
            if let Some(app) = guard.as_ref() {
                let _ = app.emit("torflow://log", &entry);
            }
        }
    }

    pub fn info(&self, message: impl Into<String>) {
        self.push("info", message);
    }
    pub fn warn(&self, message: impl Into<String>) {
        self.push("warn", message);
    }
    pub fn error(&self, message: impl Into<String>) {
        self.push("error", message);
    }

    pub fn snapshot(&self, limit: usize) -> Vec<LogEntry> {
        let guard = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => return Vec::new(),
        };
        let start = guard.len().saturating_sub(limit);
        guard.iter().skip(start).cloned().collect()
    }

    /// 导出日志到指定目录下的文本文件，返回文件路径。
    pub fn export(&self, logs_dir: &Path) -> Result<String, String> {
        let name = format!("torflow-export-{}.log", chrono::Local::now().format("%Y%m%d-%H%M%S"));
        let path = logs_dir.join(name);
        let entries = self.snapshot(usize::MAX);
        let mut text = String::new();
        for e in entries {
            text.push_str(&format!("[{}] {:<5} {}\n", e.ts, e.level.to_uppercase(), e.message));
        }
        fs::write(&path, text).map_err(|e| format!("Failed to export logs: {e}"))?;
        Ok(path.display().to_string())
    }
}

/// 初始化 tracing 文件日志。返回的 guard 必须存活到进程结束。
pub fn init(paths: &crate::config::Paths, level: &str) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let filter = format!("torflow={level},tauri=warn,wry=warn,reqwest=warn");
    let file_appender = tracing_appender::rolling::daily(&paths.logs, "torflow.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(non_blocking)
        .with_ansi(false)
        .try_init();
    Some(guard)
}
