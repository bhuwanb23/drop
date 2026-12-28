//! Filesystem watcher (sub-phase 1.9): a `notify` watcher thread
//! drains precise events into a per-path debouncer (flush after the
//! idle window, latest event per path wins), invalidates ReadCache
//! entries immediately, and forwards debounced [`WatchEvent`]s over
//! an `std::sync::mpsc` channel. [`process_events`] applies a batch:
//! invalidation always; the reindex queue excludes metadata-only
//! changes, non-indexable extensions, and `.git`/`.agent`/`target`/
//! `node_modules` trees (invalidation still applies there).
//! No async pipeline — the caller drains the queue synchronously
//! via `coordinator::drain_reindex_queue`.

use super::{ReadCache, ReadCacheError};
use notify::event::{CreateKind, MetadataKind, ModifyKind, RemoveKind, RenameMode};
use notify::{EventKind, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// One debounced watcher event. Paths are as reported by notify
/// (absolute, watcher-root-prefixed); `process_events` converts
/// them to root-relative queue entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchEvent {
    FileChanged { path: PathBuf, metadata_only: bool },
    FileCreated { path: PathBuf },
    FileDeleted { path: PathBuf },
    FileRenamed { from: PathBuf, to: PathBuf },
}

impl WatchEvent {
    /// Debounce/invalidation key: the path whose cache entry the
    /// event primarily invalidates (rename source).
    pub fn key(&self) -> PathBuf {
        match self {
            Self::FileChanged { path, .. }
            | Self::FileCreated { path }
            | Self::FileDeleted { path } => path.clone(),
            Self::FileRenamed { from, .. } => from.clone(),
        }
    }
}

/// Per-path debouncer: the latest event per path wins; an entry is
/// ready once it has been idle for `window`.
pub struct Debouncer {
    window: Duration,
    pending: HashMap<PathBuf, (Instant, WatchEvent)>,
}

impl Debouncer {
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            pending: HashMap::new(),
        }
    }

    pub fn push(&mut self, event: WatchEvent, now: Instant) {
        self.pending.insert(event.key(), (now, event));
    }

    /// Drain entries idle at least `window`, oldest first.
    pub fn flush_ready(&mut self, now: Instant) -> Vec<WatchEvent> {
        let keys: Vec<PathBuf> = self
            .pending
            .iter()
            .filter(|(_, (at, _))| now.duration_since(*at) >= self.window)
            .map(|(k, _)| k.clone())
            .collect();
        let mut ready: Vec<(Instant, WatchEvent)> = Vec::new();
        for key in keys {
            if let Some((at, event)) = self.pending.remove(&key) {
                ready.push((at, event));
            }
        }
        ready.sort_by_key(|(at, _)| *at);
        ready.into_iter().map(|(_, event)| event).collect()
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }
}

/// Map a precise notify event to zero or more watch events.
/// Access/permissions/folder events are ignored.
fn map_event(event: &notify::Event) -> Vec<WatchEvent> {
    let mut out = Vec::new();
    match event.kind {
        EventKind::Create(CreateKind::File | CreateKind::Any) => {
            out.extend(
                event
                    .paths
                    .iter()
                    .map(|p| WatchEvent::FileCreated { path: p.clone() }),
            );
        }
        EventKind::Modify(ModifyKind::Data(_)) => {
            out.extend(event.paths.iter().map(|p| WatchEvent::FileChanged {
                path: p.clone(),
                metadata_only: false,
            }));
        }
        EventKind::Modify(ModifyKind::Metadata(MetadataKind::WriteTime)) => {
            out.extend(event.paths.iter().map(|p| WatchEvent::FileChanged {
                path: p.clone(),
                metadata_only: true,
            }));
        }
        EventKind::Modify(ModifyKind::Name(RenameMode::Both)) => {
            if event.paths.len() >= 2 {
                out.push(WatchEvent::FileRenamed {
                    from: event.paths[0].clone(),
                    to: event.paths[1].clone(),
                });
            }
        }
        EventKind::Modify(ModifyKind::Name(RenameMode::To)) => {
            out.extend(
                event
                    .paths
                    .iter()
                    .map(|p| WatchEvent::FileCreated { path: p.clone() }),
            );
        }
        EventKind::Modify(ModifyKind::Name(RenameMode::From)) => {
            out.extend(
                event
                    .paths
                    .iter()
                    .map(|p| WatchEvent::FileDeleted { path: p.clone() }),
            );
        }
        EventKind::Modify(ModifyKind::Name(RenameMode::Any)) => {
            out.extend(event.paths.iter().map(|p| WatchEvent::FileChanged {
                path: p.clone(),
                metadata_only: false,
            }));
        }
        EventKind::Remove(RemoveKind::File | RemoveKind::Any) => {
            out.extend(
                event
                    .paths
                    .iter()
                    .map(|p| WatchEvent::FileDeleted { path: p.clone() }),
            );
        }
        _ => {}
    }
    out
}

/// Handle to the watcher thread: counters plus cooperative stop.
pub struct WatchHandle {
    stop: Arc<AtomicBool>,
    processed: Arc<AtomicU64>,
    last: Arc<Mutex<Option<(Instant, PathBuf)>>>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl WatchHandle {
    /// Debounced events forwarded to the channel so far.
    pub fn events_processed(&self) -> u64 {
        self.processed.load(Ordering::Relaxed)
    }

    /// (when, path) of the most recently forwarded event.
    pub fn last_event(&self) -> Option<(Instant, PathBuf)> {
        self.last.lock().ok().and_then(|g| g.clone())
    }

    /// Signal stop and join the watcher thread.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for WatchHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Start watching `root` recursively. The thread debounces events,
/// invalidates cache entries as they flush (stale marking is
/// immediate), forwards [`WatchEvent`]s on the returned channel,
/// and counts them on the [`WatchHandle`]. Backend creation errors
/// surface as [`ReadCacheError::Watch`].
pub fn start_watcher(
    cache: Arc<ReadCache>,
    root: PathBuf,
    debounce: Duration,
) -> Result<(WatchHandle, mpsc::Receiver<WatchEvent>), ReadCacheError> {
    let (raw_tx, raw_rx) = mpsc::channel::<notify::Result<notify::Event>>();
    let mut watcher =
        notify::recommended_watcher(raw_tx).map_err(|e| ReadCacheError::Watch(e.to_string()))?;
    watcher
        .watch(&root, RecursiveMode::Recursive)
        .map_err(|e| ReadCacheError::Watch(e.to_string()))?;

    let (out_tx, out_rx) = mpsc::channel::<WatchEvent>();
    let stop = Arc::new(AtomicBool::new(false));
    let processed = Arc::new(AtomicU64::new(0));
    let last: Arc<Mutex<Option<(Instant, PathBuf)>>> = Arc::new(Mutex::new(None));

    let thread = {
        let stop = Arc::clone(&stop);
        let processed = Arc::clone(&processed);
        let last = Arc::clone(&last);
        std::thread::spawn(move || {
            let _watcher = watcher; // must outlive the thread
            let mut debouncer = Debouncer::new(debounce);
            loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                match raw_rx.recv_timeout(Duration::from_millis(25)) {
                    Ok(Ok(event)) => {
                        let now = Instant::now();
                        for mapped in map_event(&event) {
                            debouncer.push(mapped, now);
                        }
                    }
                    Ok(Err(e)) => log::warn!("readcache watcher error: {e}"),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
                for event in debouncer.flush_ready(Instant::now()) {
                    match &event {
                        WatchEvent::FileChanged { path, .. } => cache.mark_stale(path),
                        WatchEvent::FileDeleted { path } => cache.mark_deleted(path),
                        WatchEvent::FileRenamed { from, .. } => cache.mark_deleted(from),
                        WatchEvent::FileCreated { .. } => {}
                    }
                    processed.fetch_add(1, Ordering::Relaxed);
                    if let Ok(mut slot) = last.lock() {
                        *slot = Some((Instant::now(), event.key()));
                    }
                    if out_tx.send(event).is_err() {
                        return; // receiver gone — nothing left to feed
                    }
                }
            }
        })
    };

    Ok((
        WatchHandle {
            stop,
            processed,
            last,
            join: Some(thread),
        },
        out_rx,
    ))
}

const EXCLUDED_DIRS: [&str; 4] = [".git", ".agent", "target", "node_modules"];

fn is_excluded(path: &Path) -> bool {
    path.components().any(|c| match c {
        Component::Normal(os) => EXCLUDED_DIRS
            .iter()
            .any(|d| os.to_str().is_some_and(|s| s == *d)),
        _ => false,
    })
}

fn is_indexable(path: &Path) -> bool {
    crate::read_tools::language_for_path(&path.to_string_lossy()) != "unknown"
}

fn relative_key(root: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.strip_prefix(root)
            .map(Path::to_path_buf)
            .unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    }
}

/// Apply a batch of events to the cache and return the deduped,
/// root-relative reindex queue. Invalidation always applies;
/// queueing skips metadata-only changes, non-indexable files, and
/// excluded trees. Renames invalidate the source, drop its content,
/// queue BOTH paths, and deliberately do not cache the new path
/// (the reindex drain picks it up).
pub fn process_events(cache: &ReadCache, events: Vec<WatchEvent>) -> Vec<PathBuf> {
    let root = cache.root().to_path_buf();
    let mut queue: Vec<PathBuf> = Vec::new();
    let enqueue = |path: &Path, queue: &mut Vec<PathBuf>| {
        let rel = relative_key(&root, path);
        if !queue.contains(&rel) {
            queue.push(rel);
        }
    };
    for event in events {
        match event {
            WatchEvent::FileChanged {
                path,
                metadata_only,
            } => {
                cache.mark_stale(&path);
                if !metadata_only && !is_excluded(&path) && is_indexable(&path) {
                    enqueue(&path, &mut queue);
                }
            }
            WatchEvent::FileCreated { path } => {
                if !is_excluded(&path) && is_indexable(&path) {
                    enqueue(&path, &mut queue);
                }
            }
            WatchEvent::FileDeleted { path } => {
                cache.mark_deleted(&path);
                if !is_excluded(&path) {
                    enqueue(&path, &mut queue);
                }
            }
            WatchEvent::FileRenamed { from, to } => {
                cache.mark_deleted(&from);
                if !is_excluded(&from) {
                    enqueue(&from, &mut queue);
                }
                if !is_excluded(&to) {
                    enqueue(&to, &mut queue);
                }
            }
        }
    }
    queue
}
