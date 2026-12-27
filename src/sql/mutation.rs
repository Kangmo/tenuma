//! A native back edge drives each mutation. Evaluate predicates and stage
//! the entire write set before exposing a change to the transaction.
use super::*;
use crate::jit_emitter::{operations, Context, Emitter, MachineCode};
use crate::store::{positions, Positions, Replacement, Undo};
use plsql::PlException;
use std::{collections::HashMap, sync::OnceLock};

pub(super) type Assignment = (usize, PreparedExpr);

#[cfg(test)]
thread_local! {
    pub(super) static LAST_PREDICATE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static MUTATION_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

struct Mutation;
struct Frame<'a, 'b> {
    db: &'a crate::store::Db,
    table: &'a Table,
    predicate: Option<&'a mut PreparedExpr>,
    positions: Positions<'a>,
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
    #[cfg(test)]
    fn on_invoke() {
        MUTATION_CALLS.set(MUTATION_CALLS.get() + 1);
    }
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
    // Select the action at compilation. The generated back edge drives
    // one candidate per call, even when a residual rejects the row.
    match kind {
        Kind::Insert => code.call(done, |f: &mut Frame| f.step(Frame::stage_insert)),
        Kind::Update => code.call(done, |f: &mut Frame| f.step(Frame::stage_update)),
        Kind::Delete => code.call(done, |f: &mut Frame| {
            f.step(|frame, index| {
                if frame.matching_row(index).is_some() {
                    frame.deleted.push(index);
                }
                Ok(())
            })
        }),
    }
    code.if_false(done);
    code.jump(head);
    code.bind(done);
    code.finish()
}

impl<'a> Frame<'a, '_> {
    fn step(
        &mut self,
        action: impl FnOnce(&mut Self, usize) -> Result<(), String>,
    ) -> crate::jit_emitter::Eval {
        let Some(index) = self.positions.next() else {
            return Ok(false);
        };
        action(self, index).map_err(|error| PlException::from_ora_message(&error))?;
        Ok(self.positions.len() != 0)
    }

    fn stage_insert(&mut self, index: usize) -> Result<(), String> {
        if let Some(rows) = self.rows {
            let row = RowCtx::new(&self.table.cols, &[], &[]);
            let values = rows[index].iter().map(|expr| eval(expr, &row));
            self.inserted
                .push(build_insert_row(self.table, self.columns, values));
        }
        // Prepared literal rows are already in their final layout.
        // Only the validated prefix is visible to the next candidate.
        let existing = self.table.rows.iter().chain(&self.inserted[..index]);
        self.rules
            .validate_all(self.db, self.table, &self.inserted[index], existing, None)
    }

    fn matching_row(&mut self, index: usize) -> Option<RowCtx<'a, 'a>> {
        let row = RowCtx::new(&self.table.cols, &self.table.rows[index], &[]);
        self.predicate
            .as_deref_mut()
            .is_none_or(|expr| {
                #[cfg(test)]
                LAST_PREDICATE.set(std::ptr::from_ref::<PreparedExpr>(expr).addr());
                expr.matches(&row)
            })
            .then_some(row)
    }

    fn stage_update(&mut self, index: usize) -> Result<(), String> {
        let Some(row) = self.matching_row(index) else {
            return Ok(());
        };
        let old = row.vals;
        // A malformed stored row must fail before any cell is published.
        if old.len() < self.table.cols.len()
            && self
                .assignments
                .iter()
                .any(|(column, _)| *column >= old.len())
        {
            return Err("ORA-00947: not enough values in stored row".into());
        }
        if let Some(cells) = self.cells.as_deref_mut() {
            let start = cells.len();
            for (column, expr) in self.assignments.iter_mut() {
                cells.push(Replacement::Cell {
                    row: index,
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
        let mut candidate = old.to_vec();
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
            Some(index),
            self.pending_keys.iter().copied(),
        )?;
        self.changed.insert(index, candidate);
        Ok(())
    }
}

impl<'a, 'b: 'a> Frame<'a, 'b> {
    fn new(
        db: &'a crate::store::Db,
        table: &'a Table,
        positions: Positions<'a>,
        rules: &'a WriteRules,
    ) -> Self {
        Self {
            db,
            table,
            positions,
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
    let rules = WriteRules::bind(table);
    let mut frame = Frame::new(&store.db, table, positions(rows.len(), None), &rules);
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
        let mut frame = Frame::new(&store.db, target, positions(self.rows.len(), None), rules);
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
    .and_then(|mut update| update.execute(store, &mut Undo::default(), &rules, &mut bound))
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
        &mut self,
        store: &mut Store,
        undo: &mut Undo,
        rules: &WriteRules,
        bound: &mut [Assignment],
    ) -> Result<usize, String> {
        let replacements = &mut undo.changes;
        let start = replacements.len();
        let slot = self.slot;
        let assignments = &mut bound[self.assignment_range.clone()];
        let target = &store.db.tables[slot];
        let mut pending_keys = Vec::new();
        // The current version remains exclusively borrowed until publication.
        // A key can only conflict with a different row. Check the live
        // count here because earlier statements may have inserted rows.
        // No staged row can change an unassigned key.
        // An unrelated key proof can evict the probe index. Finish all
        // proofs before taking the slice used by the native loop.
        if !rules.keys.is_empty()
            && target.rows.len() > 1
            && !store
                .lookups
                .probe(target, self.probe.as_ref())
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
            let hits = store.lookups.probe(target, self.probe.as_ref());
            let positions = positions(target.rows.len(), hits);
            let mut frame = Frame::new(&store.db, target, positions, rules);
            frame.predicate = self.predicate.as_mut();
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
        let positions = positions(target.rows.len(), None);
        let rules = WriteRules::default();
        let mut predicate = condition.map(PreparedExpr::new);
        let mut frame = Frame::new(&store.db, target, positions, &rules);
        frame.predicate = predicate.as_mut();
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

#[test]
fn native_mutations_use_one_call_per_candidate_including_rejections() {
    let mut store = Store::memory();
    let mut check = |sql: &str, expected: &str, calls: usize| {
        MUTATION_CALLS.set(0);
        let actual = run_sql_with(sql, &mut store);
        assert_eq!(actual, expected, "{sql}");
        assert_eq!(MUTATION_CALLS.get(), calls, "{sql}");
    };
    check(
        "create table t(id int primary key,n int not null)",
        "Table T created",
        0,
    );
    check("update t set n=1", "0 rows updated", 1);
    check("delete from t", "0 rows deleted", 1);
    let rows = (0..64)
        .map(|i| format!("({i},{i})"))
        .collect::<Vec<_>>()
        .join(",");
    check(
        &format!("insert into t values{rows}"),
        "64 rows inserted",
        64,
    );
    check("update t set n=n+1 where id=2", "1 row updated", 1);
    check("update t set n=8 where id=2 and n>9", "0 rows updated", 1);
    check("update t set n=8 where id=90", "0 rows updated", 1);
    check("update t set n=0 where n>60", "3 rows updated", 64);
    check("delete from t where n>60", "0 rows deleted", 64);
    check("delete from t where n=0", "4 rows deleted", 64);
    check(
        "select count(*) from t",
        "1 rows selected.\nCOUNT(*)\n60\n",
        0,
    );
}

#[test]
fn prepared_mutations_stop_on_the_first_fault_and_restore_prior_changes() {
    use super::batch::{parse_batch, Batch};
    let mut store = Store::memory();
    assert_eq!(
        run_sql_with("create table t(id int primary key,n int)", &mut store),
        "Table T created"
    );
    let statements = parse_batch(
        &[
            "insert into t values(1,10),(2,20)",
            "update t set n=n+1 where id=2",
            "insert into t values(3,30),(2,40),(4,50)",
            "update t set n=n-1",
        ],
        1,
    )
    .unwrap();
    let batch = Batch::prepare_executable(&mut store, &statements, 1).unwrap();
    MUTATION_CALLS.set(0);
    assert!(batch.execute().unwrap_err().starts_with("ORA-00001"));
    // Two inserts, two scanned rows and two insert attempts before abort.
    assert_eq!(MUTATION_CALLS.get(), 6);
    assert!(store.db.table("T").unwrap().rows.is_empty());
}
