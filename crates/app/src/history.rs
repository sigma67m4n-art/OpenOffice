//! Lightweight persistent recent-file history stored under Android's private
//! `files/recents/` directory (index.tsv + cached `<id>.bin` payloads).

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use sniff::FileKind;

const MAX_RECENTS: usize = 12;
const MAX_CACHED_FILE_BYTES: usize = 25 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct RecentEntry {
    pub id: String,
    pub name: String,
    pub kind: FileKind,
    pub size_bytes: u64,
    /// Present for files opened in the current session; loaded lazily from disk
    /// for entries restored across restarts.
    pub bytes: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Default)]
pub struct HistoryStore {
    dir: Option<PathBuf>,
}

impl HistoryStore {
    pub fn new(base_dir: Option<PathBuf>) -> Self {
        HistoryStore {
            dir: base_dir.map(|d| d.join("recents")),
        }
    }

    pub fn load(&self) -> Vec<RecentEntry> {
        let Some(dir) = &self.dir else {
            return Vec::new();
        };
        let Ok(raw) = fs::read_to_string(dir.join("index.tsv")) else {
            return Vec::new();
        };

        let mut out = Vec::new();
        for line in raw.lines() {
            let mut parts = line.splitn(4, '\t');
            let (Some(id), Some(kind_s), Some(size_s), Some(name)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            if id.is_empty() || name.is_empty() {
                continue;
            }
            if !dir.join(format!("{id}.bin")).is_file() {
                continue;
            }
            let Ok(size_bytes) = size_s.parse::<u64>() else {
                continue;
            };
            out.push(RecentEntry {
                id: id.to_owned(),
                name: name.to_owned(),
                kind: FileKind::from_str_lossy(kind_s),
                size_bytes,
                bytes: None,
            });
            if out.len() >= MAX_RECENTS {
                break;
            }
        }
        out
    }

    pub fn record(
        &self,
        entries: &mut Vec<RecentEntry>,
        name: String,
        kind: FileKind,
        size_bytes: u64,
        bytes: Vec<u8>,
    ) {
        let id = next_id();
        // Remove previous entry with the same name and delete its old cached file.
        for old in entries.iter().filter(|e| e.name == name) {
            self.remove_payload(&old.id);
        }
        entries.retain(|e| e.name != name);

        let persisted = self.write_payload(&id, &bytes);
        entries.insert(
            0,
            RecentEntry {
                id,
                name,
                kind,
                size_bytes,
                bytes: Some(bytes),
            },
        );

        while entries.len() > MAX_RECENTS {
            if let Some(evicted) = entries.pop() {
                self.remove_payload(&evicted.id);
            }
        }

        if persisted {
            self.write_index(entries);
        }
    }

    pub fn load_bytes(&self, entry: &RecentEntry) -> Option<Vec<u8>> {
        if let Some(bytes) = &entry.bytes {
            return Some(bytes.clone());
        }
        let dir = self.dir.as_ref()?;
        fs::read(dir.join(format!("{}.bin", entry.id))).ok()
    }

    pub fn clear(&self, entries: &mut Vec<RecentEntry>) {
        entries.clear();
        if let Some(dir) = &self.dir {
            let _ = fs::remove_dir_all(dir);
        }
    }

    fn write_payload(&self, id: &str, bytes: &[u8]) -> bool {
        if bytes.len() > MAX_CACHED_FILE_BYTES {
            return false;
        }
        let Some(dir) = &self.dir else {
            return false;
        };
        if fs::create_dir_all(dir).is_err() {
            return false;
        }
        fs::write(dir.join(format!("{id}.bin")), bytes).is_ok()
    }

    fn remove_payload(&self, id: &str) {
        if let Some(dir) = &self.dir {
            let _ = fs::remove_file(dir.join(format!("{id}.bin")));
        }
    }

    fn write_index(&self, entries: &[RecentEntry]) {
        let Some(dir) = &self.dir else {
            return;
        };
        let mut content = String::new();
        for e in entries {
            if !dir.join(format!("{}.bin", e.id)).is_file() {
                continue;
            }
            let safe_name = e.name.replace(['\t', '\r', '\n'], " ");
            content.push_str(&format!(
                "{}\t{}\t{}\t{}\n",
                e.id,
                e.kind.as_str(),
                e.size_bytes,
                safe_name
            ));
        }
        let _ = fs::write(dir.join("index.tsv"), content);
    }
}

fn next_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("{nanos:x}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn persists_reloads_and_clears_history() {
        let tmp = std::env::temp_dir().join(format!("openoffice_hist_test_{}", next_id()));
        let store = HistoryStore::new(Some(tmp.clone()));
        let mut entries = Vec::new();
        store.record(
            &mut entries,
            "Report.txt".into(),
            FileKind::Txt,
            11,
            b"hello world".to_vec(),
        );

        let reloaded = store.load();
        assert_eq!(reloaded.len(), 1);
        let first = reloaded.first().unwrap();
        assert_eq!(first.name, "Report.txt");
        assert_eq!(store.load_bytes(first).unwrap(), b"hello world");

        let mut to_clear = reloaded;
        store.clear(&mut to_clear);
        assert!(to_clear.is_empty());
        assert!(store.load().is_empty());
        let _ = fs::remove_dir_all(tmp);
    }
}
