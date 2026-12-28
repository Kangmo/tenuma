//! Atomic native batches for independent single-table statements.
//! The exclusive borrow spans binding and publication. Each worker gets
//! disjoint tables from the same version. Rollback uses a scoped undo log.
use super::mutation::{Assignment, Insert, Kind, Update};
use super::{ast::Expr, exec_stmt, plsql::PlException, Statement, Store};
use super::{prepared::Templates, RowCtx, WriteRules};
use crate::capacity::Capacity;
use crate::jit_emitter::{operations, Context, Emitter, MachineCode};
use crate::mlir::direct::{FilterTemplates, Plan};
use crate::store::{Partition, Undo};
use std::collections::VecDeque;
use std::fmt::Write;
mod parallel;
mod replies;
pub(crate) use parallel::check_limits;
use replies::Lane;
pub use replies::ReplyBuffers;

const MAX_WORKERS: usize = 64;
const NOT_LOCAL: &str = "ORA-02070: batch requires independent resident table operations";

/// Parse independent SQL inputs for Batch::prepare. Each input is a whole
/// statement. The binder checks table dependencies before execution.
pub fn parse_batch(sql: &[&str], workers: usize) -> Result<Vec<Statement>, String> {
    parallel::check_limits(sql.len(), workers)?;
    let chunk = sql.len().div_ceil(workers);
    let mut parsed = Vec::with_capacity(sql.len());
    parsed.resize_with(sql.len(), || Statement::Empty);
    parallel::run(
        sql.chunks(chunk).zip(parsed.chunks_mut(chunk)),
        |(text, slots)| {
            for (sql, slot) in text.iter().zip(slots) {
                let tokens = super::lexer::Lexer::new(sql).tokens();
                let statement = super::parser::Parser::new(tokens).parse();
                if let Statement::Error(error) = statement {
                    return Err(error);
                }
                *slot = statement;
            }
            Ok(())
        },
    )?;
    Ok(parsed)
}

// Restrict the dependency proof to expressions with no session state,
// subqueries or external calls. Everything else uses the ordinary SQL API.
fn local(expr: &Expr) -> bool {
    match expr {
        Expr::Col(_) | Expr::Lit(_) => true,
        Expr::Bin { left, right, .. } => local(left) && local(right),
        Expr::Un { inner, .. } | Expr::IsNull { expr: inner, .. } => local(inner),
        Expr::Call {
            name,
            args,
            distinct: false,
        } => super::is_count_star(name, args) && args.iter().all(local),
        _ => false,
    }
}

fn source(stmt: &Statement) -> Option<&str> {
    match stmt {
        Statement::Select {
            tables,
            joins,
            select_exprs,
            where_expr,
            group_by,
            having,
            for_update,
            grouping_sets,
            sample,
            connect_by,
            connect_start,
            pivot,
            model_rules,
            derived,
            ..
        } if tables.len() == 1
            && joins.is_empty()
            && derived.is_empty()
            && group_by.is_empty()
            && having.is_none()
            && grouping_sets.is_empty()
            && !for_update
            && sample.is_none()
            && connect_by.is_none()
            && connect_start.is_none()
            && pivot.is_none()
            && model_rules.is_empty()
            && where_expr.iter().all(local)
            && select_exprs.iter().all(local) =>
        {
            Some(&tables[0])
        }
        Statement::Update(name, set, condition)
            if set.iter().all(|(_, e)| local(e)) && condition.iter().all(local) =>
        {
            Some(name)
        }
        Statement::Insert(name, _, values) if values.iter().flatten().all(local) => Some(name),
        _ => None,
    }
}

struct Program;
struct Frame<'a, 'b> {
    store: &'a mut Store,
    sql: &'b [Statement],
    bindings: Bindings<'b>,
    selected: Vec<usize>,
    undo: &'a mut [Undo],
    replies: &'a mut Lane,
    budget: Option<&'a Capacity>,
    error: Option<String>,
}
impl Context for Program {
    type Frame<'a, 'b: 'a> = Frame<'a, 'b>;
    fn fail<'a, 'b: 'a>(frame: &mut Frame<'a, 'b>, error: PlException) {
        frame.error = Some(error.to_ora_string());
    }
}
operations!(Program, Frame);

impl Frame<'_, '_> {
    fn start_group(&mut self) {
        // Only the strict binder excludes generic statements. Its
        // writable groups cannot replace a table outside the journal.
        let scoped =
            self.bindings.strict && self.bindings.rules.front().is_some_and(Option::is_some);
        self.store.lookups.start_group(scoped);
    }

    fn reply(&mut self, output: Result<(), String>) -> crate::jit_emitter::Eval {
        if let Err(error) = output.and_then(|_| self.replies.record(self.budget)) {
            self.error = Some(error);
            return Ok(false);
        }
        Ok(true)
    }

    fn affected(&mut self, kind: Kind, result: Result<usize, String>) -> crate::jit_emitter::Eval {
        let output = result.and_then(|count| {
            kind.write_reply(count, &mut self.replies.text)
                .map_err(|_| crate::mlir::REPLY_TOO_LARGE.to_owned())
        });
        self.reply(output)
    }
}

#[derive(Default)]
struct Bindings<'a> {
    strict: bool,
    // One entry per table group, including read-only boundaries.
    rules: VecDeque<Option<WriteRules>>,
    reads: VecDeque<Plan<'a>>,
    writes: VecDeque<Update>,
    assignments: Vec<Assignment>,
    inserts: VecDeque<Insert<'a>>,
}

struct Destination {
    catalog_slot: usize,
    point_cells: usize,
}

struct Worker<'a> {
    bindings: Bindings<'a>,
    tables: Vec<Destination>,
    code: MachineCode<Program>,
    count: usize,
    reused: usize,
}

impl<'a> Worker<'a> {
    fn compile(
        store: &Store,
        sql: &'a [Statement],
        groups: Vec<(usize, Vec<usize>)>,
        strict: bool,
    ) -> Result<Self, String> {
        let mut emitter = Emitter::<Program>::new();
        let done = emitter.label();
        // All SET lists share one allocation in the order the native
        // worker consumes them. Keep the storage private to this worker.
        let assignment_count = groups
            .iter()
            .flat_map(|(_, indices)| indices)
            .map(|&index| match &sql[index] {
                Statement::Update(_, set, _) => set.len(),
                _ => 0,
            })
            .sum();
        let mut bindings = Bindings {
            strict,
            assignments: Vec::with_capacity(assignment_count),
            ..Bindings::default()
        };
        let mut count = 0;
        let mut reused = 0;
        let mut tables = Vec::new();
        for (table, indices) in groups {
            if !tables.is_empty() {
                // Each table occurs in exactly one group. No projected
                // value or undo entry borrows its candidate positions.
                emitter.call(done, |frame: &mut Frame| {
                    frame.bindings.rules.pop_front();
                    frame.start_group();
                    Ok(true)
                });
            }
            let schema = RowCtx::new(&store.db.tables[table].cols, &[], &[]);
            let mut rules = None;
            let mut templates = Templates::default();
            let mut filters = FilterTemplates::default();
            let mut prepare = |expr| templates.bind(expr, &schema);
            // Partition::take preserves this worker's group order, which
            // may differ from both the catalog and input statement order.
            let local_slot = tables.len();
            let first_assignment = bindings.assignments.len();
            count += indices.len();
            for index in indices {
                let stmt = &sql[index];
                if let Some(mut plan) =
                    Plan::bind_with(stmt, store, &mut prepare, Some(&mut filters))
                {
                    if strict {
                        plan.prepare(&schema)?;
                    }
                    bindings.reads.push_back(plan);
                    emitter.call(done, move |frame: &mut Frame| {
                        let reads = &mut frame.bindings.reads;
                        let plan = reads.front_mut().expect("bound read");
                        let output = plan.reply_into(
                            frame.store,
                            &mut frame.selected,
                            &mut frame.replies.text,
                        );
                        // Drop the finished plan in place, including its predicate scratch.
                        drop(reads.drain(..1));
                        frame.reply(output)
                    });
                } else if let Statement::Update(_, set, condition) = stmt {
                    let mut update = Update::bind(
                        &store.db.tables[table],
                        local_slot,
                        set,
                        condition.as_ref(),
                        &mut bindings.assignments,
                        &mut prepare,
                    )?;
                    if strict {
                        update.prepare(&schema, &mut bindings.assignments)?;
                    }
                    rules.get_or_insert_with(|| WriteRules::bind(&store.db.tables[table]));
                    bindings.writes.push_back(update);
                    emitter.call(done, move |frame: &mut Frame| {
                        let writes = &mut frame.bindings.writes;
                        let update = writes.front_mut().expect("bound update");
                        let rules = frame.bindings.rules[0]
                            .as_ref()
                            .expect("bound update rules");
                        let undo = &mut frame.undo[update.slot];
                        let output = update.execute(
                            frame.store,
                            undo,
                            rules,
                            &mut frame.bindings.assignments,
                        );
                        drop(writes.drain(..1));
                        frame.affected(Kind::Update, output)
                    });
                } else if let Some(insert) = Insert::bind(&store.db.tables[table], stmt)? {
                    if strict {
                        insert.prepare()?;
                    }
                    rules.get_or_insert_with(|| WriteRules::bind(&store.db.tables[table]));
                    bindings.inserts.push_back(insert);
                    emitter.call(done, move |frame: &mut Frame| {
                        let insert = frame.bindings.inserts.pop_front().unwrap();
                        let rules = frame.bindings.rules[0]
                            .as_ref()
                            .expect("bound insert rules");
                        let output = insert.execute(frame.store, rules);
                        frame.affected(Kind::Insert, output)
                    });
                } else if strict {
                    return Err(format!(
                        "ORA-02070: statement {} requires runtime binding",
                        index + 1
                    ));
                } else {
                    emitter.call(done, move |frame: &mut Frame| {
                        let output = exec_stmt(&frame.sql[index], frame.store);
                        let result = if output.starts_with("ORA-") {
                            Err(output)
                        } else {
                            frame
                                .replies
                                .text
                                .write_str(&output)
                                .map_err(|_| crate::mlir::REPLY_TOO_LARGE.to_owned())
                        };
                        frame.reply(result)
                    });
                }
                emitter.if_false(done);
            }
            tables.push(Destination {
                catalog_slot: table,
                point_cells: bindings.assignments.len() - first_assignment,
            });
            bindings.rules.push_back(rules);
            reused += templates.reused + filters.reused;
        }
        if super::native::tracing() {
            eprintln!("sql-native: templates statements={count} reused={reused}");
            eprintln!(
                "sql-native: bound reads={} updates={} inserts={}",
                bindings.reads.len(),
                bindings.writes.len(),
                bindings.inserts.len()
            );
        }
        emitter.bind(done);
        let code = emitter.finish().map_err(|e| e.to_ora_string())?;
        Ok(Self {
            tables,
            bindings,
            code,
            count,
            reused,
        })
    }

    fn run(
        &mut self,
        partition: &mut Partition,
        sql: &'a [Statement],
        budget: Option<&Capacity>,
        replies: &mut Lane,
    ) -> Result<(), String> {
        let store = &mut partition.store;
        replies.reset(self.count, store.reply_limit)?;
        let mut frame = Frame {
            store,
            bindings: std::mem::take(&mut self.bindings),
            sql,
            selected: Vec::new(),
            undo: &mut partition.undo,
            replies,
            budget,
            error: None,
        };
        frame.start_group();
        self.code.run(&mut frame);
        frame.store.lookups.release_group();
        if super::native::tracing() {
            eprintln!(
                "sql-native: batch bytes={} statements={}",
                self.code.byte_count, self.count
            );
        }
        if let Some(error) = frame.error {
            return Err(error);
        }
        Ok(())
    }
}

pub struct Batch<'a> {
    store: &'a mut Store,
    sql: &'a [Statement],
    workers: Vec<Worker<'a>>,
    // SQL index -> (worker, local statement ordinal).
    order: Vec<(usize, usize)>,
}

impl<'a> Batch<'a> {
    /// Compile table-local SQL against a resident store. Reject unproven
    /// dependencies before any worker runs. A batch never commits its caller.
    pub fn prepare(
        store: &'a mut Store,
        sql: &'a [Statement],
        workers: usize,
    ) -> Result<Self, String> {
        Self::compile(store, sql, workers, false)
    }

    /// Prepare a single-use executable batch without running any statements.
    /// Reject generic dispatch and compile all native paths, including typed
    /// numeric exits. Index probes and constraints see live data at execution.
    pub fn prepare_executable(
        store: &'a mut Store,
        sql: &'a [Statement],
        workers: usize,
    ) -> Result<Self, String> {
        Self::compile(store, sql, workers, true)
    }

    fn compile(
        store: &'a mut Store,
        sql: &'a [Statement],
        workers: usize,
        strict: bool,
    ) -> Result<Self, String> {
        parallel::check_limits(sql.len(), workers)?;
        let tables = &store.db.tables;
        if store.root().is_some()
            || !store.db.synonyms.is_empty()
            || tables
                .iter()
                .any(|t| !t.constraints.foreign_keys.is_empty())
        {
            return Err(NOT_LOCAL.into());
        }
        let mut order = Vec::with_capacity(sql.len());
        let mut by_table = vec![Vec::new(); tables.len()];
        for (index, statement) in sql.iter().enumerate() {
            let name = source(statement).ok_or(NOT_LOCAL)?;
            let slot = tables
                .iter()
                .position(|t| t.name.eq_ignore_ascii_case(name))
                .ok_or(NOT_LOCAL)?;
            let table = &tables[slot];
            if name.eq_ignore_ascii_case("DUAL")
                || !table.constraints.checks.is_empty()
                || table
                    .cols
                    .iter()
                    .any(|c| c.check.is_some() || c.default.is_some())
            {
                return Err(NOT_LOCAL.into());
            }
            order.push((slot, by_table[slot].len()));
            by_table[slot].push(index);
        }
        // Longest queues first. All operations on a table stay in SQL order.
        let mut queues: Vec<_> = by_table
            .into_iter()
            .enumerate()
            .filter(|(_, v)| !v.is_empty())
            .collect();
        queues.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
        let mut lanes = vec![(0usize, Vec::new()); workers.min(queues.len())];
        let mut routes = vec![(0, 0); tables.len()];
        for queue in queues {
            let (worker, (load, groups)) = lanes
                .iter_mut()
                .enumerate()
                .min_by_key(|(_, lane)| lane.0)
                .unwrap();
            routes[queue.0] = (worker, *load);
            *load += queue.1.len();
            groups.push(queue);
        }
        for (table, ordinal) in &mut order {
            let (worker, base) = routes[*table];
            *table = worker;
            *ordinal += base;
        }
        let workers = parallel::run(lanes, |(_, groups)| {
            Worker::compile(store, sql, groups, strict)
        })?;
        Ok(Self {
            store,
            sql,
            workers,
            order,
        })
    }

    pub fn workers(&self) -> usize {
        self.workers.len()
    }

    /// Number of scalar and filter sites reusing a kernel bound within the same table.
    pub fn reused_expressions(&self) -> usize {
        self.workers.iter().map(|w| w.reused).sum()
    }

    /// Number of direct reads, updates and literal inserts bound before execution.
    pub fn prebound_statements(&self) -> usize {
        self.workers
            .iter()
            .map(|w| w.bindings.reads.len() + w.bindings.writes.len() + w.bindings.inserts.len())
            .sum()
    }

    /// Materialize independent strings for callers that need owned results.
    pub fn execute(self) -> Result<Vec<String>, String> {
        let mut buffers = ReplyBuffers::default();
        let results = self.execute_into(&mut buffers)?;
        Ok(results.into_iter().map(str::to_owned).collect())
    }

    /// Borrow replies in SQL order until the caller reuses the buffers.
    /// The guards remain on the calling thread, even if a worker fails to
    /// start or unwinds. No table becomes visible until all workers finish.
    pub fn execute_into<'r>(
        mut self,
        buffers: &'r mut ReplyBuffers,
    ) -> Result<Vec<&'r str>, String> {
        // Reserve inter-statement newlines once. Each lane then charges
        // complete replies before pushing them into its private output.
        let limit = self.store.reply_limit;
        let budget = limit.map(Capacity::new);
        if budget
            .as_ref()
            .is_some_and(|bytes| !bytes.consume(self.sql.len().saturating_sub(1)))
        {
            return Err(crate::mlir::REPLY_TOO_LARGE.into());
        }
        let mut slots: Vec<_> = self.store.db.tables.iter_mut().map(Some).collect();
        let mut partitions: Vec<_> = self
            .workers
            .iter()
            .map(|worker| {
                let mut partition = Partition::default();
                partition.store.reply_limit = limit;
                for dest in &worker.tables {
                    let slot = slots[dest.catalog_slot].take().unwrap();
                    partition.take(slot, dest.point_cells);
                }
                partition
            })
            .collect();
        let sql = self.sql;
        if buffers.lanes.len() < self.workers.len() {
            buffers.lanes.resize_with(self.workers.len(), Lane::default);
        }
        parallel::run(
            self.workers
                .iter_mut()
                .zip(&mut partitions)
                .zip(&mut buffers.lanes),
            |((worker, workspace), lane)| worker.run(workspace, sql, budget.as_ref(), lane),
        )?;
        let result = self
            .order
            .into_iter()
            .map(|(worker, ordinal)| buffers.lanes[worker].get(ordinal))
            .collect();
        for partition in &mut partitions {
            partition.publish = true;
        }
        Ok(result)
    }
}

#[test]
fn native_worker_evaluates_update_predicates_in_place() {
    use super::{mutation::LAST_PREDICATE, run_sql_with};

    let mut store = Store::memory();
    assert_eq!(
        run_sql_with("create table t(id int, qty int, prev int)", &mut store),
        "Table T created"
    );
    assert_eq!(
        run_sql_with("insert into t values(1,24,null),(2,40,5)", &mut store),
        "2 rows inserted"
    );
    let sql = parse_batch(
        &[
            "update t set qty=0 where id=10",
            "update t set qty=qty-3,prev=qty where prev is null",
            "select qty,prev from t where id=1",
        ],
        1,
    )
    .unwrap();
    let mut worker = Worker::compile(&store, &sql, vec![(0, vec![0, 1, 2])], true).unwrap();
    let update = worker.bindings.writes.back().unwrap();
    let start = std::ptr::from_ref(update).addr();
    let binding = start..start + std::mem::size_of_val(update);
    let mut partition = Partition::default();
    partition.take(&mut store.db.tables[0], 0);
    let mut lane = Lane::default();
    LAST_PREDICATE.set(0);
    worker.run(&mut partition, &sql, None, &mut lane).unwrap();
    assert_eq!(lane.get(0), "0 rows updated");
    assert_eq!(lane.get(1), "1 row updated");
    assert_eq!(
        lane.get(2),
        "1 rows selected.\nQTY | PREV\n21.000000000000000 | 24.000000000000000\n"
    );
    assert!(binding.contains(&LAST_PREDICATE.get()), "predicate moved");
}

#[test]
fn native_worker_releases_indexes_at_table_boundaries() {
    use super::{ast::Value, run_sql_with};
    use std::sync::Arc;

    let mut store = Store::memory();
    for name in ["a", "b"] {
        let ddl = format!("create table {name}(id int, qty int)");
        assert!(run_sql_with(&ddl, &mut store).contains("created"));
        store.db.table_mut(name).unwrap().rows = (0..128)
            .map(|i| vec![Value::Int(i), Value::Int(i + 1)])
            .collect();
    }
    let sql = parse_batch(
        &[
            "select qty from a where id=7",
            "select qty from b where id=7",
            "update a set qty=9 where id=7",
            "select qty from a where id=7",
            "select qty from b where id=999",
        ],
        1,
    )
    .unwrap();
    let groups = vec![(0, vec![0, 2, 3]), (1, vec![1, 4])];
    let mut worker = Worker::compile(&store, &sql, groups, true).unwrap();
    let mut lane = Lane::default();
    let mut partition = Partition::default();
    for slot in &mut store.db.tables {
        partition.take(slot, 0);
    }
    worker.run(&mut partition, &sql, None, &mut lane).unwrap();
    let store = &partition.store;
    assert_eq!(lane.get(0), "1 rows selected.\nQTY\n8.000000000000000\n");
    assert_eq!(lane.get(1), "1 row updated");
    assert_eq!(lane.get(2), "1 rows selected.\nQTY\n9.000000000000000\n");
    assert_eq!(lane.get(3), lane.get(0));
    assert_eq!(lane.get(4), "0 rows selected.\n");
    assert_eq!(Arc::weak_count(&store.db.tables[0]), 0, "finished group");
    assert_eq!(Arc::weak_count(&store.db.tables[1]), 1, "current group");
}

#[test]
fn bind_write_constraints_once_per_written_table() {
    use super::{run_sql_with, KEY_BINDS};
    let mut store = Store::memory();
    for sql in [
        "create table stock(id int,qty int)",
        "create table ledger(id int primary key,v int not null)",
        "create table prices(id int primary key)",
        "insert into prices values(1)",
    ] {
        assert!(!run_sql_with(sql, &mut store).starts_with("ORA-"));
    }
    let sql = parse_batch(
        &[
            "insert into stock values(1,5)",
            "select id from prices where id=1",
            "insert into ledger values(1,4)",
            "update stock set qty=qty-1 where id=1",
            "select id from prices where id=2",
            "update ledger set v=v+1 where id=1",
            "select id from prices where id=3",
            "update stock set qty=qty-1 where id=1",
            "select qty from stock where id=1",
        ],
        1,
    )
    .unwrap();
    KEY_BINDS.set(0);
    let plan = Batch::prepare_executable(&mut store, &sql, 1).unwrap();
    let prepared = KEY_BINDS.replace(0);
    let replies = plan.execute().unwrap();
    assert_eq!(replies[8], "1 rows selected.\nQTY\n3.000000000000000\n");
    assert_eq!(replies[5], "1 row updated");
    assert_eq!((prepared, KEY_BINDS.get()), (2, 0));
}
