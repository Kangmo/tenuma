//! A native back edge drives each mutation. Evaluate predicates and stage
//! the entire write set before exposing a change to the transaction.
use super::*;
use crate::jit_emitter::{operations, Context, Emitter, MachineCode};
use crate::store::{Replacement, Undo};
use plsql::PlException;
use std::{collections::HashMap, sync::OnceLock};

pub(super) type Assignment = (usize, PreparedExpr);

struct Mutation;
struct Frame<'a, 'b> {
    db: &'a crate::store::Db,
    table: &'a Table,
    predicate: Option<PreparedExpr>,
    positions: &'a mut dyn Iterator<Item = usize>,
    index: usize,
    columns: &'b [usize],
    rows: Option<&'b [Vec<Expr>]>,
    assignments: &'a mut [Assignment],
    rules: &'a WriteRules,
    pending_keys: Vec<&'a [usize]>,
    inserted: Vec<Vec<Value>>,
    changed: HashMap<usize, Vec<Value>>,
    cells: Option<&'a mut Vec<Replacement>>,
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
pub(super) enum Kind {
    Insert,
    Update,
    Delete,
}

impl Kind {
    fn parts(self, count: usize, buffer: &mut itoa::Buffer) -> (&str, &'static str) {
        let (single, plural) = match self {
            Self::Insert => ("1 row inserted", " rows inserted"),
            Self::Update => ("1 row updated", " rows updated"),
            Self::Delete => ("1 row deleted", " rows deleted"),
        };
        if count == 1 {
            ("", single)
        } else {
            (buffer.format(count), plural)
        }
    }

    pub(super) fn write_reply(
        self,
        count: usize,
        out: &mut impl std::fmt::Write,
    ) -> std::fmt::Result {
        let mut buffer = itoa::Buffer::new();
        let (digits, suffix) = self.parts(count, &mut buffer);
        out.write_str(digits)?;
        out.write_str(suffix)
    }

    pub(super) fn reply(self, count: usize) -> String {
        let mut buffer = itoa::Buffer::new();
        let (digits, suffix) = self.parts(count, &mut buffer);
        let mut reply = String::with_capacity(digits.len() + suffix.len());
        reply.push_str(digits);
        reply.push_str(suffix);
        reply
    }
}

type Site = OnceLock<Result<MachineCode<Mutation>, PlException>>;

fn kernel(kind: Kind) -> Result<&'static MachineCode<Mutation>, String> {
    static INSERT: Site = Site::new();
    static UPDATE: Site = Site::new();
    static DELETE: Site = Site::new();
    let site = match kind {
        Kind::Insert => &INSERT,
        Kind::Update => &UPDATE,
        Kind::Delete => &DELETE,
    };
    site.get_or_init(|| compile(kind))
        .as_ref()
        .map_err(PlException::to_ora_string)
}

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
            if let Some(rows) = f.rows {
                let row = RowCtx::new(&f.table.cols, &[], &[]);
                let values = rows[f.index].iter().map(|expr| eval(expr, &row));
                f.inserted
                    .push(build_insert_row(f.table, f.columns, values));
            }
            // Prepared literal rows are already in their final layout.
            // Only the validated prefix is visible to the next candidate.
            let existing = f.table.rows.iter().chain(&f.inserted[..f.index]);
            f.rules
                .validate_all(f.db, f.table, &f.inserted[f.index], existing, None)
                .map_err(|e| PlException::from_ora_message(&e))?;
            Ok(true)
        }),
        Kind::Update => code.call(done, |frame: &mut Frame| {
            frame
                .stage_update()
                .map_err(|e| PlException::from_ora_message(&e))?;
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

impl Frame<'_, '_> {
    fn stage_update(&mut self) -> Result<(), String> {
        let old = &self.table.rows[self.index];
        // A malformed stored row must fail before any cell is published.
        if old.len() < self.table.cols.len()
            && self
                .assignments
                .iter()
                .any(|(column, _)| *column >= old.len())
        {
            return Err("ORA-00947: not enough values in stored row".into());
        }
        let row = RowCtx::new(&self.table.cols, old, &[]);
        if let Some(cells) = self.cells.as_deref_mut() {
            let start = cells.len();
            for (column, expr) in self.assignments.iter_mut() {
                cells.push(Replacement::Cell {
                    row: self.index,
                    column: *column,
                    value: expr.evaluate(&row),
                });
            }
            // All assignments read the original row. The last assignment
            // to a repeated column supplies its value for validation.
            return self.rules.validate_required(self.table, |slot| {
                cells[start..]
                    .iter()
                    .rev()
                    .find_map(|change| match change {
                        Replacement::Cell { column, value, .. } if *column == slot => Some(value),
                        _ => None,
                    })
                    .or_else(|| old.get(slot))
                    .is_none_or(Value::is_null)
            });
        }
        let mut candidate = old.clone();
        for (column, expr) in self.assignments.iter_mut() {
            candidate[*column] = expr.evaluate(&row);
        }
        let visible = self
            .table
            .rows
            .iter()
            .enumerate()
            .map(|(i, v)| self.changed.get(&i).unwrap_or(v));
        self.rules.validate(
            self.db,
            self.table,
            &candidate,
            visible,
            Some(self.index),
            self.pending_keys.iter().copied(),
        )?;
        self.changed.insert(self.index, candidate);
        Ok(())
    }
}

impl<'a, 'b: 'a> Frame<'a, 'b> {
    fn new(
        db: &'a crate::store::Db,
        table: &'a Table,
        positions: &'a mut dyn Iterator<Item = usize>,
        rules: &'a WriteRules,
    ) -> Self {
        Self {
            db,
            table,
            positions,
            index: 0,
            predicate: None,
            columns: &[],
            rows: None,
            assignments: &mut [],
            rules,
            pending_keys: Vec::new(),
            inserted: Vec::new(),
            changed: HashMap::new(),
            cells: None,
            deleted: Vec::new(),
            error: None,
        }
    }
    fn execute(&mut self, kind: Kind) -> Result<(), String> {
        let code = kernel(kind)?;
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
    let slots = write_slots(table, columns.iter())?;
    let mut indices = 0..rows.len();
    let rules = WriteRules::bind(table);
    let mut frame = Frame::new(&store.db, table, &mut indices, &rules);
    frame.columns = &slots;
    frame.rows = Some(rows);
    frame.inserted.reserve(rows.len());
    frame.execute(Kind::Insert)?;
    Ok(frame.inserted)
}

pub(super) struct Insert<'a> {
    name: &'a str,
    rows: Vec<Vec<Value>>,
}

impl<'a> Insert<'a> {
    pub(super) fn bind(target: &Table, stmt: &'a Statement) -> Result<Option<Self>, String> {
        let Statement::Insert(name, columns, rows) = stmt else {
            return Ok(None);
        };
        let slots = write_slots(target, columns.iter())?;
        // Batch::prepare excludes defaults. No SQL expression or write
        // may be executed while the statement is being bound.
        if !rows.iter().flatten().all(|e| matches!(e, Expr::Lit(_))) {
            return Ok(None);
        }
        let schema = RowCtx::new(&target.cols, &[], &[]);
        let rows = rows
            .iter()
            .map(|row| {
                let values = row.iter().map(|expr| eval(expr, &schema));
                build_insert_row(target, &slots, values)
            })
            .collect();
        Ok(Some(Self { name, rows }))
    }

    pub(super) fn prepare(&self) -> Result<(), String> {
        kernel(Kind::Insert).map(|_| ())
    }

    pub(super) fn execute(self, store: &mut Store, rules: &WriteRules) -> Result<usize, String> {
        let target = store.db.table(self.name).expect("bound batch table");
        let mut indices = 0..self.rows.len();
        let mut frame = Frame::new(&store.db, target, &mut indices, rules);
        frame.inserted = self.rows;
        frame.execute(Kind::Insert)?;
        publish_inserts(store, self.name, frame.inserted).map(|rows| rows.len())
    }
}

pub(super) fn update(
    store: &mut Store,
    name: &str,
    assignments: &[(String, Expr)],
    condition: Option<&Expr>,
) -> String {
    let Some(slot) = store.db.table_slot(name) else {
        return format!("ORA-00942: table or view does not exist ({name})");
    };
    let target = &store.db.tables[slot];
    let rules = WriteRules::bind(target);
    let mut bound = Vec::with_capacity(assignments.len());
    Update::bind(
        target,
        slot,
        assignments,
        condition,
        &mut bound,
        PreparedExpr::new,
    )
    .and_then(|update| update.execute(store, &mut Undo::default(), &rules, &mut bound))
    .map_or_else(|error| error, |count| Kind::Update.reply(count))
}

pub(super) struct Update {
    pub(super) slot: usize,
    probe: Option<crate::store::Probe>,
    predicate: Option<PreparedExpr>,
    // A range stays valid as later statements extend the worker's buffer.
    assignment_range: std::ops::Range<usize>,
}

impl Update {
    pub(super) fn bind<'a>(
        target: &Table,
        slot: usize,
        assignments: &'a [(String, Expr)],
        condition: Option<&'a Expr>,
        bound: &mut Vec<Assignment>,
        mut prepare: impl FnMut(&'a Expr) -> PreparedExpr,
    ) -> Result<Self, String> {
        let first = bound.len();
        for (name, expr) in assignments {
            bound.push((write_slot(target, name)?, prepare(expr)));
        }
        Ok(Self {
            slot,
            probe: condition.and_then(|expr| crate::store::Probe::bind(target, expr)),
            predicate: condition.map(prepare),
            assignment_range: first..bound.len(),
        })
    }

    pub(super) fn prepare(
        &mut self,
        schema: &RowCtx,
        bound: &mut [Assignment],
    ) -> Result<(), String> {
        kernel(Kind::Update)?;
        if let Some(predicate) = &mut self.predicate {
            predicate.prepare(schema)?;
        }
        for (_, assignment) in &mut bound[self.assignment_range.clone()] {
            assignment.prepare(schema)?;
        }
        Ok(())
    }

    pub(super) fn execute(
        self,
        store: &mut Store,
        undo: &mut Undo,
        rules: &WriteRules,
        bound: &mut [Assignment],
    ) -> Result<usize, String> {
        let replacements = &mut undo.changes;
        let start = replacements.len();
        let Self {
            slot,
            probe,
            predicate,
            assignment_range,
        } = self;
        let assignments = &mut bound[assignment_range];
        let target = &store.db.tables[slot];
        let mut pending_keys = Vec::new();
        // The current version remains exclusively borrowed until publication.
        // No staged row can change an unassigned key. All other constraints
        // still see earlier staged updates and skip just the current row.
        // An unrelated key proof can evict the probe index. Finish all
        // proofs before taking the slice used by the native loop.
        if !rules.keys.is_empty()
            && !store
                .lookups
                .probe(target, probe.as_ref())
                .is_some_and(|hits| hits.len() == 0)
        {
            for key in &rules.keys {
                if let [column] = key.as_slice() {
                    if !assignments.iter().any(|(slot, _)| slot == column)
                        && store.lookups.distinct_numeric_column(target, *column)
                    {
                        continue;
                    }
                }
                pending_keys.push(key.as_slice());
            }
        }
        // Only NOT NULL checks remain when all uniqueness proofs succeeded
        // and no expression or reference needs a complete candidate.
        let width = assignments.len();
        let use_cells = width != 0 && pending_keys.is_empty() && !rules.needs_row(target);
        let changed = {
            let hits = store.lookups.probe(target, probe.as_ref());
            let mut positions = crate::store::positions(target.rows.len(), hits);
            let mut frame = Frame::new(&store.db, target, &mut positions, rules);
            frame.predicate = predicate;
            frame.assignments = assignments;
            frame.pending_keys = pending_keys;
            if use_cells {
                frame.cells = Some(replacements);
            }
            frame.execute(Kind::Update)?;
            frame.changed
        };
        let count = if use_cells {
            (replacements.len() - start) / width
        } else {
            replacements.extend(
                changed
                    .into_iter()
                    .map(|(pos, row)| Replacement::Row(pos, row)),
            );
            replacements.len() - start
        };
        if count > 0 {
            store.replace_rows(slot, undo);
        }
        store.finish_statement().map_err(storage_error)?;
        Ok(count)
    }
}

pub(super) fn delete(store: &mut Store, name: &str, condition: Option<&Expr>) -> String {
    let mut count = 0;
    if let Some(target) = store.db.table(name) {
        let mut positions = 0..target.rows.len();
        let rules = WriteRules::default();
        let mut frame = Frame::new(&store.db, target, &mut positions, &rules);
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
    Kind::Delete.reply(count)
}

#[test]
fn affected_row_replies_preserve_counts_and_plurality() {
    for (kind, verb) in [
        (Kind::Insert, "inserted"),
        (Kind::Update, "updated"),
        (Kind::Delete, "deleted"),
    ] {
        for count in [0, 1, 2, 9, 10, 99, 100, usize::MAX] {
            let noun = if count == 1 { "row" } else { "rows" };
            let reply = kind.reply(count);
            assert_eq!(reply, format!("{count} {noun} {verb}"));
            assert_eq!(reply.capacity(), reply.len());
        }
    }
}
