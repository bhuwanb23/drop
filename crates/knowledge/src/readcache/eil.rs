//! EIL (Edit Integrity Lock) Stage-1 check (sub-phase 1.9): before
//! an edit tool mutates a file, verify the agent's cached hash still
//! matches disk. Real-time stat first, raw-bytes hash when stat
//! moved; works on LRU-evicted entries (hash/stat are retained).
//! Never mutates content — only refreshes stat metadata on a
//! verified hash match. (Phase 9 wires this into the edit tools.)

use super::store::stat_of;
use super::{ReadCache, ReadCacheError};
use std::fmt;
use std::io;

/// Verdict of an [`ReadCache::eil_check`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditVerdict {
    /// File tracked and unchanged since the agent read it.
    Proceed,
    /// File never read through this cache — editing is allowed,
    /// but the caller should surface a warning (no staleness
    /// protection for unread files).
    ProceedNeverRead,
    /// File changed since the agent read it: reject the edit until
    /// the agent re-reads.
    RejectStale {
        file_path: String,
        agent_hash: String,
        current_hash: String,
        previous_hash: Option<String>,
        last_read_at: i64,
    },
}

impl fmt::Display for EditVerdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Proceed => write!(f, "EIL Stage 1: OK (content unchanged)"),
            Self::ProceedNeverRead => {
                write!(f, "EIL Stage 1: OK (file never read — no staleness check)")
            }
            Self::RejectStale {
                file_path,
                agent_hash,
                current_hash,
                previous_hash,
                ..
            } => {
                write!(
                    f,
                    "EIL Stage 1: STALE_CONTENT\n  File:          {file_path}\n  Agent's hash:  {agent_hash}"
                )?;
                if let Some(prev) = previous_hash {
                    write!(f, "\n  Previous hash: {prev}")?;
                }
                write!(
                    f,
                    "\n  Current hash:  {current_hash}\n  Action: Re-read the file before editing.\n  Tool: get_file(\"{file_path}\")"
                )
            }
        }
    }
}

impl ReadCache {
    /// Stage-1 edit check for `rel_path`: `ProceedNeverRead` when the
    /// file is untracked; otherwise a fresh stat (then hash, when
    /// stat moved) decides `Proceed` vs `RejectStale`. A deleted
    /// file rejects with `current_hash = "<deleted>"`.
    pub fn eil_check(
        &self,
        conn: &rusqlite::Connection,
        rel_path: &str,
    ) -> Result<EditVerdict, ReadCacheError> {
        let (key, abs) = self.resolve(rel_path)?;
        let snapshot = {
            let entries = match self.entries.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            entries.get(&key).map(|e| {
                (
                    e.hash.clone(),
                    e.previous_hash.clone(),
                    e.stat_mtime_secs,
                    e.stat_mtime_nanos,
                    e.stat_size,
                )
            })
        };
        let Some((agent_hash, previous_hash, secs, nanos, size)) = snapshot else {
            return Ok(EditVerdict::ProceedNeverRead);
        };

        let meta = match std::fs::metadata(&abs) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(self.reject(conn, &key, agent_hash, previous_hash, "<deleted>"));
            }
            Err(e) => return Err(ReadCacheError::Io(e)),
        };
        let (cur_secs, cur_nanos, cur_size) = stat_of(&meta);
        if secs == cur_secs && nanos == cur_nanos && size == cur_size {
            return Ok(EditVerdict::Proceed);
        }

        let bytes = match std::fs::read(&abs) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(self.reject(conn, &key, agent_hash, previous_hash, "<deleted>"));
            }
            Err(e) => return Err(ReadCacheError::Io(e)),
        };
        let current_hash = crate::detector::file_hash(&bytes);
        if current_hash == agent_hash {
            // Touch-only change: refresh stat so later checks (and
            // flushes) see the new metadata; content untouched.
            if let Ok(mut entries) = self.entries.lock() {
                if let Some(entry) = entries.get_mut(&key) {
                    entry.stat_mtime_secs = cur_secs;
                    entry.stat_mtime_nanos = cur_nanos;
                    entry.stat_size = cur_size;
                    entry.dirty = true;
                }
            }
            Ok(EditVerdict::Proceed)
        } else {
            Ok(self.reject(conn, &key, agent_hash, previous_hash, &current_hash))
        }
    }

    fn reject(
        &self,
        conn: &rusqlite::Connection,
        key: &std::path::Path,
        agent_hash: String,
        previous_hash: Option<String>,
        current_hash: &str,
    ) -> EditVerdict {
        let key_str = key.to_string_lossy().replace('\\', "/");
        let last_read_at: i64 = conn
            .query_row(
                "SELECT last_read_at FROM read_cache WHERE file_path = ?1",
                rusqlite::params![key_str],
                |r| r.get(0),
            )
            .unwrap_or(0);
        EditVerdict::RejectStale {
            file_path: key_str,
            agent_hash,
            current_hash: current_hash.to_string(),
            previous_hash,
            last_read_at,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn setup(tag: &str, rel: &str, content: &str) -> (PathBuf, rusqlite::Connection) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("agent-eil-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join(rel), content).unwrap();
        let conn = agent_core::db::open(&root.join("index.db")).unwrap();
        (root, conn)
    }

    /// Guide 7: read → mutate → eil_check rejects with both hashes
    /// and the STALE_CONTENT display block.
    #[test]
    fn eil_rejects_stale_with_both_hashes() {
        let v1 = "pub fn seven() -> i32 { 7 }\n";
        let v2 = "pub fn seven() -> i32 { 77 } // edited elsewhere\n";
        let (root, conn) = setup("g7", "src/a.rs", v1);
        let cache = ReadCache::new(&conn, "sess-eil7", &root).unwrap();
        let read = cache.read_text(&conn, "src/a.rs").unwrap();

        fs::write(root.join("src/a.rs"), v2).unwrap();
        let verdict = cache.eil_check(&conn, "src/a.rs").unwrap();
        match &verdict {
            EditVerdict::RejectStale {
                file_path,
                agent_hash,
                current_hash,
                ..
            } => {
                assert_eq!(file_path, "src/a.rs");
                assert_eq!(*agent_hash, read.hash);
                assert_eq!(*current_hash, crate::detector::file_hash(v2.as_bytes()));
            }
            other => panic!("expected RejectStale, got {other:?}"),
        }
        let shown = verdict.to_string();
        assert!(shown.contains("EIL Stage 1: STALE_CONTENT"), "{shown}");
        assert!(shown.contains("src/a.rs"), "{shown}");
        assert!(shown.contains(&read.hash), "{shown}");
        assert!(shown.contains("Re-read the file before editing"), "{shown}");
        assert!(shown.contains("get_file(\"src/a.rs\")"), "{shown}");
        drop(conn);
        fs::remove_dir_all(&root).ok();
    }

    /// Guide 8: unchanged → Proceed; never-read → ProceedNeverRead.
    #[test]
    fn eil_proceeds_when_unchanged_and_flags_never_read() {
        let (root, conn) = setup("g8", "src/a.rs", "pub fn eight() -> i32 { 8 }\n");
        fs::write(root.join("src/b.rs"), "pub fn b8() -> i32 { 8 }\n").unwrap();
        let cache = ReadCache::new(&conn, "sess-eil8", &root).unwrap();
        cache.read_text(&conn, "src/a.rs").unwrap();

        assert_eq!(
            cache.eil_check(&conn, "src/a.rs").unwrap(),
            EditVerdict::Proceed
        );
        assert_eq!(
            cache.eil_check(&conn, "src/b.rs").unwrap(),
            EditVerdict::ProceedNeverRead
        );
        drop(conn);
        fs::remove_dir_all(&root).ok();
    }

    /// Guide 10 tail: eil_check still works on an LRU-evicted entry
    /// (hash/stat retained, content gone).
    #[test]
    fn eil_works_on_evicted_entries() {
        let a_content = "a".repeat(100) + "\n";
        let (root, conn) = setup("g10e", "src/a.rs", &a_content);
        fs::write(root.join("src/b.rs"), "b".repeat(100) + "\n").unwrap();
        let cache = ReadCache::new(&conn, "sess-eil10", &root)
            .unwrap()
            .with_max_memory_bytes(150);
        let a = cache.read_text(&conn, "src/a.rs").unwrap();
        cache.read_text(&conn, "src/b.rs").unwrap();
        assert!(!cache.has_content("src/a.rs"), "a must be evicted");

        assert_eq!(
            cache.eil_check(&conn, "src/a.rs").unwrap(),
            EditVerdict::Proceed,
            "unchanged evicted entry proceeds on stat alone"
        );
        fs::write(root.join("src/a.rs"), "changed elsewhere\n").unwrap();
        match cache.eil_check(&conn, "src/a.rs").unwrap() {
            EditVerdict::RejectStale { agent_hash, .. } => {
                assert_eq!(agent_hash, a.hash);
            }
            other => panic!("expected RejectStale, got {other:?}"),
        }
        drop(conn);
        fs::remove_dir_all(&root).ok();
    }
}
