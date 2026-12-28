//! Column locations belong to the bound schema. Values, uniqueness proofs
//! and references are checked against the executing transaction.
use super::Statement;
use super::{col_index, eval, keys_match, RowCtx, Table, Value};
use crate::store::{CommitError, Db, Store};

// Resolve declarations even for empty tables. Missing columns cannot be
// treated as NULL values in an otherwise valid child key.
fn check_key(table: &Table, names: &[String]) -> Result<(), String> {
    if names.is_empty() {
        return Err("ORA-02291: empty key".into());
    }
    for (i, name) in names.iter().enumerate() {
        if col_index(table, name).is_none()
            || names[..i]
                .iter()
                .any(|other| other.eq_ignore_ascii_case(name))
        {
            return Err(format!(
                "ORA-02291: invalid key column {}.{name}",
                table.name
            ));
        }
    }
    Ok(())
}

struct Reference<'a> {
    parent: &'a Table,
    slots: Vec<(usize, usize)>,
}

impl<'a> Reference<'a> {
    fn bind(db: &'a Db, child: &Table, key: &super::ast::ForeignKey) -> Result<Self, String> {
        check_key(child, &key.cols)?;
        let parent = db
            .table(&key.ref_table)
            .ok_or_else(|| "ORA-02291: referenced table missing".to_string())?;
        let target = if key.ref_cols.is_empty() {
            &parent.constraints.primary_key
        } else {
            &key.ref_cols
        };
        let mut slots = Vec::with_capacity(key.cols.len());
        let mut inline = parent
            .cols
            .iter()
            .enumerate()
            .filter(|(_, col)| col.primary_key);
        if !target.is_empty() {
            check_key(parent, target)?;
        }
        let missing = || "ORA-02291: referenced key missing".to_string();
        if !target.is_empty() && target.len() != key.cols.len() {
            return Err(missing());
        }
        for (i, name) in key.cols.iter().enumerate() {
            let local = col_index(child, name).ok_or_else(missing)?;
            let remote = if target.is_empty() {
                inline.next().map(|(slot, _)| slot)
            } else {
                col_index(parent, &target[i])
            };
            slots.push((local, remote.ok_or_else(missing)?));
        }
        if target.is_empty() && inline.next().is_some() {
            return Err(missing());
        }
        Ok(Self { parent, slots })
    }

    fn validate(&self, row: &[Value]) -> Result<(), String> {
        if self
            .slots
            .iter()
            .any(|&(local, _)| row.get(local).is_some_and(Value::is_null))
        {
            return Ok(());
        }
        let found = self.parent.rows.iter().any(|parent| {
            self.slots.iter().all(|&(local, remote)| {
                row.get(local)
                    .zip(parent.get(remote))
                    .is_some_and(|(a, b)| super::cmp_val(a, b) == std::cmp::Ordering::Equal)
            })
        });
        if found {
            Ok(())
        } else {
            Err("ORA-02291: integrity constraint violated - parent key not found".into())
        }
    }
}

// Bind once per key for a full publication scan. Single-row writes share
// the resolver and the parent lookup with the commit and recovery paths.
fn validate_references<'r>(
    db: &Db,
    table: &Table,
    rows: impl Iterator<Item = &'r [Value]> + Clone,
) -> Result<(), String> {
    for key in &table.constraints.foreign_keys {
        let reference = Reference::bind(db, table, key)?;
        for row in rows.clone() {
            reference.validate(row)?;
        }
    }
    Ok(())
}

pub(crate) fn validate_database(db: &Db) -> Result<(), String> {
    for table in &db.tables {
        let rules = &table.constraints;
        if !rules.primary_key.is_empty() {
            check_key(table, &rules.primary_key)?;
        }
        for names in &rules.unique_sets {
            check_key(table, names)?;
        }
        validate_references(db, table, table.rows.iter().map(Vec::as_slice))?;
    }
    Ok(())
}

pub(super) fn commit(store: &mut Store) -> Result<(), String> {
    store.commit_checked().map_err(|error| match error {
        CommitError::Reference(message) => message,
        CommitError::Storage(error) => super::storage_error(error),
    })
}

pub(super) fn needs_snapshot(stmt: &Statement, store: &Store) -> bool {
    if !store.local_autocommit() {
        return false;
    }
    // DDL can invalidate a key before the first child row exists.
    if matches!(
        stmt,
        Statement::CreateTable(..) | Statement::RenameColumn(..) | Statement::DropColumn(..)
    ) {
        return true;
    }
    matches!(
        stmt,
        Statement::Update(..)
            | Statement::Delete(..)
            | Statement::Merge { .. }
            | Statement::UpdateFrom { .. }
            | Statement::DeleteUsing { .. }
            | Statement::Truncate(_)
            | Statement::DropTable(..)
            | Statement::RenameTable(..)
            | Statement::ModifyColumn(..)
            | Statement::CreateSynonym(..)
            | Statement::DropSynonym(_)
            | Statement::CreateDatabase(_)
            | Statement::DropDatabase(_)
    ) && store
        .db
        .tables
        .iter()
        .any(|table| !table.constraints.foreign_keys.is_empty())
}

pub(super) fn checked_write(stmt: &Statement, store: &mut Store) -> String {
    // Keep the candidate detached from the local file until it passes the
    // same reference check as an explicit COMMIT. Unchanged tables share
    // their storage. A failure leaves live tables and savepoints untouched.
    let mut candidate = Store::memory();
    candidate.db = store.db.clone();
    candidate.reply_limit = store.reply_limit;
    let reply = super::exec_native(stmt, &mut candidate);
    if reply.starts_with("ORA-") {
        return reply;
    }
    if let Err(error) = validate_database(&candidate.db) {
        return error;
    }
    if let Err(error) = store.save_database(&candidate.db) {
        return super::storage_error(error);
    }
    store.db = candidate.db;
    reply
}

#[derive(Default)]
pub(super) struct WriteRules {
    pub(super) keys: Vec<Vec<usize>>,
    required: Vec<usize>,
    checked: Vec<usize>,
}

impl WriteRules {
    pub(super) fn bind(table: &Table) -> Self {
        #[cfg(test)]
        super::KEY_BINDS.set(super::KEY_BINDS.get() + 1);
        let mut rules = Self::default();
        let constraints = &table.constraints;
        for (slot, column) in table.cols.iter().enumerate() {
            if column.unique || column.primary_key {
                rules.keys.push(vec![slot]);
            }
            if column.not_null
                || column.primary_key
                || constraints
                    .primary_key
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&column.name))
            {
                rules.required.push(slot);
            }
            if column.check.is_some() {
                rules.checked.push(slot);
            }
        }
        let primary = (!constraints.primary_key.is_empty()).then_some(&constraints.primary_key);
        for names in primary.into_iter().chain(&constraints.unique_sets) {
            if let Some(slots) = names.iter().map(|name| col_index(table, name)).collect() {
                rules.keys.push(slots);
            }
        }
        rules
    }

    pub(super) fn needs_row(&self, table: &Table) -> bool {
        !self.checked.is_empty()
            || !table.constraints.checks.is_empty()
            || !table.constraints.foreign_keys.is_empty()
    }

    pub(super) fn validate_required(
        &self,
        table: &Table,
        is_null: impl Fn(usize) -> bool,
    ) -> Result<(), String> {
        for &slot in &self.required {
            if is_null(slot) {
                return Err(format!(
                    "ORA-01400: cannot insert NULL into ({})",
                    table.cols[slot].name
                ));
            }
        }
        Ok(())
    }

    // Updates pass only keys that were not proved distinct on the live
    // version. All other writes check every key in declaration order.
    pub(super) fn validate<'row, 'key>(
        &self,
        db: &Db,
        table: &Table,
        candidate: &[Value],
        existing: impl Iterator<Item = &'row Vec<Value>> + Clone,
        skip: Option<usize>,
        keys: impl Iterator<Item = &'key [usize]>,
    ) -> Result<(), String> {
        self.validate_required(table, |i| candidate.get(i).is_none_or(Value::is_null))?;
        for key in keys {
            if key
                .iter()
                .any(|&i| candidate.get(i).is_none_or(Value::is_null))
            {
                continue;
            }
            for (index, other) in existing.clone().enumerate() {
                if Some(index) != skip && keys_match(candidate, other, key) {
                    return Err("ORA-00001: unique constraint violated".into());
                }
            }
        }
        let ctx = RowCtx::new(&table.cols, candidate, &[]);
        let checks = self
            .checked
            .iter()
            .map(|&slot| table.cols[slot].check.as_ref().expect("bound column check"));
        for check in checks.chain(&table.constraints.checks) {
            if matches!(eval(check, &ctx), Value::Bool(false)) {
                return Err("ORA-02290: check constraint violated".into());
            }
        }
        validate_references(db, table, std::iter::once(candidate))
    }

    pub(super) fn validate_all<'a>(
        &self,
        db: &Db,
        table: &Table,
        candidate: &[Value],
        existing: impl Iterator<Item = &'a Vec<Value>> + Clone,
        skip: Option<usize>,
    ) -> Result<(), String> {
        self.validate(
            db,
            table,
            candidate,
            existing,
            skip,
            self.keys.iter().map(Vec::as_slice),
        )
    }
}

#[test]
fn set_writes_bind_once_per_destination_and_reject_partial_results() {
    use super::{run_sql_with, Store, KEY_BINDS};
    let mut store = Store::memory();
    for sql in [
        "create table inputrows(k int,v int)",
        "insert into inputrows values (1,11),(2,12),(3,13)",
        "create table dest(k int primary key,v int not null check(v>0))",
        "create table mirror(k int primary key,v int not null)",
    ] {
        assert!(!run_sql_with(sql, &mut store).starts_with("ORA-"));
    }
    let mut binds = Vec::new();
    for (sql, reply) in [
        ("insert into dest select k,v from inputrows", "3 rows inserted"),
        ("update dest set v=inputrows.v+5 from inputrows where dest.k=inputrows.k", "3 rows updated"),
        ("merge into dest d using inputrows s on (d.k=s.k) when matched then update set v=s.v", "3 rows updated"),
        ("insert all into mirror values(k,v) into dest values(k+10,v) select k,v from inputrows", "6 rows inserted"),
        ("insert all into mirror values(k+8,v) into dest values(k+20,null) select k,v from inputrows", "ORA-01400: cannot insert NULL into (V)"),
        ("update dest set v=2-inputrows.k from inputrows where dest.k=inputrows.k", "ORA-02290: check constraint violated"),
    ] {
        KEY_BINDS.set(0);
        assert_eq!(run_sql_with(sql, &mut store), reply, "{sql}");
        binds.push(KEY_BINDS.get());
    }
    assert_eq!(
        run_sql_with("select count(*) from mirror", &mut store),
        "1 rows selected.\nCOUNT(*)\n3\n"
    );
    assert_eq!(
        run_sql_with("select v from dest where k=1", &mut store),
        "1 rows selected.\nV\n11.000000000000000\n"
    );
    assert_eq!(binds, [1, 1, 1, 2, 2, 1]);
}
