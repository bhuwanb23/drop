# B72 · Database/Migration Blindness — Solution

Severity: MEDIUM-HIGH. Category: 14 Environment and process. Form: design only, no code.

## Problem

- The database has state that outlives the app, engine-level constraints, and changes that may not be reversible.
- The knowledge graph indexes code only. Tables, columns, constraints, and indexes are missing, so the agent cannot query them.
- Typical faults: wrong migration order, dropped data, broken foreign keys, foreign keys without an index, partial applies on engines that cannot roll back schema changes.

## Solution: Schema-Aware Migration Intelligence (SAMI)

### Principle: the schema is a first-class graph layer

Schema entities become typed nodes with edges, next to code entities in the knowledge graph. Questions like "which tables point to this column?" become fast graph queries.

### Building the schema graph

- **From migration files**: parse SQL and ORM migrations (Alembic, Django, Rails, Prisma, Flyway, Liquibase) with Tree-sitter. Each file yields typed operations: create table, add/drop column, create index, add FK, drop table. Also build a migration order graph from explicit `depends_on` or version timestamps. Keep version IDs.
- **From the live database** (when a DB URL exists): read tables, columns, constraints, and indexes from the system catalogs of Postgres, MySQL, SQLite, or SQL Server.
- **Reconcile**: the live schema is the current truth. Differences mean unapplied migrations, out-of-band changes, or a partly applied migration. Report this before any database edit.

### Schema graph node types

- TABLE (has columns, constraints, indexes) with an estimated row count.
- COLUMN (type, nullability, default, position).
- CONSTRAINT (primary key, foreign key, unique, check); an FK has a REFERENCES edge to the target column.
- INDEX (type, columns, unique).
- VIEW (reads tables).
- MIGRATION (version, file, applied time) with PRECEDES and creates/modifies/drops edges.

The REFERENCES edge makes "what breaks if I drop this column?" a reverse traversal in about 1ms (source estimate).

### Order validation before creating a migration

1. Version monotonicity: a new migration must sort after all unapplied ones. Otherwise ORDERING_CONFLICT.
2. Dependency consistency: each new FK target must exist at the new migration's position. Otherwise DEPENDENCY_VIOLATION.
3. Rollback inverse: a down migration must undo every create, add, and index with the matching drop. Missing parts -> INCOMPLETE_ROLLBACK.

### Five mandatory safety checks before apply

All must pass. There is no warn-and-continue.

1. **Data preservation**: dropping a column or table that holds rows, or changing a column type -> BLOCK. Require a backup or transform step, or explicit developer approval that the data is expendable.
2. **FK impact**: traverse REFERENCES to the target. Dropping or renaming it needs the referencing FKs dropped or updated first, in the right order.
3. **Index on foreign keys**: a new FK column with no index -> add an index to the plan right after the FK. The developer can remove it.
4. **NOT NULL on an existing table**: a new NOT NULL column with no default fails on existing rows. Rewrite to three steps: add nullable, backfill, set NOT NULL.
5. **DDL atomicity**: Postgres, SQLite, and SQL Server can roll back schema changes in a transaction. MySQL and MariaDB commit each DDL statement, so rewrite each step to be idempotent (check before apply).

### Impact on code and queries

- **ORM models**: schema change -> find model entities linked to the table in the code graph -> add to the MUST EDIT set in the dependency plan (B55). Update them in the same commit as the migration.
- **Raw SQL**: search string literals for the changed name. This is a candidate list for the developer, not an automatic edit.
- **New FK and N+1**: if the ORM loads the relation lazily and existing code loops over the parent while reading the child, issue an advisory: consider eager loading. Not a block.

## Impact (source estimates)

Bad migrations are blocked before apply. Data loss from schema edits is structurally prevented. Estimates come from the source, not from measurements.
