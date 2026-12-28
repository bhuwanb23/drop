//! `dfpep_cache` result memoization (split from dfpep.rs):
//! keyed by sorted primary ids + intents + git_commit, capped at
//! 100 entries with oldest-first eviction.

use super::*;
use rusqlite::OptionalExtension;

const MAX_ENTRIES: i64 = 100;

/// (sorted primary ids JSON, aligned intents JSON) cache key parts.
pub(super) fn cache_key(seeds: &[Seed]) -> (String, String) {
    let mut pairs: Vec<(String, String)> = seeds
        .iter()
        .map(|s| (s.entity_id.clone(), s.intent.as_str().to_string()))
        .collect();
    pairs.sort();
    let ids: Vec<&String> = pairs.iter().map(|p| &p.0).collect();
    let intents: Vec<&String> = pairs.iter().map(|p| &p.1).collect();
    (
        serde_json::to_string(&ids).unwrap_or_else(|_| "[]".to_string()),
        serde_json::to_string(&intents).unwrap_or_else(|_| "[]".to_string()),
    )
}

pub(super) fn get(
    conn: &rusqlite::Connection,
    ids_json: &str,
    intents_json: &str,
    git_commit: &str,
) -> Result<Option<DFPEPResult>, rusqlite::Error> {
    let json: Option<String> = conn
        .query_row(
            "SELECT result_json FROM dfpep_cache WHERE primary_entity_ids = ?1 \
             AND change_intent = ?2 AND git_commit = ?3",
            rusqlite::params![ids_json, intents_json, git_commit],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match json {
        Some(text) => match serde_json::from_str::<DFPEPResult>(&text) {
            Ok(result) => Some(result),
            Err(e) => {
                log::warn!("sami: corrupt dfpep_cache entry ignored: {e}");
                None
            }
        },
        None => None,
    })
}

pub(super) fn put(
    conn: &rusqlite::Connection,
    ids_json: &str,
    intents_json: &str,
    git_commit: &str,
    result: &DFPEPResult,
) -> Result<(), rusqlite::Error> {
    let text = serde_json::to_string(result).unwrap_or_else(|_| "{}".to_string());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    conn.execute(
        "INSERT OR REPLACE INTO dfpep_cache \
         (cache_id, primary_entity_ids, change_intent, git_commit, result_json, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![
            uuid::Uuid::new_v4().to_string(),
            ids_json,
            intents_json,
            git_commit,
            text,
            now
        ],
    )?;
    loop {
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM dfpep_cache", [], |r| r.get(0))?;
        if count <= MAX_ENTRIES {
            break;
        }
        conn.execute(
            "DELETE FROM dfpep_cache WHERE cache_id = \
             (SELECT cache_id FROM dfpep_cache ORDER BY created_at ASC LIMIT 1)",
            [],
        )?;
    }
    Ok(())
}
