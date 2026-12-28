//! CREATE/ALTER TABLE appliers (split from compose.rs for the
//! ≤400-line rule). Child module: full private access.

use super::*;
use sqlparser::ast::{AlterColumnOperation, AlterTableOperation, CreateTable, ObjectName};

impl MutableSchema {
    pub(super) fn create_table(&mut self, ct: &CreateTable) {
        let key = object_key(&ct.name);
        let mut columns: Vec<MutableColumn> = Vec::new();
        let mut constraints: Vec<MutableConstraint> = Vec::new();
        for cd in &ct.columns {
            let (col, mut inline) = column_from_def(cd);
            columns.push(col);
            constraints.append(&mut inline);
        }
        for tc in &ct.constraints {
            if let Some(c) = table_constraint(tc) {
                constraints.push(c);
            }
        }
        let mut table = MutableTable {
            schema_name: key.0.clone(),
            name: key.1.clone(),
            columns,
            constraints,
            has_data: true,
        };
        fix_pk_flags(&mut table);
        self.tables.insert(key, table);
    }

    pub(super) fn alter_table(&mut self, name: &ObjectName, operations: &[AlterTableOperation]) {
        let mut key = object_key(name);
        for op in operations {
            match op {
                AlterTableOperation::AddColumn { column_def, .. } => {
                    let (col, inline) = column_from_def(column_def);
                    if let Some(table) = self.tables.get_mut(&key) {
                        if !table.columns.iter().any(|c| c.name == col.name) {
                            table.columns.push(col);
                        }
                        table.constraints.extend(inline);
                        fix_pk_flags(table);
                    }
                }
                AlterTableOperation::DropColumn { column_name, .. } => {
                    let dropped = ident(column_name);
                    if let Some(table) = self.tables.get_mut(&key) {
                        table.columns.retain(|c| c.name != dropped);
                        table.constraints.retain(|c| !c.columns.contains(&dropped));
                    }
                }
                AlterTableOperation::RenameColumn {
                    old_column_name,
                    new_column_name,
                } => {
                    let (old, new) = (ident(old_column_name), ident(new_column_name));
                    if let Some(table) = self.tables.get_mut(&key) {
                        for col in &mut table.columns {
                            if col.name == old {
                                col.name.clone_from(&new);
                            }
                        }
                        for constraint in &mut table.constraints {
                            for c in constraint.columns.iter_mut() {
                                if *c == old {
                                    c.clone_from(&new);
                                }
                            }
                            if let Some(refs) = constraint.ref_columns.as_mut() {
                                for r in refs.iter_mut() {
                                    if *r == old {
                                        r.clone_from(&new);
                                    }
                                }
                            }
                        }
                    }
                }
                AlterTableOperation::RenameTable { table_name } => {
                    let new_name = table_name.0.last().map_or_else(|| key.1.clone(), ident);
                    let new_key = (key.0.clone(), new_name);
                    if let Some(mut table) = self.tables.remove(&key) {
                        table.name.clone_from(&new_key.1);
                        self.tables.insert(new_key.clone(), table);
                    }
                    key = new_key;
                }
                AlterTableOperation::AddConstraint(tc) => {
                    if let Some(c) = table_constraint(tc) {
                        if let Some(table) = self.tables.get_mut(&key) {
                            table.constraints.push(c);
                            fix_pk_flags(table);
                        }
                    }
                }
                AlterTableOperation::DropConstraint { name, .. } => {
                    let dropped = ident(name);
                    if let Some(table) = self.tables.get_mut(&key) {
                        table
                            .constraints
                            .retain(|c| c.name.as_deref() != Some(dropped.as_str()));
                    }
                }
                AlterTableOperation::DropPrimaryKey => {
                    if let Some(table) = self.tables.get_mut(&key) {
                        table.constraints.retain(|c| c.kind != ConstraintKind::Pk);
                        for col in &mut table.columns {
                            col.is_primary_key = false;
                        }
                    }
                }
                AlterTableOperation::RenameConstraint { old_name, new_name } => {
                    let (old, new) = (ident(old_name), ident(new_name));
                    if let Some(table) = self.tables.get_mut(&key) {
                        for c in &mut table.constraints {
                            if c.name.as_deref() == Some(old.as_str()) {
                                c.name = Some(new.clone());
                            }
                        }
                    }
                }
                AlterTableOperation::ChangeColumn {
                    old_name,
                    new_name,
                    data_type,
                    options,
                    ..
                } => {
                    let (old, new) = (ident(old_name), ident(new_name));
                    if let Some(table) = self.tables.get_mut(&key) {
                        let mut inline: Vec<MutableConstraint> = Vec::new();
                        for col in table.columns.iter_mut() {
                            if col.name == old {
                                col.name.clone_from(&new);
                                col.data_type = data_type.to_string();
                                scan_options(col, &mut inline, options, &None);
                            }
                        }
                        table.constraints.extend(inline);
                    }
                }
                AlterTableOperation::AlterColumn { column_name, op } => {
                    let target = ident(column_name);
                    if let Some(table) = self.tables.get_mut(&key) {
                        for col in table.columns.iter_mut() {
                            if col.name != target {
                                continue;
                            }
                            match op {
                                AlterColumnOperation::SetNotNull => col.nullable = false,
                                AlterColumnOperation::DropNotNull => col.nullable = true,
                                AlterColumnOperation::SetDefault { value } => {
                                    col.default_value = Some(value.to_string());
                                }
                                AlterColumnOperation::DropDefault => {
                                    col.default_value = None;
                                }
                                AlterColumnOperation::SetDataType { data_type, .. } => {
                                    col.data_type = data_type.to_string();
                                }
                                _ => {}
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
