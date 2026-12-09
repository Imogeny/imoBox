use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Local};

const MAX_LOG_LINES: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
    Core,
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub timestamp: DateTime<Local>,
    pub source: String,
    pub level: LogLevel,
    pub message: String,
}

#[derive(Debug, Clone, Default)]
pub struct LogBuffer {
    inner: Arc<Mutex<VecDeque<LogEntry>>>,
    revision: Arc<AtomicU64>,
}

impl LogBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    pub fn push(&self, source: impl Into<String>, level: LogLevel, message: impl Into<String>) {
        let cleaned = strip_ansi_codes(&message.into());
        if cleaned.trim().is_empty() {
            return;
        }
        if let Ok(mut guard) = self.inner.lock() {
            if guard.len() >= MAX_LOG_LINES {
                guard.pop_front();
            }
            guard.push_back(LogEntry {
                timestamp: Local::now(),
                source: source.into(),
                level,
                message: cleaned,
            });
            self.revision.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn format_all_plain(&self) -> String {
        self.snapshot()
            .into_iter()
            .map(|e| {
                format!(
                    "[{}] [{}] {}",
                    e.timestamp.format("%H:%M:%S"),
                    e.source,
                    e.message
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn snapshot(&self) -> Vec<LogEntry> {
        self.inner
            .lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn tail(&self, count: usize) -> Vec<LogEntry> {
        self.inner
            .lock()
            .map(|g| {
                let start = g.len().saturating_sub(count);
                g.iter().skip(start).cloned().collect()
            })
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.clear();
            self.revision.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Strips ANSI CSI escape sequences (e.g. `\x1b[36m`, `\x1b[38;5;120m`, `\x1b[0m`)
/// and stray control characters so core logs render cleanly and copy without garbage.
pub fn strip_ansi_codes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            if matches!(chars.peek(), Some('[')) {
                chars.next(); // consume '['
                while let Some(c) = chars.next() {
                    // Final byte of CSI sequence is in 0x40..=0x7E
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            continue;
        }
        if ch == '\r' {
            continue;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_singbox_ansi_color_codes() {
        let raw = "+0800 2026-11-27 16:12:23 \x1b[36mINFO\x1b[0m [\x1b[38;5;120m750992744\x1b[0m 0ms] router: ok\r";
        let clean = strip_ansi_codes(raw);
        assert_eq!(clean, "+0800 2026-11-27 16:12:23 INFO [750992744 0ms] router: ok");
    }
}
