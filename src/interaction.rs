//! Bounded session-only diagnostics. Never take a header map or log a Request.
use std::{collections::VecDeque, sync::Mutex, time::Instant};

const LIMIT: usize = 8 * 1024 * 1024;
struct Entry {
    id: u64,
    text: String,
}
struct History {
    revision: u64,
    paused: bool,
    entries: VecDeque<Entry>,
}
impl History {
    fn trim(&mut self) {
        let mut bytes: usize = self.entries.iter().map(|e| e.text.len()).sum();
        while self.entries.len() > 20 || bytes > LIMIT {
            bytes -= self.entries.pop_front().unwrap().text.len();
        }
    }
    fn update(&mut self, id: u64, suffix: &str) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
            entry.text.push_str(suffix);
            self.revision += 1;
            self.trim();
        }
    }
}
static HISTORY: Mutex<History> = Mutex::new(History {
    revision: 1,
    paused: false,
    entries: VecDeque::new(),
});
pub fn clear() {
    let mut h = HISTORY.lock().unwrap();
    h.entries.clear();
    h.revision += 1;
}
pub fn toggle_pause() {
    let mut h = HISTORY.lock().unwrap();
    h.paused = !h.paused;
    h.entries.clear();
    h.revision += 1;
}
pub fn snapshot(previous: u64) -> Option<(u64, bool, String)> {
    let h = HISTORY.lock().unwrap();
    if previous == h.revision {
        return None;
    }
    Some((
        h.revision,
        h.paused,
        h.entries
            .iter()
            .map(|e| e.text.as_str())
            .collect::<Vec<_>>()
            .join("\r\n\r\n"),
    ))
}

fn display(bytes: &[u8], token: &str) -> String {
    let mut s = String::from_utf8_lossy(bytes).into_owned();
    // Decode JSON escapes before redacting a key echoed by an upstream error.
    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(bytes) {
        s = if bytes.len() < 128 * 1024 {
            serde_json::to_string_pretty(&v).unwrap()
        } else {
            v.to_string()
        };
    }
    if !token.is_empty() {
        let encoded = serde_json::to_string(token).unwrap();
        s = s
            .replace(&encoded[1..encoded.len() - 1], "[已隐藏]")
            .replace(token, "[已隐藏]");
    }
    s.replace('\0', "�")
        .replace("\r\n", "\n")
        .replace('\n', "\r\n")
}

pub(crate) struct Trace {
    id: Option<u64>,
    start: Instant,
    status: Option<u16>,
}
impl Trace {
    pub fn start(url: &str, body: &[u8], token: &str) -> Self {
        let mut h = HISTORY.lock().unwrap();
        let id = if h.paused {
            None
        } else {
            h.revision += 1;
            let id = h.revision;
            let text = format!(
                "#{id}  POST {}\r\n发送  {}",
                display(url.as_bytes(), token),
                display(body, token)
            );
            h.entries.push_back(Entry { id, text });
            h.trim();
            Some(id)
        };
        Self {
            id,
            start: Instant::now(),
            status: None,
        }
    }
    pub fn status(&mut self, status: u16) {
        self.status = Some(status);
    }
    pub fn finish(&mut self, body: &[u8], token: &str, error: Option<&str>) {
        if let Some(id) = self.id.take() {
            let status = self.status.map(|n| format!("HTTP {n}")).unwrap_or_default();
            let suffix = format!(
                "\r\n接收  {status}  {} ms  {}\r\n{}",
                self.start.elapsed().as_millis(),
                error.unwrap_or(""),
                display(body, token)
            );
            HISTORY.lock().unwrap().update(id, &suffix);
        }
    }
}
impl Drop for Trace {
    fn drop(&mut self) {
        self.finish(&[], "", Some("已取消"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn redaction_and_clear() {
        assert_eq!(
            display(br#"{"error":"Bearer sk-\u0061bc"}"#, "sk-abc"),
            "{\r\n  \"error\": \"Bearer [已隐藏]\"\r\n}"
        );
        let mut h = History {
            revision: 1,
            paused: false,
            entries: VecDeque::new(),
        };
        for id in 1..=21 {
            h.entries.push_back(Entry {
                id,
                text: "test".into(),
            });
        }
        h.trim();
        assert_eq!(h.entries.front().unwrap().id, 2);
        h.entries.clear();
        h.update(21, "late reply");
        assert!(h.entries.is_empty());
    }
}
