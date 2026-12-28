//! Lock-risk classification of DDL statements (sub-phase 1.10),
//! per-dialect rules from the guide's PG/MySQL/SQLite tables.
//! A migration file's risk is the max over its statements.
//! DB `lock_risk` CHECK allows only LOW/MEDIUM/HIGH, so the
//! guide's NONE tier maps to LOW. Approximations (documented):
//! PG version-dependent ADD COLUMN rewrite risk is treated as LOW
//! (PG 11+ behaviour); FK adds are HIGH because sqlparser 0.49
//! does not surface NOT VALID distinctly here.

use super::DbDialect;
use sqlparser::ast::{
    AlterColumnOperation, AlterTableOperation, ObjectType, Statement, TableConstraint,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LockRisk {
    Low,
    Medium,
    High,
}

impl LockRisk {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "LOW",
            Self::Medium => "MEDIUM",
            Self::High => "HIGH",
        }
    }
}

/// Max risk over all statements in a migration file (empty → LOW).
pub fn file_risk(statements: &[Statement], dialect: DbDialect) -> LockRisk {
    statements
        .iter()
        .map(|s| statement_risk(s, dialect.lock_family()))
        .max()
        .unwrap_or(LockRisk::Low)
}

pub fn statement_risk(stmt: &Statement, family: &str) -> LockRisk {
    match stmt {
        Statement::CreateTable(_) => LockRisk::Low,
        Statement::CreateIndex(ci) => {
            if ci.concurrently {
                LockRisk::Low
            } else {
                LockRisk::Medium
            }
        }
        Statement::Drop { object_type, .. } => match object_type {
            ObjectType::Table => {
                if family == "mysql" {
                    LockRisk::Medium
                } else {
                    LockRisk::High
                }
            }
            ObjectType::Index => LockRisk::Medium,
            _ => LockRisk::Low,
        },
        Statement::Truncate { .. } => LockRisk::High,
        Statement::AlterTable { operations, .. } => alter_risk(operations, family),
        _ => LockRisk::Low,
    }
}

fn alter_risk(operations: &[AlterTableOperation], family: &str) -> LockRisk {
    let mut risk = LockRisk::Low;
    for op in operations {
        let r = match op {
            AlterTableOperation::AddColumn { column_def, .. } => {
                let has_notnull = column_def
                    .options
                    .iter()
                    .any(|o| matches!(o.option, sqlparser::ast::ColumnOption::NotNull));
                let has_default = column_def
                    .options
                    .iter()
                    .any(|o| matches!(o.option, sqlparser::ast::ColumnOption::Default(_)));
                if family == "mysql" || (family == "sqlite" && has_notnull && !has_default) {
                    LockRisk::Medium
                } else {
                    LockRisk::Low
                }
            }
            AlterTableOperation::DropColumn { .. } => {
                if family == "sqlite" {
                    LockRisk::High
                } else {
                    LockRisk::Medium
                }
            }
            AlterTableOperation::AddConstraint(tc) => match tc {
                TableConstraint::ForeignKey { .. } => {
                    if family == "mysql" {
                        LockRisk::Medium
                    } else {
                        LockRisk::High
                    }
                }
                TableConstraint::PrimaryKey { .. } => LockRisk::High,
                _ => LockRisk::Medium,
            },
            AlterTableOperation::AlterColumn {
                op: AlterColumnOperation::SetDataType { .. },
                ..
            } => LockRisk::High,
            AlterTableOperation::AlterColumn { .. } => LockRisk::Low,
            AlterTableOperation::DropPrimaryKey => LockRisk::High,
            AlterTableOperation::RenameColumn { .. } => {
                if family == "sqlite" {
                    LockRisk::Medium
                } else {
                    LockRisk::Low
                }
            }
            AlterTableOperation::RenameTable { .. } => LockRisk::Low,
            AlterTableOperation::DropConstraint { .. } => LockRisk::Medium,
            _ => LockRisk::Low,
        };
        risk = risk.max(r);
    }
    risk
}
