//! Schema composition engine (sub-phase 1.10): `MutableSchema`
//! in-memory state, the DDL statement applier, Kahn topological
//! ordering over migration predecessors (version_order tiebreak),
//! orphan skipping, and cycle exclusion (logged, never fatal).

mod alter;
mod order;

pub use order::{compose_all, topo_order, ComposeReport, TopoOutcome};

use sqlparser::ast::{
    ColumnDef, ColumnOption, Expr, Ident, ObjectName, ObjectType, Statement, TableConstraint,
};
use std::collections::{HashMap, HashSet};

/// `(schema_name, table_name)` — schema defaults to `"public"`.
pub type TableKey = (String, String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConstraintKind {
    Pk,
    Fk,
    Unique,
    Check,
}

impl ConstraintKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pk => "PK",
            Self::Fk => "FK",
            Self::Unique => "UNIQUE",
            Self::Check => "CHECK",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutableColumn {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub default_value: Option<String>,
    pub is_primary_key: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutableConstraint {
    pub name: Option<String>,
    pub kind: ConstraintKind,
    pub columns: Vec<String>,
    pub ref_table: Option<TableKey>,
    pub ref_columns: Option<Vec<String>>,
    pub cascade_delete: Option<String>,
    pub cascade_update: Option<String>,
    pub is_deferrable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutableTable {
    pub schema_name: String,
    pub name: String,
    /// Ordered columns; position (1-based) is index + 1.
    pub columns: Vec<MutableColumn>,
    pub constraints: Vec<MutableConstraint>,
    /// True once created by a migration (SAMI checks assume data).
    pub has_data: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutableIndex {
    pub name: String,
    pub table: TableKey,
    pub columns: Vec<String>,
    pub unique: bool,
    pub concurrently: bool,
}

#[derive(Debug, Default)]
pub struct MutableSchema {
    pub tables: HashMap<TableKey, MutableTable>,
    pub indexes: HashMap<String, MutableIndex>,
    pub views: Vec<String>,
}

fn ident(id: &Ident) -> String {
    id.value.clone()
}

/// `(schema, table)` from a possibly-qualified object name:
/// `t` → (public, t); `s.t` → (s, t); `db.s.t` → (s, t).
pub fn object_key(name: &ObjectName) -> TableKey {
    let parts: Vec<String> = name.0.iter().map(ident).collect();
    match parts.len() {
        0 => ("public".to_string(), String::new()),
        1 => ("public".to_string(), parts[0].clone()),
        2 => (parts[0].clone(), parts[1].clone()),
        _ => (
            parts[parts.len() - 2].clone(),
            parts[parts.len() - 1].clone(),
        ),
    }
}

fn deferrable(characteristics: &Option<sqlparser::ast::ConstraintCharacteristics>) -> bool {
    characteristics
        .as_ref()
        .and_then(|c| c.deferrable)
        .unwrap_or(false)
}

fn fk_constraint(
    name: Option<String>,
    columns: Vec<String>,
    foreign_table: &ObjectName,
    referred_columns: &[Ident],
    on_delete: &Option<sqlparser::ast::ReferentialAction>,
    on_update: &Option<sqlparser::ast::ReferentialAction>,
    is_deferrable: bool,
) -> MutableConstraint {
    MutableConstraint {
        name,
        kind: ConstraintKind::Fk,
        columns,
        ref_table: Some(object_key(foreign_table)),
        ref_columns: Some(referred_columns.iter().map(ident).collect()),
        cascade_delete: on_delete.as_ref().map(|a| a.to_string()),
        cascade_update: on_update.as_ref().map(|a| a.to_string()),
        is_deferrable,
    }
}

/// Scan column options into nullability/default/PK + inline
/// constraints (UNIQUE / FK / CHECK declared on the column).
fn scan_options(
    col: &mut MutableColumn,
    inline: &mut Vec<MutableConstraint>,
    options: &[ColumnOption],
    constraint_name: &Option<String>,
) {
    for option in options {
        match option {
            ColumnOption::NotNull => col.nullable = false,
            ColumnOption::Null => col.nullable = true,
            ColumnOption::Default(expr) => col.default_value = Some(expr.to_string()),
            ColumnOption::Unique { is_primary, .. } => {
                if *is_primary {
                    col.is_primary_key = true;
                    inline.push(MutableConstraint {
                        name: constraint_name.clone(),
                        kind: ConstraintKind::Pk,
                        columns: vec![col.name.clone()],
                        ref_table: None,
                        ref_columns: None,
                        cascade_delete: None,
                        cascade_update: None,
                        is_deferrable: false,
                    });
                } else {
                    inline.push(MutableConstraint {
                        name: constraint_name.clone(),
                        kind: ConstraintKind::Unique,
                        columns: vec![col.name.clone()],
                        ref_table: None,
                        ref_columns: None,
                        cascade_delete: None,
                        cascade_update: None,
                        is_deferrable: false,
                    });
                }
            }
            ColumnOption::ForeignKey {
                foreign_table,
                referred_columns,
                on_delete,
                on_update,
                characteristics,
            } => inline.push(fk_constraint(
                constraint_name.clone(),
                vec![col.name.clone()],
                foreign_table,
                referred_columns,
                on_delete,
                on_update,
                deferrable(characteristics),
            )),
            ColumnOption::Check(_) => inline.push(MutableConstraint {
                name: constraint_name.clone(),
                kind: ConstraintKind::Check,
                columns: vec![col.name.clone()],
                ref_table: None,
                ref_columns: None,
                cascade_delete: None,
                cascade_update: None,
                is_deferrable: false,
            }),
            _ => {}
        }
    }
}

fn column_from_def(cd: &ColumnDef) -> (MutableColumn, Vec<MutableConstraint>) {
    let mut col = MutableColumn {
        name: ident(&cd.name),
        data_type: cd.data_type.to_string(),
        nullable: true,
        default_value: None,
        is_primary_key: false,
    };
    let mut inline: Vec<MutableConstraint> = Vec::new();
    for opt_def in &cd.options {
        let cname = opt_def.name.as_ref().map(ident);
        scan_options(
            &mut col,
            &mut inline,
            std::slice::from_ref(&opt_def.option),
            &cname,
        );
    }
    (col, inline)
}

fn table_constraint(tc: &TableConstraint) -> Option<MutableConstraint> {
    match tc {
        TableConstraint::PrimaryKey {
            name,
            columns,
            characteristics,
            ..
        } => Some(MutableConstraint {
            name: name.as_ref().map(ident),
            kind: ConstraintKind::Pk,
            columns: columns.iter().map(ident).collect(),
            ref_table: None,
            ref_columns: None,
            cascade_delete: None,
            cascade_update: None,
            is_deferrable: deferrable(characteristics),
        }),
        TableConstraint::ForeignKey {
            name,
            columns,
            foreign_table,
            referred_columns,
            on_delete,
            on_update,
            characteristics,
        } => Some(fk_constraint(
            name.as_ref().map(ident),
            columns.iter().map(ident).collect(),
            foreign_table,
            referred_columns,
            on_delete,
            on_update,
            deferrable(characteristics),
        )),
        TableConstraint::Unique {
            name,
            index_name,
            columns,
            ..
        } => Some(MutableConstraint {
            name: name.as_ref().or(index_name.as_ref()).map(ident),
            kind: ConstraintKind::Unique,
            columns: columns.iter().map(ident).collect(),
            ref_table: None,
            ref_columns: None,
            cascade_delete: None,
            cascade_update: None,
            is_deferrable: false,
        }),
        TableConstraint::Check { name, .. } => Some(MutableConstraint {
            name: name.as_ref().map(ident),
            kind: ConstraintKind::Check,
            columns: Vec::new(),
            ref_table: None,
            ref_columns: None,
            cascade_delete: None,
            cascade_update: None,
            is_deferrable: false,
        }),
        _ => None,
    }
}

fn fix_pk_flags(table: &mut MutableTable) {
    let pk_cols: HashSet<String> = table
        .constraints
        .iter()
        .filter(|c| c.kind == ConstraintKind::Pk)
        .flat_map(|c| c.columns.iter().cloned())
        .collect();
    if pk_cols.is_empty() {
        return;
    }
    for col in &mut table.columns {
        if pk_cols.contains(&col.name) {
            col.is_primary_key = true;
            col.nullable = false;
        }
    }
}

impl MutableSchema {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn table(&self, key: &TableKey) -> Option<&MutableTable> {
        self.tables.get(key)
    }

    pub fn apply(&mut self, stmt: &Statement) {
        match stmt {
            Statement::CreateTable(ct) => self.create_table(ct),
            Statement::AlterTable {
                name, operations, ..
            } => {
                self.alter_table(name, operations);
            }
            Statement::Drop {
                object_type, names, ..
            } => match object_type {
                ObjectType::Table => {
                    for name in names {
                        self.tables.remove(&object_key(name));
                    }
                }
                ObjectType::Index => {
                    for name in names {
                        if let Some(last) = name.0.last() {
                            self.indexes.remove(&ident(last));
                        }
                    }
                }
                ObjectType::View => {
                    let dropped: HashSet<String> = names.iter().map(|n| object_key(n).1).collect();
                    self.views.retain(|v| !dropped.contains(v));
                }
                _ => {}
            },
            Statement::CreateIndex(ci) => {
                let table = object_key(&ci.table_name);
                let name = ci.name.as_ref().map_or_else(
                    || format!("{}_{}", table.1, ci.columns.len()),
                    |n| object_key(n).1,
                );
                let columns = ci
                    .columns
                    .iter()
                    .map(|o| match &o.expr {
                        Expr::Identifier(id) => ident(id),
                        other => other.to_string(),
                    })
                    .collect();
                self.indexes.insert(
                    name.clone(),
                    MutableIndex {
                        name,
                        table,
                        columns,
                        unique: ci.unique,
                        concurrently: ci.concurrently,
                    },
                );
            }
            Statement::CreateView { name, .. } => {
                self.views.push(object_key(name).1);
            }
            _ => {}
        }
    }
}
