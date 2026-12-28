//! ReadCache store operations (sub-phase 1.9): two-stage
//! stat→hash reads, lazy batch flushing, session restore, and LRU
//! content eviction. Child module of `readcache` — accesses the
//! private fields of [`super::ReadCache`].
//!
//! Staleness lifecycle: a detected change is delivered once via
//! `ReadText.is_stale` with the fresh content, the previous hash is
//! retained (memory-only) for EIL diagnostics, and the entry's
//! `is_stale` flag clears on the next clean access.

use super::{now_secs, CacheEntry, ReadCache, ReadCacheError, ReadText, AUTO_FLUSH_DIRTY};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard};
use std::time::{Instant, UNIX_EPOCH};

/// (mtime secs, mtime nanos, size) for the fast-path comparison.
pub(super) fn stat_of(meta: &std::fs::Metadata) -> (Option<i64>, Option<i64>, u64) {
    let (secs, nanos) = match meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
    {
        Some(d) => (Some(d.as_secs() as i64), Some(d.subsec_nanos() as i64)),
        None => (None, None),
    };
    (secs, nanos, meta.len())
}

fn db_key(key: &Path) -> String {
    key.to_string_lossy().replace('\\', "/")
}

fn string_from_bytes(bytes: Vec<u8>) -> Result<String, ReadCacheError> {
    String::from_utf8(bytes)
        .map_err(|e| ReadCacheError::Io(io::Error::new(io::ErrorKind::InvalidData, e)))
}

/// Evict content (metadata retained) until total held bytes fit the
/// budget: stale entries first, then least-recently-accessed,
/// ties broken by path for determinism.
fn evict_to_budget(entries: &mut HashMap<PathBuf, CacheEntry>, budget: u64) {
    let mut total: u64 = entries
        .values()
        .filter_map(|e| e.content.as_ref())
        .map(|c| c.len() as u64)
        .sum();
    if total <= budget {
        return;
    }
    let mut victims: Vec<(PathBuf, bool, Instant)> = entries
        .iter()
        .filter(|(_, e)| e.content.is_some())
        .map(|(k, e)| (k.clone(), e.is_stale, e.last_access))
        .collect();
    victims.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.0.cmp(&b.0))
    });
    for (key, _, _) in victims {
        if total <= budget {
            break;
        }
        if let Some(entry) = entries.get_mut(&key) {
            if let Some(content) = entry.content.take() {
                total = total.saturating_sub(content.len() as u64);
            }
        }
    }
}

impl ReadCache {
    fn lock_entries(&self) -> MutexGuard<'_, HashMap<PathBuf, CacheEntry>> {
        match self.entries.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    /// Read a file's text through the cache.
    ///
    /// Stage 1 (stat): mtime secs+nanos+size match → serve cached
    /// content (clears a pending stale flag, delivering it once).
    /// Stage 2 (hash): raw-bytes SHA-256 matches the entry → refresh
    /// stat, serve cached; mismatch → replace content, retain the
    /// old hash as `previous_hash`, flag stale. Deleted files return
    /// `Io(NotFound)` and leave the entry stale with no content.
    /// The entries lock is held across check+read+insert so
    /// concurrent readers of one file cause exactly one disk read.
    pub fn read_text(
        &self,
        conn: &rusqlite::Connection,
        rel_path: &str,
    ) -> Result<ReadText, ReadCacheError> {
        let (key, abs) = self.resolve(rel_path)?;
        let meta = match std::fs::metadata(&abs) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let mut entries = self.lock_entries();
                if let Some(entry) = entries.get_mut(&key) {
                    entry.is_stale = true;
                    entry.content = None;
                    entry.dirty = true;
                }
                return Err(ReadCacheError::Io(e));
            }
            Err(e) => return Err(ReadCacheError::Io(e)),
        };
        let (secs, nanos, size) = stat_of(&meta);

        let (result, need_flush) = {
            let mut entries = self.lock_entries();

            // Stage 1 — stat hit.
            let hit_content = entries.get(&key).and_then(|e| {
                if e.stat_mtime_secs == secs && e.stat_mtime_nanos == nanos && e.stat_size == size {
                    e.content.clone()
                } else {
                    None
                }
            });
            if let Some(content) = hit_content {
                if let Some(entry) = entries.get_mut(&key) {
                    entry.last_access = Instant::now();
                    let stale_now = entry.is_stale;
                    entry.is_stale = false;
                    let hash = entry.hash.clone();
                    return Ok(ReadText {
                        content,
                        hash,
                        is_stale: stale_now,
                    });
                }
            }

            // Stage 2 — read raw bytes, compare hashes (parity with
            // the indexer's detector::file_hash).
            let bytes = match std::fs::read(&abs) {
                Ok(b) => b,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    if let Some(entry) = entries.get_mut(&key) {
                        entry.is_stale = true;
                        entry.content = None;
                        entry.dirty = true;
                    }
                    return Err(ReadCacheError::Io(e));
                }
                Err(e) => return Err(ReadCacheError::Io(e)),
            };
            if let Ok(mut n) = self.disk_reads.lock() {
                *n += 1;
            }
            let hash = crate::detector::file_hash(&bytes);

            // Hash hit — stat moved (e.g. touch) but content is the
            // same: refresh stat, serve cached content.
            if entries.get(&key).is_some_and(|e| e.hash == hash) {
                let mut new_content: Option<Arc<String>> = None;
                let mut line_count = 0;
                if let Some(entry) = entries.get(&key) {
                    if entry.content.is_none() {
                        // Clone: `bytes` is still needed by the
                        // mismatch path below if conversion fails to
                        // produce a served entry.
                        let s = string_from_bytes(bytes.clone())?;
                        line_count = s.lines().count();
                        new_content = Some(Arc::new(s));
                    }
                }
                let served: Option<(Arc<String>, String)> =
                    if let Some(entry) = entries.get_mut(&key) {
                        entry.stat_mtime_secs = secs;
                        entry.stat_mtime_nanos = nanos;
                        entry.stat_size = size;
                        entry.last_access = Instant::now();
                        entry.is_stale = false;
                        entry.dirty = true;
                        if let Some(content) = new_content {
                            entry.line_count = line_count;
                            entry.content = Some(content);
                        }
                        entry.content.clone().map(|c| (c, entry.hash.clone()))
                    } else {
                        None
                    };
                if let Some((content, hash)) = served {
                    evict_to_budget(&mut entries, self.max_memory_bytes);
                    return Ok(ReadText {
                        content,
                        hash,
                        is_stale: false,
                    });
                }
            }

            // Mismatch or first read — replace the entry.
            let previous = entries.get(&key).map(|e| e.hash.clone());
            let content_str = string_from_bytes(bytes)?;
            let line_count = content_str.lines().count();
            let arc = Arc::new(content_str);
            entries.insert(
                key.clone(),
                CacheEntry {
                    content: Some(arc.clone()),
                    hash: hash.clone(),
                    previous_hash: previous.clone(),
                    stat_mtime_secs: secs,
                    stat_mtime_nanos: nanos,
                    stat_size: size,
                    line_count,
                    // Delivered once via ReadText below; the stored
                    // content is current, so the entry flag stays
                    // clear. (Watcher/restore/deletion marks set it.)
                    is_stale: false,
                    last_access: Instant::now(),
                    dirty: true,
                },
            );
            evict_to_budget(&mut entries, self.max_memory_bytes);
            let dirty = entries.values().filter(|e| e.dirty).count();
            (
                ReadText {
                    content: arc,
                    hash,
                    is_stale: previous.is_some(),
                },
                dirty >= AUTO_FLUSH_DIRTY,
            )
        };

        if need_flush {
            if let Err(e) = self.flush(conn) {
                log::warn!("read cache auto-flush failed: {e}");
            }
        }
        Ok(result)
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

    /// Persist all dirty entries in one transaction (schema v9
    /// columns). Cheap no-op when nothing is dirty. On failure the
    /// dirty flags are restored so a later flush can retry.
    pub fn flush(&self, conn: &rusqlite::Connection) -> Result<(), ReadCacheError> {
        struct Row {
            path: PathBuf,
            key: String,
            hash: String,
            line_count: usize,
            secs: Option<i64>,
            nanos: Option<i64>,
            size: u64,
            is_stale: bool,
        }
        let (rows, at) = {
            let mut entries = self.lock_entries();
            let rows: Vec<Row> = entries
                .iter()
                .filter(|(_, e)| e.dirty)
                .map(|(k, e)| Row {
                    path: k.clone(),
                    key: db_key(k),
                    hash: e.hash.clone(),
                    line_count: e.line_count,
                    secs: e.stat_mtime_secs,
                    nanos: e.stat_mtime_nanos,
                    size: e.stat_size,
                    is_stale: e.is_stale,
                })
                .collect();
            for entry in entries.values_mut() {
                entry.dirty = false;
            }
            (rows, now_secs())
        };
        if rows.is_empty() {
            return Ok(());
        }
        let tx = conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO read_cache (file_path, content_hash, last_read_at, session_id,
                     line_count, stat_mtime_secs, stat_mtime_nanos, stat_size, is_stale)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(file_path) DO UPDATE SET
                    content_hash = excluded.content_hash,
                    last_read_at = excluded.last_read_at,
                    session_id = excluded.session_id,
                    line_count = excluded.line_count,
                    stat_mtime_secs = excluded.stat_mtime_secs,
                    stat_mtime_nanos = excluded.stat_mtime_nanos,
                    stat_size = excluded.stat_size,
                    is_stale = excluded.is_stale",
            )?;
            for row in &rows {
                stmt.execute(rusqlite::params![
                    row.key,
                    row.hash,
                    at,
                    self.session_id,
                    row.line_count as i64,
                    row.secs,
                    row.nanos,
                    i64::try_from(row.size).unwrap_or(i64::MAX),
                    i64::from(row.is_stale),
                ])?;
            }
        }
        match tx.commit() {
            Ok(()) => Ok(()),
            Err(e) => {
                let mut entries = self.lock_entries();
                for row in &rows {
                    if let Some(entry) = entries.get_mut(&row.path) {
                        entry.dirty = true;
                    }
                }
                Err(ReadCacheError::Db(e))
            }
        }
    }

    /// Load this session's `read_cache` rows (content = None) and
    /// stat-verify each: stat mismatch or unreadable → stale (and
    /// dirty, so the next flush persists the flag).
    pub fn restore(&self, conn: &rusqlite::Connection) -> Result<(), ReadCacheError> {
        let mut loaded: Vec<(PathBuf, CacheEntry)> = Vec::new();
        {
            let mut stmt = conn.prepare(
                "SELECT file_path, content_hash, line_count, stat_mtime_secs,
                        stat_mtime_nanos, stat_size, is_stale
                 FROM read_cache WHERE session_id = ?1",
            )?;
            let rows = stmt.query_map(rusqlite::params![self.session_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                    r.get::<_, i64>(6)?,
                ))
            })?;
            for row in rows {
                let (path, hash, lines, secs, nanos, size, stale) = row?;
                loaded.push((
                    PathBuf::from(path),
                    CacheEntry {
                        content: None,
                        hash,
                        previous_hash: None,
                        stat_mtime_secs: secs,
                        stat_mtime_nanos: nanos,
                        stat_size: size.map_or(0, |v| v.max(0) as u64),
                        line_count: lines.max(0) as usize,
                        is_stale: stale != 0,
                        last_access: Instant::now(),
                        dirty: false,
                    },
                ));
            }
        }
        let mut entries = self.lock_entries();
        for (key, mut entry) in loaded {
            match std::fs::metadata(self.root.join(&key)) {
                Ok(meta) => {
                    let (secs, nanos, size) = stat_of(&meta);
                    if entry.stat_mtime_secs != secs
                        || entry.stat_mtime_nanos != nanos
                        || entry.stat_size != size
                    {
                        entry.is_stale = true;
                        entry.dirty = true;
                    }
                }
                Err(_) => {
                    entry.is_stale = true;
                    entry.dirty = true;
                }
            }
            entries.insert(key, entry);
        }
        Ok(())
    }
}
