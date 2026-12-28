//! SQL dialect detection + DDL parsing (sub-phase 1.10). Whole-file
//! parse first; on failure, naive `;`-split per-statement retry with
//! skip-and-continue (a file with one bad statement still yields the
//! rest). Python migrations contribute SQL only via `RunSQL(...)`
//! (Django) / `op.execute("...")` (Alembic) string literals.

use super::{DbDialect, Framework, MigrationFileRecord};
use sqlparser::ast::Statement;
use sqlparser::dialect::{
    Dialect, GenericDialect, MsSqlDialect, MySqlDialect, PostgreSqlDialect, SQLiteDialect,
};
use sqlparser::parser::Parser;
use std::path::Path;

/// Statements parsed from one migration file plus error count.
#[derive(Debug, Default)]
pub struct ParsedFile {
    pub statements: Vec<Statement>,
    pub parse_errors: usize,
}

fn dialect_obj(dialect: DbDialect) -> Box<dyn Dialect> {
    match dialect {
        DbDialect::PostgreSql => Box::new(PostgreSqlDialect {}),
        DbDialect::MySql => Box::new(MySqlDialect {}),
        DbDialect::Sqlite => Box::new(SQLiteDialect {}),
        DbDialect::MsSql => Box::new(MsSqlDialect {}),
        DbDialect::Generic => Box::new(GenericDialect {}),
    }
}

fn read_lossy(path: &Path) -> String {
    std::fs::read(path).map_or_else(
        |_| String::new(),
        |b| String::from_utf8_lossy(&b).into_owned(),
    )
}

fn scheme_dialect(url: &str) -> Option<DbDialect> {
    let lower = url.to_lowercase();
    if lower.contains("postgresql") || lower.contains("postgres://") {
        Some(DbDialect::PostgreSql)
    } else if lower.contains("mysql") || lower.contains("mariadb") {
        Some(DbDialect::MySql)
    } else if lower.contains("sqlite") {
        Some(DbDialect::Sqlite)
    } else if lower.contains("sqlserver") || lower.contains("mssql") {
        Some(DbDialect::MsSql)
    } else {
        None
    }
}

fn line_value(content: &str, key: &str) -> Option<String> {
    // `key = value` / `key=value` / `key: value` style lines.
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(key) {
            let rest = rest.trim_start().trim_start_matches(['=', ':']);
            let value = rest.trim().trim_matches(['"', '\'', ';', ',']);
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

/// Detect the target dialect: framework config (Alembic ini,
/// Prisma provider, Flyway url, `.env` DATABASE_URL) → filename
/// hints → content sniff → PostgreSQL default.
pub fn detect_dialect(root: &Path, records: &[MigrationFileRecord]) -> DbDialect {
    let ini = read_lossy(&root.join("alembic.ini"));
    if let Some(url) = line_value(&ini, "sqlalchemy.url") {
        if let Some(d) = scheme_dialect(&url) {
            return d;
        }
    }
    let prisma = read_lossy(&root.join("prisma/schema.prisma"));
    if let Some(d) = line_value(&prisma, "provider").and_then(|p| scheme_dialect(&p)) {
        return d;
    }
    let flyway = read_lossy(&root.join("flyway.conf"));
    if let Some(d) = line_value(&flyway, "url").and_then(|u| scheme_dialect(&u)) {
        return d;
    }
    for env_name in [".env", ".env.local", ".env.development", ".env.test"] {
        let env = read_lossy(&root.join(env_name));
        if let Some(url) = line_value(&env, "DATABASE_URL") {
            if let Some(d) = scheme_dialect(&url) {
                return d;
            }
        }
    }
    for record in records {
        let path = record.relative_path.as_str();
        if path.starts_with("sqlite/") || path.contains("sqlite_migration") {
            return DbDialect::Sqlite;
        }
        if path
            .rsplit('/')
            .next()
            .is_some_and(|f| f.starts_with("postgres_"))
        {
            return DbDialect::PostgreSql;
        }
    }
    for record in records
        .iter()
        .filter(|r| r.relative_path.ends_with(".sql"))
        .take(20)
    {
        let body = read_lossy(&record.file_path);
        let upper = body.to_uppercase();
        if upper.contains("AUTO_INCREMENT") {
            return DbDialect::MySql;
        }
        if upper.contains("AUTOINCREMENT") {
            return DbDialect::Sqlite;
        }
        if upper.contains("IDENTITY(") {
            return DbDialect::MsSql;
        }
        if upper.contains("SERIAL") {
            return DbDialect::PostgreSql;
        }
    }
    DbDialect::PostgreSql
}

/// Parse SQL text resiliently: whole-file first, then per-statement
/// fallback (split on `;` — semicolons inside string literals can
/// mis-split; failures are logged and skipped, never fatal).
pub fn parse_sql_text(text: &str, dialect: DbDialect) -> ParsedFile {
    let dialect_obj = dialect_obj(dialect);
    match Parser::parse_sql(&*dialect_obj, text) {
        Ok(statements) => ParsedFile {
            statements,
            parse_errors: 0,
        },
        Err(err) => {
            log::debug!("sami: whole-file parse failed ({err}); retrying per-statement");
            let mut parsed = ParsedFile::default();
            for chunk in text.split(';') {
                let chunk = chunk.trim();
                if chunk.is_empty() {
                    continue;
                }
                match Parser::parse_sql(&*dialect_obj, chunk) {
                    Ok(mut stmts) => parsed.statements.append(&mut stmts),
                    Err(e) => {
                        log::debug!("sami: statement skipped ({e}): {}", truncate(chunk, 80));
                        parsed.parse_errors += 1;
                    }
                }
            }
            parsed
        }
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let kept: String = s.chars().take(max).collect();
        format!("{kept}…")
    }
}

/// Capture the string literal starting at `start` (quote char or
/// triple quote). Returns (value, index just past the literal).
fn capture_literal(chars: &[char], start: usize) -> Option<(String, usize)> {
    let quote = *chars.get(start)?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let triple = chars.get(start + 1) == Some(&quote) && chars.get(start + 2) == Some(&quote);
    let mut value = String::new();
    let mut i = start + if triple { 3 } else { 1 };
    while i < chars.len() {
        if triple {
            if chars[i] == quote
                && chars.get(i + 1) == Some(&quote)
                && chars.get(i + 2) == Some(&quote)
            {
                return Some((value, i + 3));
            }
        } else if chars[i] == quote {
            return Some((value, i + 1));
        }
        value.push(chars[i]);
        i += 1;
    }
    None
}

/// Extract SQL strings from Python migration source: Django
/// `RunSQL(sql="…")` / positional `RunSQL("…")`, Alembic
/// `op.execute("…")`. Char scanner (no Python AST).
pub fn extract_python_sql(content: &str) -> Vec<String> {
    let chars: Vec<char> = content.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let marker_len = if starts_with(&chars, i, "RunSQL(") {
            Some("RunSQL(".len())
        } else if starts_with(&chars, i, "execute(") {
            Some("execute(".len())
        } else {
            None
        };
        let Some(marker_len) = marker_len else {
            i += 1;
            continue;
        };
        let mut j = i + marker_len;
        while j < chars.len() && chars[j].is_whitespace() {
            j += 1;
        }
        // Optional `sql =` keyword before the literal.
        if starts_with(&chars, j, "sql") {
            let mut k = j + 3;
            while k < chars.len() && chars[k].is_whitespace() {
                k += 1;
            }
            if chars.get(k) == Some(&'=') {
                k += 1;
                while k < chars.len() && chars[k].is_whitespace() {
                    k += 1;
                }
                j = k;
            }
        }
        if let Some((value, end)) = capture_literal(&chars, j) {
            out.push(value);
            i = end;
        } else {
            i += marker_len;
        }
    }
    out
}

fn starts_with(chars: &[char], at: usize, pat: &str) -> bool {
    pat.chars()
        .enumerate()
        .all(|(off, c)| chars.get(at + off) == Some(&c))
}

/// Parse one discovered migration file into statements. `.sql`
/// files parse directly; Django/Alembic `.py` contribute extracted
/// SQL; down migrations and other frameworks yield no statements
/// in 1.10 (recorded for inventory/reversibility only).
pub fn parse_file(record: &MigrationFileRecord, dialect: DbDialect) -> ParsedFile {
    if record.is_down {
        return ParsedFile::default();
    }
    let content = read_lossy(&record.file_path);
    match record.framework {
        Framework::Django | Framework::Alembic => {
            let sql = extract_python_sql(&content);
            if sql.is_empty() {
                return ParsedFile::default();
            }
            parse_sql_text(&sql.join(";\n"), dialect)
        }
        Framework::TypeOrm => ParsedFile::default(),
        _ => parse_sql_text(&content, dialect),
    }
}

/// One-line human summary of a statement for `operations` JSON.
pub(crate) fn summarize(stmt: &Statement) -> String {
    use sqlparser::ast::{ObjectType, Statement as S};
    let raw = match stmt {
        S::CreateTable(ct) => format!("CREATE TABLE {}", ct.name),
        S::AlterTable { name, .. } => format!("ALTER TABLE {name}"),
        S::CreateIndex(ci) => {
            let name = ci
                .name
                .as_ref()
                .map_or_else(|| "?".to_string(), |n| n.to_string());
            format!("CREATE INDEX {name} ON {}", ci.table_name)
        }
        S::Drop {
            object_type, names, ..
        } => {
            let joined = names
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            match object_type {
                ObjectType::Table => format!("DROP TABLE {joined}"),
                ObjectType::Index => format!("DROP INDEX {joined}"),
                ObjectType::View => format!("DROP VIEW {joined}"),
                _ => format!("DROP {object_type} {joined}"),
            }
        }
        S::CreateView { name, .. } => format!("CREATE VIEW {name}"),
        other => truncate(&other.to_string(), 80),
    };
    truncate(&raw, 120)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    /// Guide 9: 5 valid statements + 1 bogus → 5 processed, 1 error.
    #[test]
    fn parse_resilience_skips_bad_statement() {
        let sql = "\
CREATE TABLE a (id INTEGER PRIMARY KEY);
CREATE TABLE b (id INTEGER PRIMARY KEY, a_id INTEGER REFERENCES a(id));
ALTER TABLE a ADD COLUMN name TEXT;
ALTER TABLE b ADD COLUMNX nope TEXT;
CREATE INDEX idx_b_a ON b(a_id);
ALTER TABLE a ADD COLUMN email TEXT;
";
        let parsed = parse_sql_text(sql, DbDialect::PostgreSql);
        assert_eq!(parsed.parse_errors, 1, "one bogus statement");
        assert_eq!(parsed.statements.len(), 5);
    }

    #[test]
    fn python_sql_extraction_finds_runsql_and_execute() {
        let py = r#"
class Migration(migrations.Migration):
    operations = [
        migrations.RunSQL(sql="""
            CREATE TABLE t (id INTEGER PRIMARY KEY);
        """),
        migrations.RunSQL("ALTER TABLE t ADD COLUMN x TEXT;"),
    ]
"#;
        let found = extract_python_sql(py);
        assert_eq!(found.len(), 2, "got {found:?}");
        assert!(found[0].contains("CREATE TABLE t"));
        assert!(found[1].contains("ALTER TABLE t ADD COLUMN x"));

        let alembic = "def upgrade():\n    op.execute(\"CREATE TABLE u (id INTEGER)\")\n";
        let found = extract_python_sql(alembic);
        assert_eq!(found.len(), 1);
        assert!(found[0].contains("CREATE TABLE u"));
    }
}
