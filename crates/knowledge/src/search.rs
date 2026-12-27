//! BM25 search service over `code_entities` (sub-phase 1.4).
//!
//! A Tantivy index (`.agent/search_index/`) mirrors the entity table so
//! natural-language queries rank entities by field-boosted BM25
//! (name 5.0, qualified_name 3.0, signature 1.0, doc_comment 0.5) with
//! the code-aware tokenizer from `crate::tokenizer`. SQLite remains the
//! source of truth; the Tantivy index is a derived artifact that is
//! rebuilt automatically when its schema hash differs from the hash
//! stored in `_schema_meta.tantivy_schema_hash`, or when opening it
//! fails (corruption).
//!
//! Updates are synchronous (coordinator calls `populate_full` after a
//! Full reindex and `update_files` after an Incremental one); the
//! future file watcher will call the same `update_files` seam.

use std::fmt;
use std::path::Path;
use std::sync::Mutex;

use agent_core::types::{EntityType, Language};
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use tantivy::collector::TopDocs;
use tantivy::query::{BooleanQuery, Occur, Query, QueryParser, TermQuery};
use tantivy::schema::{
    Document, Facet, Field, IndexRecordOption, NumericOptions, Schema, TextFieldIndexing,
    TextOptions, Value,
};
use tantivy::SnippetGenerator;
use tantivy::{doc, Index, IndexReader, ReloadPolicy, Term};

use crate::tokenizer::CodeTokenizer;

/// Tokenizer name registered in every index instance.
pub const TOKENIZER_NAME: &str = "code";
/// IndexWriter heap (guide: 100 MB).
const WRITER_HEAP_BYTES: usize = 100_000_000;
/// Commit cadence during full population (guide: every 10,000 docs).
const COMMIT_EVERY_DOCS: u64 = 10_000;
/// Cursor batch size for population reads.
const BATCH_SIZE: i64 = 1_000;

#[derive(Debug)]
pub enum SearchError {
    Tantivy(tantivy::TantivyError),
    Io(std::io::Error),
    Db(rusqlite::Error),
    Query(String),
}

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SearchError::Tantivy(e) => write!(f, "tantivy: {e}"),
            SearchError::Io(e) => write!(f, "io: {e}"),
            SearchError::Db(e) => write!(f, "db: {e}"),
            SearchError::Query(m) => write!(f, "query: {m}"),
        }
    }
}

impl std::error::Error for SearchError {}

impl From<tantivy::TantivyError> for SearchError {
    fn from(e: tantivy::TantivyError) -> Self {
        SearchError::Tantivy(e)
    }
}

impl From<std::io::Error> for SearchError {
    fn from(e: std::io::Error) -> Self {
        SearchError::Io(e)
    }
}

impl From<rusqlite::Error> for SearchError {
    fn from(e: rusqlite::Error) -> Self {
        SearchError::Db(e)
    }
}

pub type SearchResult<T> = Result<T, SearchError>;

/// Field handles for the search schema.
#[derive(Debug, Clone)]
pub struct Fields {
    pub entity_id: Field,
    pub name: Field,
    pub qualified_name: Field,
    pub signature: Field,
    pub doc_comment: Field,
    pub entity_type: Field,
    pub language: Field,
    pub file_path: Field,
    pub file_path_index: Field,
    pub is_test: Field,
    pub community_id: Field,
}

fn indexed_text(tokenizer: &str) -> TextOptions {
    TextOptions::default().set_stored().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer(tokenizer)
            .set_index_option(IndexRecordOption::WithFreqsAndPositions),
    )
}

/// Build the Tantivy schema (guide field table).
pub fn build_schema() -> (Schema, Fields) {
    let mut builder = Schema::builder();
    let fields = Fields {
        entity_id: builder.add_text_field("entity_id", TextOptions::default().set_stored()),
        name: builder.add_text_field("name", indexed_text(TOKENIZER_NAME)),
        qualified_name: builder.add_text_field("qualified_name", indexed_text(TOKENIZER_NAME)),
        signature: builder.add_text_field("signature", indexed_text(TOKENIZER_NAME)),
        doc_comment: builder.add_text_field("doc_comment", indexed_text(TOKENIZER_NAME)),
        entity_type: builder
            .add_facet_field("entity_type", tantivy::schema::FacetOptions::default()),
        language: builder.add_facet_field("language", tantivy::schema::FacetOptions::default()),
        file_path: builder.add_text_field("file_path", TextOptions::default().set_stored()),
        file_path_index: builder.add_text_field(
            "file_path_index",
            TextOptions::default().set_indexing_options(
                TextFieldIndexing::default()
                    .set_tokenizer("raw")
                    .set_index_option(IndexRecordOption::Basic),
            ),
        ),
        is_test: builder.add_facet_field("is_test", tantivy::schema::FacetOptions::default()),
        community_id: builder.add_u64_field("community_id", NumericOptions::default().set_stored()),
    };
    (builder.build(), fields)
}

/// Canonical description hashed into the stored schema fingerprint.
/// Any schema/tokenizer/boost-relevant change must bump this string.
const SCHEMA_DESC: &str = "v1|entity_id:stored-text|name:code+stored|qualified_name:code+stored|\
    signature:code+stored|doc_comment:code+stored|entity_type:facet|language:facet|\
    file_path:stored-text|file_path_index:raw-indexed|is_test:facet|community_id:stored-u64";

/// 8-hex-char fingerprint of the current Tantivy schema, stored in
/// `_schema_meta.tantivy_schema_hash` and compared at open time.
pub fn tantivy_schema_hash() -> String {
    let digest = Sha256::digest(SCHEMA_DESC.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    hex[..8].to_string()
}

/// One `code_entities` row, shaped for document building.
struct EntityDocRow {
    entity_id: String,
    name: String,
    qualified_name: String,
    signature: String,
    doc_comment: String,
    entity_type: String,
    language: String,
    file_path: String,
    community_id: Option<i64>,
    is_test: i64,
}

fn map_row(row: &rusqlite::Row<'_>) -> RusqliteResult<EntityDocRow> {
    Ok(EntityDocRow {
        entity_id: row.get(0)?,
        name: row.get(1)?,
        qualified_name: row.get(2)?,
        signature: row.get(3)?,
        doc_comment: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
        entity_type: row.get(5)?,
        language: row.get(6)?,
        file_path: row.get(7)?,
        community_id: row.get(8)?,
        is_test: row.get(9)?,
    })
}

type RusqliteResult<T> = Result<T, rusqlite::Error>;

const DOC_SELECT: &str = "SELECT entity_id, name, qualified_name, signature, doc_comment, \
     entity_type, language, file_path, community_id, is_test FROM code_entities";

fn load_batch(conn: &Connection, after_id: &str) -> SearchResult<Vec<EntityDocRow>> {
    let sql = format!("{DOC_SELECT} WHERE entity_id > ?1 ORDER BY entity_id LIMIT {BATCH_SIZE}");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![after_id], map_row)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

fn load_by_file(conn: &Connection, file: &str) -> SearchResult<Vec<EntityDocRow>> {
    let sql = format!("{DOC_SELECT} WHERE file_path = ?1 ORDER BY entity_id");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![file], map_row)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// BM25 search service. The Tantivy `IndexWriter` is created per
/// write operation under a mutex (tantivy 0.21's writer is consumed
/// by `wait_merging_threads`, so it cannot be stored long-term);
/// searches go through a commit-reloading reader and never block.
pub struct SearchService {
    index: Index,
    fields: Fields,
    write_lock: Mutex<()>,
    reader: IndexReader,
}

impl SearchService {
    /// Open the index at `dir`, creating/rebuilding it when the stored
    /// schema hash mismatches or the directory is missing/corrupt.
    /// Returns `(service, rebuilt)` — `rebuilt` means the index is
    /// empty and the caller must populate it. The new schema hash is
    /// persisted to `_schema_meta` whenever a fresh index is created.
    pub fn open_or_create(dir: &Path, conn: &Connection) -> SearchResult<(Self, bool)> {
        let want_hash = tantivy_schema_hash();
        let stored_hash: Option<String> = conn
            .query_row(
                "SELECT tantivy_schema_hash FROM _schema_meta WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .ok()
            .flatten();
        let dir_exists = dir.is_dir();

        let mut existing: Option<Index> = None;
        if dir_exists && stored_hash.as_deref() == Some(want_hash.as_str()) {
            match Index::open_in_dir(dir) {
                Ok(index) => existing = Some(index),
                Err(e) => {
                    log::warn!(
                        "search index at {} failed to open ({e}); rebuilding",
                        dir.display()
                    );
                    std::fs::remove_dir_all(dir)?;
                }
            }
        } else if dir_exists {
            // Schema changed (or first build into a stale dir): rebuild.
            std::fs::remove_dir_all(dir)?;
        }

        let (index, rebuilt) = match existing {
            Some(index) => (index, false),
            None => {
                std::fs::create_dir_all(dir)?;
                let (schema, _) = build_schema();
                (Index::create_in_dir(dir, schema)?, true)
            }
        };
        index.tokenizers().register(TOKENIZER_NAME, CodeTokenizer);

        if rebuilt {
            conn.execute(
                "UPDATE _schema_meta SET tantivy_schema_hash = ?1 WHERE id = 1",
                params![want_hash],
            )?;
        }

        let (_, fields) = build_schema();
        // Field handles are positional (schema order); rebuild handles
        // from the live index's schema to be safe after open.
        let fields = fields_from_schema(&index.schema(), fields);
        // Fail fast if another writer holds the index lock.
        {
            let _probe = index.writer(WRITER_HEAP_BYTES)?;
        }
        let reader: IndexReader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::OnCommit)
            .try_into()?;
        Ok((
            Self {
                index,
                fields,
                write_lock: Mutex::new(()),
                reader,
            },
            rebuilt,
        ))
    }

    /// Replace the entire index contents from `code_entities`.
    /// Returns the number of documents indexed.
    pub fn populate_full(&self, conn: &Connection) -> SearchResult<u64> {
        let _guard = self
            .write_lock
            .lock()
            .map_err(|_| SearchError::Query("search writer lock poisoned".to_string()))?;
        let mut writer = self.index.writer(WRITER_HEAP_BYTES)?;
        writer.delete_all_documents()?;
        let mut total: u64 = 0;
        let mut last_id = String::new();
        loop {
            let batch = load_batch(conn, &last_id)?;
            if batch.is_empty() {
                break;
            }
            for row in &batch {
                writer.add_document(self.document(row))?;
                total += 1;
                if total.is_multiple_of(COMMIT_EVERY_DOCS) {
                    writer.commit()?;
                }
            }
            last_id = batch
                .last()
                .map_or_else(String::new, |r| r.entity_id.clone());
            if (batch.len() as i64) < BATCH_SIZE {
                break;
            }
        }
        writer.commit()?;
        writer.wait_merging_threads()?;
        Ok(total)
    }

    /// Refresh documents for `files` (relative paths, forward slashes):
    /// delete by `file_path_index` term, insert current DB rows, commit
    /// once. Returns documents inserted.
    pub fn update_files(&self, conn: &Connection, files: &[String]) -> SearchResult<u64> {
        let _guard = self
            .write_lock
            .lock()
            .map_err(|_| SearchError::Query("search writer lock poisoned".to_string()))?;
        let mut writer = self.index.writer(WRITER_HEAP_BYTES)?;
        let mut inserted: u64 = 0;
        for file in files {
            writer.delete_term(Term::from_field_text(self.fields.file_path_index, file));
            for row in load_by_file(conn, file)? {
                writer.add_document(self.document(&row))?;
                inserted += 1;
            }
        }
        writer.commit()?;
        Ok(inserted)
    }

    /// Live document count (reader snapshot may lag one commit behind
    /// the writer until `OnCommit` reload lands).
    pub fn num_docs(&self) -> u64 {
        // OnCommit reload is listener-driven; an explicit reload keeps
        // 0.21 snapshots current even if a notification is missed.
        let _ = self.reader.reload();
        self.reader.searcher().num_docs()
    }

    /// Number of searchable segments in the current snapshot.
    pub fn segment_count(&self) -> usize {
        self.index.searchable_segments().map_or(0, |s| s.len())
    }

    fn document(&self, row: &EntityDocRow) -> Document {
        let mut document = doc!(
            self.fields.entity_id => row.entity_id.clone(),
            self.fields.name => row.name.clone(),
            self.fields.qualified_name => row.qualified_name.clone(),
            self.fields.signature => row.signature.clone(),
            self.fields.doc_comment => row.doc_comment.clone(),
            self.fields.entity_type => Facet::from(&format!("/{}", row.entity_type)),
            self.fields.language => Facet::from(&format!("/{}", row.language)),
            self.fields.file_path => row.file_path.clone(),
            self.fields.file_path_index => row.file_path.clone(),
            self.fields.is_test => Facet::from(if row.is_test != 0 { "/1" } else { "/0" })
        );
        if let Some(cid) = row.community_id.filter(|c| *c >= 0) {
            document.add_field_value(self.fields.community_id, Value::U64(cid as u64));
        }
        document
    }

    /// BM25 search. See `SearchOptions`. Exact-name shortcut returns a
    /// single SQL hit with score 1.0 without touching Tantivy.
    pub fn search(
        &self,
        conn: &Connection,
        query: &str,
        opts: &SearchOptions,
    ) -> SearchResult<Vec<BM25Result>> {
        let limit = opts.limit.min(30);
        let internal_limit = opts
            .internal_limit
            .unwrap_or_else(|| limit.saturating_mul(5).max(50));

        if !query.contains(char::is_whitespace) && query.len() < 50 {
            let mut stmt = conn.prepare(
                "SELECT entity_id, name, entity_type, language, is_test FROM code_entities \
                 WHERE name = ?1 OR qualified_name = ?1",
            )?;
            let hits: Vec<(String, String, String, String, i64)> = stmt
                .query_map(params![query], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            if hits.len() == 1 {
                let (entity_id, name, type_s, lang_s, is_test) = &hits[0];
                let type_ok = opts
                    .entity_type_filter
                    .as_ref()
                    .is_none_or(|fs| fs.iter().any(|f| f.to_string() == *type_s));
                let lang_ok = opts
                    .language_filter
                    .as_ref()
                    .is_none_or(|fs| fs.iter().any(|f| f.to_string() == *lang_s));
                let test_ok = !opts.exclude_tests || *is_test == 0;
                if type_ok && lang_ok && test_ok {
                    let matched = if name == query {
                        vec!["name".to_string()]
                    } else {
                        vec!["qualified_name".to_string()]
                    };
                    return Ok(vec![BM25Result {
                        entity_id: entity_id.clone(),
                        bm25_score: 1.0,
                        matched_fields: matched,
                    }]);
                }
                // Filtered out: fall through to BM25 (which will also
                // exclude it) rather than returning a filtered-away hit.
            }
        }

        let parser = {
            let mut p = QueryParser::new(
                self.index.schema(),
                vec![
                    self.fields.name,
                    self.fields.qualified_name,
                    self.fields.signature,
                    self.fields.doc_comment,
                ],
                self.index.tokenizers().clone(),
            );
            p.set_field_boost(self.fields.name, 5.0);
            p.set_field_boost(self.fields.qualified_name, 3.0);
            p.set_field_boost(self.fields.signature, 1.0);
            p.set_field_boost(self.fields.doc_comment, 0.5);
            p
        };
        let parsed = parser
            .parse_query(query)
            .map_err(|e| SearchError::Query(e.to_string()))?;

        let facet_query = |field: Field, path: &str| -> Box<dyn Query> {
            Box::new(TermQuery::new(
                Term::from_facet(field, &Facet::from(path)),
                IndexRecordOption::Basic,
            ))
        };
        let mut clauses: Vec<(Occur, Box<dyn Query>)> = vec![(Occur::Must, parsed)];
        if let Some(types) = &opts.entity_type_filter {
            if !types.is_empty() {
                let subs: Vec<(Occur, Box<dyn Query>)> = types
                    .iter()
                    .map(|t| {
                        (
                            Occur::Should,
                            facet_query(self.fields.entity_type, &format!("/{t}")),
                        )
                    })
                    .collect();
                clauses.push((Occur::Must, Box::new(BooleanQuery::new(subs))));
            }
        }
        if let Some(langs) = &opts.language_filter {
            if !langs.is_empty() {
                let subs: Vec<(Occur, Box<dyn Query>)> = langs
                    .iter()
                    .map(|l| {
                        (
                            Occur::Should,
                            facet_query(self.fields.language, &format!("/{l}")),
                        )
                    })
                    .collect();
                clauses.push((Occur::Must, Box::new(BooleanQuery::new(subs))));
            }
        }
        if opts.exclude_tests {
            clauses.push((Occur::MustNot, facet_query(self.fields.is_test, "/1")));
        }
        let query = BooleanQuery::new(clauses);

        let _ = self.reader.reload();
        let searcher = self.reader.searcher();
        // Per-field snippet generators for matched_fields reporting.
        let indexed_fields: [(&str, Field); 4] = [
            ("name", self.fields.name),
            ("qualified_name", self.fields.qualified_name),
            ("signature", self.fields.signature),
            ("doc_comment", self.fields.doc_comment),
        ];
        let mut generators: Vec<(&str, SnippetGenerator)> = Vec::new();
        for (fname, field) in indexed_fields {
            if let Ok(gen) = SnippetGenerator::create(&searcher, &query, field) {
                generators.push((fname, gen));
            }
        }
        let top = searcher.search(&query, &TopDocs::with_limit(internal_limit as usize))?;
        if top.is_empty() {
            return Ok(Vec::new());
        }
        let max_score = top
            .first()
            .map_or(1.0f32, |&(s, _)| s)
            .max(f32::MIN_POSITIVE);

        let mut out: Vec<BM25Result> = Vec::new();
        for (score, addr) in &top {
            let document: Document = searcher.doc(*addr)?;
            let Some(Value::Str(entity_id)) = document.get_first(self.fields.entity_id) else {
                continue;
            };
            let entity_id = entity_id.clone();
            let mut normalized = score / max_score;
            if let Some(bias_cid) = opts.community_bias {
                let doc_cid = match document.get_first(self.fields.community_id) {
                    Some(Value::U64(n)) => Some(*n),
                    _ => None,
                };
                if doc_cid == Some(u64::from(bias_cid)) {
                    normalized = (normalized + 0.1).min(1.0);
                }
            }
            let matched_fields: Vec<String> = generators
                .iter()
                .filter(|(_, gen)| !gen.snippet_from_doc(&document).is_empty())
                .map(|(fname, _)| (*fname).to_string())
                .collect();
            out.push(BM25Result {
                entity_id,
                bm25_score: normalized,
                matched_fields,
            });
            if out.len() >= limit as usize {
                break;
            }
        }
        // Community bias may reorder slightly; keep descending order.
        out.sort_by(|a, b| {
            b.bm25_score
                .partial_cmp(&a.bm25_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        Ok(out)
    }
}

/// Map the handles from a freshly built schema onto an opened index's
/// schema by field name (handles are positional; names are stable).
fn fields_from_schema(schema: &Schema, fallback: Fields) -> Fields {
    let get = |name: &str, fb: Field| schema.get_field(name).unwrap_or(fb);
    Fields {
        entity_id: get("entity_id", fallback.entity_id),
        name: get("name", fallback.name),
        qualified_name: get("qualified_name", fallback.qualified_name),
        signature: get("signature", fallback.signature),
        doc_comment: get("doc_comment", fallback.doc_comment),
        entity_type: get("entity_type", fallback.entity_type),
        language: get("language", fallback.language),
        file_path: get("file_path", fallback.file_path),
        file_path_index: get("file_path_index", fallback.file_path_index),
        is_test: get("is_test", fallback.is_test),
        community_id: get("community_id", fallback.community_id),
    }
}

/// Search request parameters (guide interface).
#[derive(Debug, Clone)]
pub struct SearchOptions {
    /// Max results (clamped to 30).
    pub limit: u32,
    /// Results collected before normalization/truncation.
    pub internal_limit: Option<u32>,
    pub entity_type_filter: Option<Vec<EntityType>>,
    pub language_filter: Option<Vec<Language>>,
    pub exclude_tests: bool,
    /// If set, docs in this community get +0.1 (capped at 1.0).
    pub community_bias: Option<u32>,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            limit: 10,
            internal_limit: None,
            entity_type_filter: None,
            language_filter: None,
            exclude_tests: true,
            community_bias: None,
        }
    }
}

/// One ranked search hit (guide interface).
#[derive(Debug, Clone, PartialEq)]
pub struct BM25Result {
    pub entity_id: String,
    /// Max-score normalized to (0.0, 1.0].
    pub bm25_score: f32,
    pub matched_fields: Vec<String>,
}

/// Point-in-time BM25 index state for `agent index status`.
#[derive(Debug, Clone)]
pub struct Bm25Status {
    /// Index directory exists.
    pub present: bool,
    /// Documents in the searchable snapshot (0 when absent/unreadable).
    pub documents: u64,
    /// Rows in `code_entities` (staleness reference).
    pub entity_count: i64,
    pub segments: usize,
    pub size_bytes: u64,
    pub schema_hash_stored: Option<String>,
    pub schema_hash_current: String,
    pub last_updated: Option<std::time::SystemTime>,
}

/// Inspect the index at `dir` without modifying it (no writer lock, no
/// hash writes). Corrupt/unreadable indexes report present with zero
/// documents so status can flag them stale.
pub fn status_snapshot(dir: &Path, conn: &Connection) -> Bm25Status {
    let entity_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM code_entities", [], |r| r.get(0))
        .unwrap_or(0);
    let schema_hash_stored: Option<String> = conn
        .query_row(
            "SELECT tantivy_schema_hash FROM _schema_meta WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .ok()
        .flatten();
    let mut status = Bm25Status {
        present: dir.is_dir(),
        documents: 0,
        entity_count,
        segments: 0,
        size_bytes: 0,
        schema_hash_stored,
        schema_hash_current: tantivy_schema_hash(),
        last_updated: None,
    };
    if !status.present {
        return status;
    }
    if let Ok(index) = Index::open_in_dir(dir) {
        index.tokenizers().register(TOKENIZER_NAME, CodeTokenizer);
        if let Ok(reader) = index.reader() {
            status.documents = reader.searcher().num_docs();
        }
        status.segments = index.searchable_segments().map_or(0, |s| s.len());
    }
    let (size, newest) = dir_stats(dir);
    status.size_bytes = size;
    status.last_updated = newest;
    status
}

fn dir_stats(dir: &Path) -> (u64, Option<std::time::SystemTime>) {
    let mut total: u64 = 0;
    let mut newest: Option<std::time::SystemTime> = None;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(meta) = entry.metadata() {
                total += meta.len();
                if let Ok(modified) = meta.modified() {
                    if newest.is_none_or(|n| modified > n) {
                        newest = Some(modified);
                    }
                }
            }
        }
    }
    (total, newest)
}

/// Summary statistics returned to the coordinator after an index run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bm25Stats {
    pub documents: u64,
    pub rebuilt: bool,
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "knowledge-search-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn add_entity(
        conn: &Connection,
        id: &str,
        name: &str,
        file: &str,
        ty: EntityType,
        lang: Language,
        doc_comment: &str,
    ) {
        conn.execute(
            "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type, file_path, \
             line_start, line_end, language, signature, doc_comment, is_test, indexed_at, git_commit) \
             VALUES (?1, ?2, ?3, ?4, ?5, 1, 2, ?6, ?7, ?8, 0, 0, 'c1')",
            params![
                id,
                name,
                name,
                ty.to_string(),
                file,
                lang.to_string(),
                format!("fn {name}()"),
                doc_comment
            ],
        )
        .unwrap();
    }

    #[allow(clippy::too_many_arguments)]
    fn add_entity_full(
        conn: &Connection,
        id: &str,
        name: &str,
        qname: &str,
        file: &str,
        ty: EntityType,
        lang: Language,
        signature: &str,
        doc_comment: &str,
        is_test: bool,
    ) {
        conn.execute(
            "INSERT INTO code_entities (entity_id, name, qualified_name, entity_type, file_path, \
             line_start, line_end, language, signature, doc_comment, is_test, indexed_at, git_commit) \
             VALUES (?1, ?2, ?3, ?4, ?5, 1, 2, ?6, ?7, ?8, ?9, 0, 'c1')",
            params![
                id,
                name,
                qname,
                ty.to_string(),
                file,
                lang.to_string(),
                signature,
                doc_comment,
                i64::from(is_test)
            ],
        )
        .unwrap();
    }

    /// Guide test 2: population from fixture, each entity top for its name.
    #[test]
    fn guide2_population_finds_each_entity_by_name() {
        let conn = agent_core::db::open_in_memory().unwrap();
        let dir = temp_dir("populate");
        let fixtures = [
            (
                "e1",
                "validate_token",
                "src/auth.rs",
                EntityType::Function,
                Language::Rust,
            ),
            (
                "e2",
                "parse_config",
                "src/config.rs",
                EntityType::Function,
                Language::Rust,
            ),
            (
                "e3",
                "HttpServer",
                "src/server.rs",
                EntityType::Struct,
                Language::Rust,
            ),
            (
                "e4",
                "TokenAuth",
                "src/auth.rs",
                EntityType::Struct,
                Language::Rust,
            ),
            (
                "e5",
                "serialize_payload",
                "src/codec.rs",
                EntityType::Function,
                Language::Rust,
            ),
        ];
        for (id, name, file, ty, lang) in fixtures {
            add_entity(&conn, id, name, file, ty, lang, "");
        }
        let (svc, rebuilt) = SearchService::open_or_create(&dir, &conn).unwrap();
        assert!(rebuilt);
        let indexed = svc.populate_full(&conn).unwrap();
        assert_eq!(indexed, 5);
        assert_eq!(svc.num_docs(), 5);
        for (id, name, _, _, _) in fixtures {
            let results = svc.search(&conn, name, &SearchOptions::default()).unwrap();
            assert!(!results.is_empty(), "no results for {name}");
            assert_eq!(results[0].entity_id, id, "top hit for {name}");
        }
        drop(svc);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Guide test 7: incremental per-file update replaces documents.
    #[test]
    fn guide7_incremental_update_replaces_file_documents() {
        let conn = agent_core::db::open_in_memory().unwrap();
        let dir = temp_dir("incremental");
        for i in 0..5 {
            add_entity(
                &conn,
                &format!("old{i}"),
                &format!("old_fn_{i}"),
                "src/auth.rs",
                EntityType::Function,
                Language::Rust,
                "",
            );
        }
        let (svc, _) = SearchService::open_or_create(&dir, &conn).unwrap();
        svc.populate_full(&conn).unwrap();
        assert_eq!(svc.num_docs(), 5);

        conn.execute(
            "DELETE FROM code_entities WHERE file_path = 'src/auth.rs'",
            [],
        )
        .unwrap();
        for i in 0..3 {
            add_entity(
                &conn,
                &format!("new{i}"),
                &format!("fresh_fn_{i}"),
                "src/auth.rs",
                EntityType::Function,
                Language::Rust,
                "",
            );
        }
        let inserted = svc
            .update_files(&conn, &["src/auth.rs".to_string()])
            .unwrap();
        assert_eq!(inserted, 3);
        assert_eq!(svc.num_docs(), 3);

        let opts = SearchOptions {
            exclude_tests: false,
            ..SearchOptions::default()
        };
        let old = svc.search(&conn, "old_fn_0", &opts).unwrap();
        assert!(old.is_empty(), "stale document still found: {old:?}");
        let new = svc.search(&conn, "fresh_fn_1", &opts).unwrap();
        assert_eq!(new.first().map(|r| r.entity_id.as_str()), Some("new1"));
        drop(svc);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Guide test 10: corrupted index metadata triggers rebuild.
    #[test]
    fn guide10_corrupt_index_recovers_by_rebuild() {
        let conn = agent_core::db::open_in_memory().unwrap();
        let dir = temp_dir("corrupt");
        add_entity(
            &conn,
            "e1",
            "validate",
            "src/auth.rs",
            EntityType::Function,
            Language::Rust,
            "",
        );
        {
            let (svc, _) = SearchService::open_or_create(&dir, &conn).unwrap();
            svc.populate_full(&conn).unwrap();
            assert_eq!(svc.num_docs(), 1);
        }
        // Corrupt the index metadata (tantivy open must fail on this).
        let meta = dir.join("meta.json");
        assert!(meta.exists(), "meta.json exists in index dir");
        std::fs::write(&meta, b"not json at all {{{").unwrap();

        let (svc, rebuilt) = SearchService::open_or_create(&dir, &conn).unwrap();
        assert!(rebuilt, "corruption must trigger rebuild");
        assert_eq!(svc.num_docs(), 0);
        drop(svc);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Guide test 3: name match (boost 5.0) outranks doc_comment (0.5).
    #[test]
    fn guide3_name_boost_outranks_doc_comment() {
        let conn = agent_core::db::open_in_memory().unwrap();
        let dir = temp_dir("boost");
        add_entity_full(
            &conn,
            "a",
            "process",
            "process",
            "src/a.rs",
            EntityType::Function,
            Language::Rust,
            "fn process()",
            "validates token expiry",
            false,
        );
        add_entity_full(
            &conn,
            "b",
            "validate_token_expiry",
            "validate_token_expiry",
            "src/b.rs",
            EntityType::Function,
            Language::Rust,
            "fn validate_token_expiry()",
            "processes data",
            false,
        );
        let (svc, _) = SearchService::open_or_create(&dir, &conn).unwrap();
        svc.populate_full(&conn).unwrap();
        let results = svc
            .search(&conn, "validate token expiry", &SearchOptions::default())
            .unwrap();
        assert_eq!(results.first().map(|r| r.entity_id.as_str()), Some("b"));
        let a = results
            .iter()
            .find(|r| r.entity_id == "a")
            .expect("A returned");
        assert!(
            a.matched_fields.iter().any(|f| f == "doc_comment"),
            "A matched via doc_comment: {:?}",
            a.matched_fields
        );
        let b = &results[0];
        assert!(
            b.matched_fields.iter().any(|f| f == "name"),
            "B matched via name: {:?}",
            b.matched_fields
        );
        drop(svc);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Guide test 4: entity_type facet filter restricts results.
    #[test]
    fn guide4_type_filtering() {
        let conn = agent_core::db::open_in_memory().unwrap();
        let dir = temp_dir("typefilter");
        add_entity_full(
            &conn,
            "f1",
            "widget_fn",
            "widget_fn",
            "src/a.rs",
            EntityType::Function,
            Language::Rust,
            "fn widget_fn()",
            "",
            false,
        );
        add_entity_full(
            &conn,
            "s1",
            "Widget",
            "Widget",
            "src/b.rs",
            EntityType::Struct,
            Language::Rust,
            "struct Widget",
            "",
            false,
        );
        add_entity_full(
            &conn,
            "t1",
            "WidgetTrait",
            "WidgetTrait",
            "src/c.rs",
            EntityType::Trait,
            Language::Rust,
            "trait WidgetTrait",
            "",
            false,
        );
        let (svc, _) = SearchService::open_or_create(&dir, &conn).unwrap();
        svc.populate_full(&conn).unwrap();

        let all = svc
            .search(&conn, "widget", &SearchOptions::default())
            .unwrap();
        let all_ids: std::collections::HashSet<&str> =
            all.iter().map(|r| r.entity_id.as_str()).collect();
        assert_eq!(all_ids, std::collections::HashSet::from(["f1", "s1", "t1"]));

        let opts = SearchOptions {
            entity_type_filter: Some(vec![EntityType::Function]),
            ..SearchOptions::default()
        };
        let filtered = svc.search(&conn, "widget", &opts).unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].entity_id, "f1");
        drop(svc);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Guide test 5: exclude_tests removes test entities by default.
    #[test]
    fn guide5_test_exclusion() {
        let conn = agent_core::db::open_in_memory().unwrap();
        let dir = temp_dir("testexcl");
        add_entity_full(
            &conn,
            "r1",
            "real_fn",
            "real_fn",
            "src/a.rs",
            EntityType::Function,
            Language::Rust,
            "fn real_fn()",
            "",
            false,
        );
        add_entity_full(
            &conn,
            "t1",
            "test_real_fn",
            "test_real_fn",
            "src/a.rs",
            EntityType::Function,
            Language::Rust,
            "fn test_real_fn()",
            "",
            true,
        );
        let (svc, _) = SearchService::open_or_create(&dir, &conn).unwrap();
        svc.populate_full(&conn).unwrap();

        let excl = svc
            .search(&conn, "real fn", &SearchOptions::default())
            .unwrap();
        let ids: Vec<&str> = excl.iter().map(|r| r.entity_id.as_str()).collect();
        assert!(ids.contains(&"r1"));
        assert!(!ids.contains(&"t1"), "test entity excluded: {ids:?}");

        let incl_opts = SearchOptions {
            exclude_tests: false,
            ..SearchOptions::default()
        };
        let incl = svc.search(&conn, "real fn", &incl_opts).unwrap();
        let ids: Vec<&str> = incl.iter().map(|r| r.entity_id.as_str()).collect();
        assert!(
            ids.contains(&"r1") && ids.contains(&"t1"),
            "both included: {ids:?}"
        );
        drop(svc);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Guide test 6: exact-name shortcut returns score 1.0.
    #[test]
    fn guide6_exact_name_shortcut() {
        let conn = agent_core::db::open_in_memory().unwrap();
        let dir = temp_dir("exactname");
        add_entity_full(
            &conn,
            "v1",
            "validate",
            "validate",
            "src/a.rs",
            EntityType::Function,
            Language::Rust,
            "fn validate()",
            "",
            false,
        );
        add_entity_full(
            &conn,
            "v2",
            "validate_token",
            "validate_token",
            "src/b.rs",
            EntityType::Function,
            Language::Rust,
            "fn validate_token()",
            "",
            false,
        );
        let (svc, _) = SearchService::open_or_create(&dir, &conn).unwrap();
        svc.populate_full(&conn).unwrap();
        let results = svc
            .search(&conn, "validate", &SearchOptions::default())
            .unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].entity_id, "v1");
        assert!((results[0].bm25_score - 1.0).abs() < 1e-6);
        drop(svc);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Guide test 8: scores normalized to (0, 1], top exactly 1.0, descending.
    #[test]
    fn guide8_score_normalization() {
        let conn = agent_core::db::open_in_memory().unwrap();
        let dir = temp_dir("normalize");
        add_entity_full(
            &conn,
            "e1",
            "validate_token",
            "validate_token",
            "src/a.rs",
            EntityType::Function,
            Language::Rust,
            "fn validate_token()",
            "",
            false,
        );
        add_entity_full(
            &conn,
            "e2",
            "token_auth",
            "token_auth",
            "src/b.rs",
            EntityType::Struct,
            Language::Rust,
            "struct token_auth",
            "token handling",
            false,
        );
        add_entity_full(
            &conn,
            "e3",
            "process",
            "process",
            "src/c.rs",
            EntityType::Function,
            Language::Rust,
            "fn process()",
            "token token token",
            false,
        );
        let (svc, _) = SearchService::open_or_create(&dir, &conn).unwrap();
        svc.populate_full(&conn).unwrap();
        let results = svc
            .search(&conn, "token", &SearchOptions::default())
            .unwrap();
        assert!(results.len() >= 3, "all three match: {results:?}");
        assert!((results[0].bm25_score - 1.0).abs() < 1e-6);
        for r in &results {
            assert!(r.bm25_score > 0.0 && r.bm25_score <= 1.0, "{r:?}");
        }
        for w in results.windows(2) {
            assert!(
                w[0].bm25_score >= w[1].bm25_score,
                "descending: {results:?}"
            );
        }
        drop(svc);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Guide test 12: code-aware tokenizer beats simple splitting.
    #[test]
    fn guide12_code_tokenizer_recall() {
        let conn = agent_core::db::open_in_memory().unwrap();
        let dir = temp_dir("codetok");
        add_entity_full(
            &conn,
            "v1",
            "validate_token_expiry",
            "validate_token_expiry",
            "src/auth.rs",
            EntityType::Function,
            Language::Rust,
            "fn validate_token_expiry(claims: &Claims) -> Result<bool, AuthError>",
            "",
            false,
        );
        let (svc, _) = SearchService::open_or_create(&dir, &conn).unwrap();
        svc.populate_full(&conn).unwrap();
        let opts = SearchOptions::default();
        let by_terms = svc.search(&conn, "token expiry", &opts).unwrap();
        assert!(
            by_terms.iter().any(|r| r.entity_id == "v1"),
            "found by terms: {by_terms:?}"
        );
        let by_camel = svc.search(&conn, "validateToken", &opts).unwrap();
        assert!(
            by_camel.iter().any(|r| r.entity_id == "v1"),
            "found by camelCase: {by_camel:?}"
        );
        drop(svc);
        std::fs::remove_dir_all(&dir).ok();
    }
}
