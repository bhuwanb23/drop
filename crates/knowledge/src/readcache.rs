//! Session-scoped file ReadCache (sub-phase 1.6): in-memory contents
//! mirroring the `read_cache` SQLite table, with mtime+size fast
//! staleness checks and SHA-256 verification on the slow path. The
//! session id is caller-supplied (no session lifecycle until Phase 3).

use std::collections::HashMap;
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug)]
pub enum ReadCacheError {
    Io(std::io::Error),
    Db(rusqlite::Error),
    /// Resolved path escapes the project root.
    OutsideRoot(String),
}

impl fmt::Display for ReadCacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "read cache io error: {e}"),
            Self::Db(e) => write!(f, "read cache database error: {e}"),
            Self::OutsideRoot(p) => write!(f, "path escapes project root: {p}"),
        }
    }
}

impl std::error::Error for ReadCacheError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Db(e) => Some(e),
            Self::OutsideRoot(_) => None,
        }
    }
}

impl From<std::io::Error> for ReadCacheError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<rusqlite::Error> for ReadCacheError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Db(e)
    }
}

/// One read result: shared content plus its content hash.
#[derive(Debug, Clone)]
pub struct ReadText {
    pub content: Arc<String>,
    pub hash: String,
}

#[derive(Clone)]
struct CacheEntry {
    content: Option<Arc<String>>,
    hash: String,
    mtime_secs: Option<i64>,
    size: u64,
}

pub struct ReadCache {
    session_id: String,
    root: PathBuf,
    entries: Mutex<HashMap<PathBuf, CacheEntry>>,
    disk_reads: Mutex<usize>,
}

fn sha256_hex(content: &str) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(content.as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn mtime_secs(meta: &std::fs::Metadata) -> Option<i64> {
    meta.modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs() as i64)
}

impl ReadCache {
    /// Open the cache for `session_id` rooted at `root`: ensures the
    /// `sessions` row exists (FK target), loads this session's
    /// `read_cache` metadata (contents are hash-verified lazily on use).
    pub fn new(
        conn: &rusqlite::Connection,
        session_id: &str,
        root: &Path,
    ) -> Result<Self, ReadCacheError> {
        let now = now_secs();
        conn.execute(
            "INSERT OR IGNORE INTO sessions
                 (session_id, task_description, status, phase, project_root, created_at, updated_at)
             VALUES (?1, 'agent read cache', 'RUNNING', 'ORIENT', ?2, ?3, ?3)",
            rusqlite::params![session_id, root.display().to_string(), now],
        )?;
        let canonical_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        let mut entries: HashMap<PathBuf, CacheEntry> = HashMap::new();
        {
            let mut stmt = conn.prepare(
                "SELECT file_path, content_hash FROM read_cache
                 WHERE session_id = ?1",
            )?;
            let rows = stmt.query_map(rusqlite::params![session_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (path, hash) = row?;
                entries.insert(
                    PathBuf::from(path),
                    CacheEntry {
                        content: None,
                        hash,
                        mtime_secs: None,
                        size: 0,
                    },
                );
            }
        }
        Ok(Self {
            session_id: session_id.to_string(),
            root: canonical_root,
            entries: Mutex::new(entries),
            disk_reads: Mutex::new(0),
        })
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Number of times content was actually read from disk (cache misses).
    pub fn disk_reads(&self) -> usize {
        self.disk_reads.lock().map_or(0, |n| *n)
    }

    /// Number of tracked files (in-memory entries for this session).
    pub fn cached_len(&self) -> usize {
        self.entries.lock().map_or(0, |e| e.len())
    }

    /// Resolve `rel_path` lexically under the root; rejects escapes.
    /// Returns (cache key = root-relative path, absolute path).
    fn resolve(&self, rel_path: &str) -> Result<(PathBuf, PathBuf), ReadCacheError> {
        let joined = if Path::new(rel_path).is_absolute() {
            PathBuf::from(rel_path)
        } else {
            self.root.join(rel_path)
        };
        let mut normalized = PathBuf::new();
        for comp in joined.components() {
            match comp {
                Component::RootDir => normalized.push("/"),
                Component::Prefix(p) => normalized.push(p.as_os_str()),
                Component::CurDir => {}
                Component::ParentDir => {
                    normalized.pop();
                }
                Component::Normal(os) => normalized.push(os),
            }
        }
        if !normalized.starts_with(&self.root) {
            return Err(ReadCacheError::OutsideRoot(rel_path.to_string()));
        }
        let key = normalized
            .strip_prefix(&self.root)
            .map(Path::to_path_buf)
            .unwrap_or_else(|_| normalized.clone());
        Ok((key, normalized))
    }

    fn persist(&self, conn: &rusqlite::Connection, key: &Path, hash: &str, line_count: usize) {
        let key_str = key.to_string_lossy().replace('\\', "/");
        let result = conn.execute(
            "INSERT INTO read_cache (file_path, content_hash, last_read_at, session_id, line_count)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(file_path) DO UPDATE SET
                content_hash = excluded.content_hash,
                last_read_at = excluded.last_read_at,
                session_id = excluded.session_id,
                line_count = excluded.line_count",
            rusqlite::params![
                key_str,
                hash,
                now_secs(),
                self.session_id,
                line_count as i64
            ],
        );
        if let Err(e) = result {
            log::warn!("read cache persist failed for {key_str}: {e}");
        }
    }

    /// Read a file's text through the cache. Fast path: cached content
    /// with unchanged mtime+size. Slow path: read + SHA-256 compare
    /// (matching hash refreshes metadata; differing hash replaces).
    pub fn read_text(
        &self,
        conn: &rusqlite::Connection,
        rel_path: &str,
    ) -> Result<ReadText, ReadCacheError> {
        let (key, abs) = self.resolve(rel_path)?;
        let meta = std::fs::metadata(&abs)?;
        let mtime = mtime_secs(&meta);
        let size = meta.len();
        let known: Option<CacheEntry> = self
            .entries
            .lock()
            .ok()
            .and_then(|entries| entries.get(&key).cloned());
        if let Some(entry) = &known {
            if let (Some(content), Some(m)) = (&entry.content, entry.mtime_secs) {
                if m == mtime.unwrap_or(i64::MIN) && entry.size == size {
                    return Ok(ReadText {
                        content: content.clone(),
                        hash: entry.hash.clone(),
                    });
                }
            }
        }
        let content_str = std::fs::read_to_string(&abs)?;
        if let Ok(mut n) = self.disk_reads.lock() {
            *n += 1;
        }
        let hash = sha256_hex(&content_str);
        let line_count = content_str.lines().count();
        let arc = Arc::new(content_str);
        if let Ok(mut entries) = self.entries.lock() {
            entries.insert(
                key.clone(),
                CacheEntry {
                    content: Some(arc.clone()),
                    hash: hash.clone(),
                    mtime_secs: mtime,
                    size,
                },
            );
        }
        // Hash unchanged → this refreshes last_read_at/metadata only;
        // changed → replaces the stored hash (same upsert).
        let _ = known;
        self.persist(conn, &key, &hash, line_count);
        Ok(ReadText { content: arc, hash })
    }

    /// Read a file's lines through the cache.
    pub fn lines(
        &self,
        conn: &rusqlite::Connection,
        rel_path: &str,
    ) -> Result<Vec<String>, ReadCacheError> {
        let text = self.read_text(conn, rel_path)?;
        Ok(text.content.lines().map(|l| l.to_string()).collect())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::read_tools::get_file;
    use std::fs;

    fn setup(tag: &str, content: &str) -> (PathBuf, rusqlite::Connection) {
        let nanos = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "agent-readcache-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/lib.rs"), content).unwrap();
        let conn = agent_core::db::open(&root.join("index.db")).unwrap();
        conn.execute(
            "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type,
                 file_path, line_start, line_end, language, signature, body_hash,
                 doc_comment, indexed_at, git_commit)
             VALUES ('v1', 'validate', 'crate::validate', 'Function', 'src/lib.rs',
                     1, 3, 'rust', 'pub fn validate(token: &str) -> bool',
                     'h', NULL, 0, 'test')",
            [],
        )
        .unwrap();
        (root, conn)
    }

    /// Guide test 7 — ReadCache hit avoids disk; modification detected;
    /// DB-loaded entries re-verify; containment enforced.
    #[test]
    fn readcache_hit_staleness_and_persistence() {
        let v1 = "pub fn validate(token: &str) -> bool {\n    !token.is_empty()\n}\n";
        let (root, conn) = setup("hit7", v1);
        let cache = ReadCache::new(&conn, "sess-7", &root).unwrap();

        let first = get_file(&conn, &cache, "src/lib.rs", false, None, 5000).unwrap();
        assert_eq!(first.content_returned, "summary");
        assert!(first.content.contains("Entity signatures in this file"));
        assert!(first.content.contains("pub fn validate"));
        assert_eq!(cache.disk_reads(), 1);
        let persisted: i64 = conn
            .query_row("SELECT COUNT(*) FROM read_cache", [], |r| r.get(0))
            .unwrap();
        assert_eq!(persisted, 1, "first read must persist a read_cache row");

        let second = get_file(&conn, &cache, "src/lib.rs", false, None, 5000).unwrap();
        assert_eq!(second.content, first.content);
        assert_eq!(second.hash, first.hash);
        assert_eq!(cache.disk_reads(), 1, "second call must not touch disk");

        // Modify (different size → stat check catches it deterministically).
        let v2 = "pub fn validate(token: &str) -> bool {\n    !token.is_empty() && token.len() > 3\n}\n// v2 extra line here\n";
        fs::write(root.join("src/lib.rs"), v2).unwrap();
        let third = get_file(&conn, &cache, "src/lib.rs", true, None, 5000).unwrap();
        assert_eq!(third.content_returned, "full");
        assert_eq!(third.content, v2);
        assert_ne!(third.hash, first.hash);
        assert_eq!(cache.disk_reads(), 2);

        // Fresh instance, same session: DB metadata loaded, content
        // hash-verified on first use.
        let cache2 = ReadCache::new(&conn, "sess-7", &root).unwrap();
        assert!(cache2.cached_len() >= 1);
        let reloaded = get_file(&conn, &cache2, "src/lib.rs", true, None, 5000).unwrap();
        assert_eq!(reloaded.content, v2);
        assert_eq!(reloaded.hash, third.hash);

        // Containment.
        let escape = get_file(&conn, &cache2, "../escape.txt", false, None, 5000);
        assert!(matches!(escape, Err(ReadCacheError::OutsideRoot(_))));
        drop(conn);
        fs::remove_dir_all(&root).ok();
    }
}
