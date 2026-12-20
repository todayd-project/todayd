//! What a device measures of its private pod (docs/areas/private-pod.md,
//! "Measurements"): each new sandbox, step by step, and the first sync
//! after it. A pod in a sandbox has no console its owner can read, and the
//! host sees only what it is told, so the device keeps these.
//!
//! Each is a line of JSON appended to `private-pod-measurements.jsonl` in
//! the device's config folder, and a line on its terminal. Times, sizes
//! and counts only: never a journal's text or a file's name.

use std::{fs, io::Write, path::Path};

use serde_json::{Map, Value};

pub const FILE_NAME: &str = "private-pod-measurements.jsonl";
/// Past this the file is moved to `….1` (replacing the one before) and a
/// new one begun: a year of daily sessions is about half of it.
const MAX_BYTES: u64 = 1 << 20;

/// Keeps a measurement `event` with its `fields` in `dir`, and says `line`
/// on the terminal. A file that can't be written loses the line, nothing
/// more: measuring never stops a session.
pub fn record(dir: &Path, event: &str, fields: Value, line: &str) {
    eprintln!("todayd: the private pod: {line}");
    let mut entry = Map::new();
    entry.insert("at".into(), Value::String(chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%.3f%:z").to_string()));
    entry.insert("event".into(), Value::String(event.into()));
    if let Value::Object(fields) = fields {
        entry.extend(fields);
    }
    if let Err(e) = append(dir, &Value::Object(entry)) {
        eprintln!("todayd: the private pod's measurements couldn't be kept: {e}");
    }
}

fn append(dir: &Path, entry: &Value) -> std::io::Result<()> {
    let path = dir.join(FILE_NAME);
    if fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        fs::rename(&path, dir.join(format!("{FILE_NAME}.1")))?;
    }
    let mut file = fs::OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(file, "{entry}")
}

/// Milliseconds, for a measurement.
pub fn ms(duration: std::time::Duration) -> u64 {
    duration.as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_measurement_is_a_line_of_json_and_the_file_moves_aside_when_full() {
        let dir = tempfile::tempdir().unwrap();
        record(dir.path(), "session", serde_json::json!({ "host_ms": 1800, "check_ms": 48 }), "a test");
        record(dir.path(), "first_sync", serde_json::json!({ "sync_ms": 900 }), "a test");
        let text = fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        let lines: Vec<Value> = text.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["event"], "session");
        assert_eq!(lines[0]["host_ms"], 1800);
        assert_eq!(lines[1]["sync_ms"], 900);
        assert!(lines[0]["at"].as_str().unwrap().contains('T'));

        fs::write(dir.path().join(FILE_NAME), vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
        record(dir.path(), "session", serde_json::json!({}), "a test");
        assert_eq!(fs::read_to_string(dir.path().join(FILE_NAME)).unwrap().lines().count(), 1);
        assert!(dir.path().join(format!("{FILE_NAME}.1")).exists());
    }
}
