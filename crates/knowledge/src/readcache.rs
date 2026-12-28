//! Session-scoped file ReadCache (sub-phases 1.6 + 1.9): in-memory
//! contents mirroring the `read_cache` SQLite table (schema v9), with
//! two-stage staleness — a stat fast path (mtime secs+nanos + size),
//! then a raw-bytes SHA-256 verification — lazy batch flushing, LRU
//! content eviction, session restore/cleanup, and (in child modules)
//! the EIL Stage-1 check and the `notify`-based watcher.
//!
//! The session id is caller-supplied (no session lifecycle until
//! Phase 3). Read/flush/restore/LRU live in `readcache/store.rs`
//! (child module: private-field access, ≤400-line rule).

mod eil;
mod status;
mod store;
mod watch;

pub use watch::{process_events, start_watcher, Debouncer, WatchEvent, WatchHandle};

pub use eil::EditVerdict;
pub use status::{status_snapshot, ReadCacheStatus};

use std::collections::HashMap;
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const DEFAULT_MAX_MEMORY_BYTES: u64 = 50 * 1024 * 1024;
const AUTO_FLUSH_DIRTY: usize = 32;

#[derive(Debug)]
pub enum ReadCacheError {
    Io(std::io::Error),
    Db(rusqlite::Error),
    /// Resolved path escapes the project root.
    OutsideRoot(String),
    /// Filesystem watcher (notify) failure.
    Watch(String),
}

impl fmt::Display for ReadCacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "read cache io error: {e}"),
            Self::Db(e) => write!(f, "read cache database error: {e}"),
            Self::OutsideRoot(p) => write!(f, "path escapes project root: {p}"),
            Self::Watch(e) => write!(f, "read cache watcher error: {e}"),
        }
    }
}

impl std::error::Error for ReadCacheError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Db(e) => Some(e),
            Self::OutsideRoot(_) | Self::Watch(_) => None,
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

/// One read result: shared content, its content hash, and whether
/// this read detected that the file changed since it was last seen
/// (delivered once; cleared on the next clean access).
#[derive(Debug, Clone)]
pub struct ReadText {
    pub content: Arc<String>,
    pub hash: String,
    pub is_stale: bool,
}

#[derive(Clone)]
struct CacheEntry {
    content: Option<Arc<String>>,
    hash: String,
    /// Hash before the latest detected change (EIL diagnostics);
    /// memory-only, never persisted.
    previous_hash: Option<String>,
    stat_mtime_secs: Option<i64>,
    stat_mtime_nanos: Option<i64>,
    stat_size: u64,
    line_count: usize,
    is_stale: bool,
    last_access: Instant,
    dirty: bool,
}

pub struct ReadCache {
    session_id: String,
    root: PathBuf,
    entries: Mutex<HashMap<PathBuf, CacheEntry>>,
    disk_reads: Mutex<usize>,
    max_memory_bytes: u64,
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl ReadCache {
    /// Open the cache for `session_id` rooted at `root`: ensures the
    /// `sessions` row exists (FK target), cleans up other sessions'
    /// stale rows and rows older than 7 days, then restores this
    /// session's rows (contents verified lazily on first read).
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
        conn.execute(
            "DELETE FROM read_cache WHERE session_id != ?1 AND is_stale != 0",
            rusqlite::params![session_id],
        )?;
        conn.execute(
            "DELETE FROM read_cache WHERE last_read_at < ?1",
            rusqlite::params![now - 7 * 24 * 3600],
        )?;
        let cache = Self {
            session_id: session_id.to_string(),
            root: canonical_root,
            entries: Mutex::new(HashMap::new()),
            disk_reads: Mutex::new(0),
            max_memory_bytes: DEFAULT_MAX_MEMORY_BYTES,
        };
        cache.restore(conn)?;
        Ok(cache)
    }

    /// Builder: cap total cached content bytes (metadata retained
    /// after eviction). Default 50 MiB.
    pub fn with_max_memory_mb(mut self, mb: u32) -> Self {
        self.max_memory_bytes = u64::from(mb) * 1024 * 1024;
        self
    }

    /// Builder: byte-exact budget (tests/diagnostics).
    pub fn with_max_memory_bytes(mut self, bytes: u64) -> Self {
        self.max_memory_bytes = bytes;
        self
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Number of times content was actually read from disk.
    pub fn disk_reads(&self) -> usize {
        self.disk_reads.lock().map_or(0, |n| *n)
    }

    /// Number of tracked files (in-memory entries for this session).
    pub fn cached_len(&self) -> usize {
        self.entries.lock().map_or(0, |e| e.len())
    }

    /// Sum of tracked file sizes (`stat_size`), the on-disk mirror
    /// of memory usage reported by `status_snapshot`.
    pub fn memory_bytes(&self) -> u64 {
        match self.entries.lock() {
            Ok(entries) => entries.values().map(|e| e.stat_size).sum(),
            Err(_) => 0,
        }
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

    /// Root-relative cache key for a watcher-supplied path: absolute
    /// paths under the root are stripped; others pass through.
    fn key_of(&self, path: &Path) -> PathBuf {
        if path.is_absolute() {
            path.strip_prefix(&self.root)
                .map(Path::to_path_buf)
                .unwrap_or_else(|_| path.to_path_buf())
        } else {
            path.to_path_buf()
        }
    }

    fn with_entry<R>(&self, rel_path: &str, f: impl FnOnce(&CacheEntry) -> R) -> Option<R> {
        let (key, _) = self.resolve(rel_path).ok()?;
        let entries = self.entries.lock().ok()?;
        entries.get(&key).map(f)
    }

    /// Whether the file is tracked (metadata retained) in this cache.
    pub fn is_tracked(&self, rel_path: &str) -> bool {
        self.with_entry(rel_path, |_| ()).is_some()
    }

    /// Whether content bytes are currently held (LRU may evict them
    /// while retaining metadata).
    pub fn has_content(&self, rel_path: &str) -> bool {
        self.with_entry(rel_path, |e| e.content.is_some())
            .unwrap_or(false)
    }

    /// Whether the entry is flagged stale (changed on disk or via
    /// watcher) and not yet re-verified by a clean access.
    pub fn entry_is_stale(&self, rel_path: &str) -> bool {
        self.with_entry(rel_path, |e| e.is_stale).unwrap_or(false)
    }

    /// The hash from the last read of this file, if tracked.
    pub fn entry_hash(&self, rel_path: &str) -> Option<String> {
        self.with_entry(rel_path, |e| e.hash.clone())
    }

    /// The hash before the latest detected change, if any.
    pub fn previous_hash(&self, rel_path: &str) -> Option<String> {
        self.with_entry(rel_path, |e| e.previous_hash.clone())
            .flatten()
    }

    /// When this entry was last accessed (LRU recency).
    pub fn last_accessed_at(&self, rel_path: &str) -> Option<Instant> {
        self.with_entry(rel_path, |e| e.last_access)
    }

    /// Flag an entry stale (watcher invalidation). Unknown keys are
    /// ignored — the next read treats them as a first read.
    pub fn mark_stale(&self, rel: &Path) {
        let key = self.key_of(rel);
        if let Ok(mut entries) = self.entries.lock() {
            if let Some(entry) = entries.get_mut(&key) {
                entry.is_stale = true;
                entry.dirty = true;
            }
        }
    }

    /// Flag an entry stale and drop its content (deletion/rename-from).
    pub fn mark_deleted(&self, rel: &Path) {
        let key = self.key_of(rel);
        if let Ok(mut entries) = self.entries.lock() {
            if let Some(entry) = entries.get_mut(&key) {
                entry.is_stale = true;
                entry.content = None;
                entry.dirty = true;
            }
        }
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

    /// Guide test 7 (1.6) — cache hit avoids disk; modification
    /// detected; DB-loaded entries re-verify; containment enforced.
    /// Adapted for 1.9 lazy flushing: the row appears only at flush.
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
        assert_eq!(persisted, 0, "lazy flush: no row before flush()");
        cache.flush(&conn).unwrap();
        let persisted: i64 = conn
            .query_row("SELECT COUNT(*) FROM read_cache", [], |r| r.get(0))
            .unwrap();
        assert_eq!(persisted, 1, "flush() must persist a read_cache row");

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

        // Fresh instance, same session: DB metadata loaded (v1 hash —
        // the v2 change was dirty and never flushed), content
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
