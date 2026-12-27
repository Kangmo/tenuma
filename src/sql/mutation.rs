//! A native back edge drives each mutation. Evaluate predicates and stage
//! the entire write set before exposing a change to the transaction.
use super::*;
use crate::jit_emitter::{operations, Context, Emitter, MachineCode};
use plsql::PlException;
use std::{collections::HashMap, sync::OnceLock};

struct Mutation;
struct Frame<'a, 'b> {
    store: &'a Store,
    table: &'a Table,
    predicate: Option<PreparedExpr>,
    positions: &'a mut dyn Iterator<Item = usize>,
    index: usize,
    columns: &'b [String],
    rows: &'b [Vec<Expr>],
    assignments: Vec<(usize, PreparedExpr)>,
    keys: Vec<Vec<usize>>,
    inserted: Vec<Vec<Value>>,
    changed: HashMap<usize, Vec<Value>>,
    deleted: Vec<usize>,
    error: Option<String>,
}
impl Context for Mutation {
    type Frame<'a, 'b: 'a> = Frame<'a, 'b>;
    fn fail<'a, 'b: 'a>(frame: &mut Frame<'a, 'b>, error: PlException) {
        frame.error = Some(error.to_ora_string());
    }
}
operations!(Mutation, Frame);
#[derive(Clone, Copy)]
enum Kind {
    Insert,
    Update,
    Delete,
}
type Site = OnceLock<Result<MachineCode<Mutation>, PlException>>;

fn compile(kind: Kind) -> Result<MachineCode<Mutation>, PlException> {
    let mut code = Emitter::<Mutation>::new();
    let head = code.label();
    let done = code.label();
    code.bind(head);
    code.call(done, |frame: &mut Frame| {
        let Some(index) = frame.positions.next() else {
            return Ok(false);
        };
        frame.index = index;
        Ok(true)
    });
    code.if_false(done);
    if !matches!(kind, Kind::Insert) {
        code.call(done, |frame: &mut Frame| {
            let row = RowCtx::new(&frame.table.cols, &frame.table.rows[frame.index], &[]);
            Ok(frame
                .predicate
                .as_mut()
                .is_none_or(|expr| expr.matches(&row)))
        });
        code.if_false(head);
    }
    match kind {
        Kind::Insert => code.call(done, |f: &mut Frame| {
            let row = RowCtx::new(&f.table.cols, &[], &[]);
            let full = build_insert_row(f.table, f.columns, &f.rows[f.index], &row);
            let existing = f.table.rows.iter().chain(&f.inserted);
            validate_with_keys(f.store, f.table, &full, existing, None, &f.keys)
                .map_err(|e| PlException::from_ora_message(&e))?;
            f.inserted.push(full);
            Ok(true)
        }),
        Kind::Update => code.call(done, |f: &mut Frame| {
            let old = &f.table.rows[f.index];
            let row = RowCtx::new(&f.table.cols, old, &[]);
            let mut candidate = old.clone();
            for (column, expr) in &mut f.assignments {
                candidate[*column] = expr.evaluate(&row);
            }
            let visible = f
                .table
                .rows
                .iter()
                .enumerate()
                .map(|(i, v)| f.changed.get(&i).unwrap_or(v));
            validate_with_keys(
                f.store,
                f.table,
                &candidate,
                visible,
                Some(f.index),
                &f.keys,
            )
            .map_err(|e| PlException::from_ora_message(&e))?;
            f.changed.insert(f.index, candidate);
            Ok(true)
        }),
        Kind::Delete => code.call(done, |f: &mut Frame| {
            f.deleted.push(f.index);
            Ok(true)
        }),
    }
    code.jump(head);
    code.bind(done);
    code.finish()
}
impl<'a, 'b: 'a> Frame<'a, 'b> {
    fn new(
        store: &'a Store,
        table: &'a Table,
        positions: &'a mut dyn Iterator<Item = usize>,
    ) -> Self {
        Self {
            store,
            table,
            positions,
            index: 0,
            predicate: None,
            columns: &[],
            rows: &[],
            assignments: Vec::new(),
            keys: Vec::new(),
            inserted: Vec::new(),
            changed: HashMap::new(),
            deleted: Vec::new(),
            error: None,
        }
    }
    fn execute(&mut self, kind: Kind) -> Result<(), String> {
        static INSERT: Site = Site::new();
        static UPDATE: Site = Site::new();
        static DELETE: Site = Site::new();
        let site = match kind {
            Kind::Insert => &INSERT,
            Kind::Update => &UPDATE,
            Kind::Delete => &DELETE,
        };
        let code = site
            .get_or_init(|| compile(kind))
            .as_ref()
            .map_err(PlException::to_ora_string)?;
        code.run(self);
        if native::tracing() {
            eprintln!("sql-native: mutation bytes={}", code.byte_count);
        }
        self.error.take().map_or(Ok(()), Err)
    }
}

pub(super) fn insert(
    store: &Store,
    table: &Table,
    columns: &[String],
    rows: &[Vec<Expr>],
) -> Result<Vec<Vec<Value>>, String> {
    let mut indices = 0..rows.len();
    let mut frame = Frame::new(store, table, &mut indices);
    frame.columns = columns;
    frame.rows = rows;
    frame.keys = unique_keys(table);
    frame.inserted.reserve(rows.len());
    frame.execute(Kind::Insert)?;
    Ok(frame.inserted)
}

pub(super) fn update(
    store: &mut Store,
    name: &str,
    assignments: &[(String, Expr)],
    condition: Option<&Expr>,
) -> String {
    let Some(target) = store.db.table(name) else {
        return format!("ORA-00942: table or view does not exist ({name})");
    };
    Update::bind(target, name, assignments, condition, PreparedExpr::new).execute(store)
}

pub(super) struct Update<'a> {
    name: &'a str,
    condition: Option<&'a Expr>,
    predicate: Option<PreparedExpr>,
    assignments: Vec<(usize, PreparedExpr)>,
}

impl<'a> Update<'a> {
    pub(super) fn bind(
        target: &Table,
        name: &'a str,
        assignments: &'a [(String, Expr)],
        condition: Option<&'a Expr>,
        mut prepare: impl FnMut(&'a Expr) -> PreparedExpr,
    ) -> Self {
        let assignments = assignments
            .iter()
            .filter_map(|(name, expr)| Some((col_index(target, name)?, prepare(expr))))
            .collect();
        Self {
            name,
            condition,
            predicate: condition.map(prepare),
            assignments,
        }
    }
    pub(super) fn execute(self, store: &mut Store) -> String {
        let Self {
            name,
            condition,
            predicate,
            assignments,
        } = self;
        let hits = store.candidates(name, condition);
        let Some(target) = store.db.table(name) else {
            return format!("ORA-00942: table or view does not exist ({name})");
        };
        let mut keys = unique_keys(target);
        // The current version remains exclusively borrowed until publication.
        // No staged row can change an unassigned key. All other constraints
        // still see earlier staged updates and skip just the current row.
        let target = if !keys.is_empty() && !hits.as_ref().is_some_and(Vec::is_empty) {
            keys.retain(|key| match key.as_slice() {
                [column] if !assignments.iter().any(|(slot, _)| slot == column) => {
                    !store.distinct_numeric_column(name, *column)
                }
                _ => true,
            });
            store.db.table(name).expect("lookup retains the table")
        } else {
            target
        };
        let mut positions = crate::store::positions(target.rows.len(), hits.as_deref());
        let mut frame = Frame::new(store, target, &mut positions);
        frame.predicate = predicate;
        frame.assignments = assignments;
        frame.keys = keys;
        if let Err(e) = frame.execute(Kind::Update) {
            return e;
        }
        let count = frame.changed.len();
        if count > 0 {
            store.replace_rows(name, frame.changed);
        }
        if let Err(e) = store.finish_statement() {
            return storage_error(e);
        }
        format!("{count} row{} updated", if count == 1 { "" } else { "s" })
    }
}

pub(super) fn delete(store: &mut Store, name: &str, condition: Option<&Expr>) -> String {
    let mut count = 0;
    if let Some(target) = store.db.table(name) {
        let mut positions = 0..target.rows.len();
        let mut frame = Frame::new(store, target, &mut positions);
        frame.predicate = condition.map(PreparedExpr::new);
        if let Err(e) = frame.execute(Kind::Delete) {
            return e;
        }
        count = frame.deleted.len();
        if count != 0 {
            let mut deleted = frame.deleted.into_iter().peekable();
            let mut index = 0;
            store.db.table_mut(name).unwrap().rows.retain(|_| {
                let keep = deleted.next_if_eq(&index).is_none();
                index += 1;
                keep
            });
        }
    }
    if let Err(e) = store.finish_statement() {
        return storage_error(e);
    }
    format!("{count} row{} deleted", if count == 1 { "" } else { "s" })
}
