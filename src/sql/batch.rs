//! Atomic native batches for independent single-table statements.
//! The exclusive borrow spans binding and publication. Each worker gets
//! disjoint tables from the same version, with copy-on-write isolation.
use super::{ast::Expr, exec_stmt, plsql::PlException, Statement, Store};
use crate::jit_emitter::{operations, Context, Emitter, MachineCode};
use std::thread;

const MAX_WORKERS: usize = 64;
const NOT_LOCAL: &str = "ORA-02070: batch requires independent resident table operations";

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
    replies: Vec<(usize, String)>,
    error: Option<String>,
}
impl Context for Program {
    type Frame<'a, 'b: 'a> = Frame<'a, 'b>;
    fn fail<'a, 'b: 'a>(frame: &mut Frame<'a, 'b>, error: PlException) {
        frame.error = Some(error.to_ora_string());
    }
}
operations!(Program, Frame);

struct Worker {
    tables: Vec<usize>,
    code: MachineCode<Program>,
    count: usize,
}

impl Worker {
    fn compile(groups: Vec<(usize, Vec<usize>)>) -> Result<Self, String> {
        let mut emitter = Emitter::<Program>::new();
        let done = emitter.label();
        let mut count = 0;
        let mut tables = Vec::new();
        for (table, indices) in groups {
            tables.push(table);
            count += indices.len();
            for index in indices {
                emitter.call(done, move |frame: &mut Frame| {
                    let output = exec_stmt(&frame.sql[index], frame.store);
                    if output.starts_with("ORA-") {
                        frame.error = Some(output);
                        return Ok(false);
                    }
                    frame.replies.push((index, output));
                    Ok(true)
                });
                emitter.if_false(done);
            }
        }
        emitter.bind(done);
        let code = emitter.finish().map_err(|e| e.to_ora_string())?;
        Ok(Self {
            tables,
            code,
            count,
        })
    }

    fn run(&self, source: &Store, sql: &[Statement]) -> Result<Completed, String> {
        let mut workspace = Store::memory();
        workspace
            .db
            .tables
            .extend(self.tables.iter().map(|&i| source.db.tables[i].clone()));
        let mut frame = Frame {
            store: &mut workspace,
            sql,
            replies: Vec::with_capacity(self.count),
            error: None,
        };
        self.code.run(&mut frame);
        if super::native::tracing() {
            eprintln!(
                "sql-native: batch bytes={} statements={}",
                self.code.byte_count, self.count
            );
        }
        if let Some(error) = frame.error {
            return Err(error);
        }
        Ok(Completed {
            replies: frame.replies,
            workspace,
        })
    }
}

struct Completed {
    replies: Vec<(usize, String)>,
    workspace: Store,
}

pub struct Batch<'a> {
    store: &'a mut Store,
    sql: &'a [Statement],
    workers: Vec<Worker>,
}

impl<'a> Batch<'a> {
    /// Compile table-local SQL against a resident store. Reject unproven
    /// dependencies before any worker runs. A batch never commits its caller.
    pub fn prepare(
        store: &'a mut Store,
        sql: &'a [Statement],
        workers: usize,
    ) -> Result<Self, String> {
        if !(1..=MAX_WORKERS).contains(&workers) || sql.is_empty() {
            return Err("ORA-00096: expected nonempty batch and 1..64 workers".into());
        }
        let tables = &store.db.tables;
        if store.root.is_some()
            || !store.db.synonyms.is_empty()
            || tables
                .iter()
                .any(|t| !t.constraints.foreign_keys.is_empty())
        {
            return Err(NOT_LOCAL.into());
        }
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
        for queue in queues {
            let (load, groups) = lanes.iter_mut().min_by_key(|lane| lane.0).unwrap();
            *load += queue.1.len();
            groups.push(queue);
        }
        let workers = lanes
            .into_iter()
            .map(|(_, groups)| Worker::compile(groups))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            store,
            sql,
            workers,
        })
    }

    pub fn workers(&self) -> usize {
        self.workers.len()
    }

    /// Publish only after every worker has succeeded. On error, dropping
    /// the private table versions leaves the caller's snapshot untouched.
    pub fn execute(self) -> Result<Vec<String>, String> {
        let source = &*self.store;
        let sql = self.sql;
        let completed = thread::scope(|scope| {
            let mut jobs = Vec::new();
            for worker in self.workers.iter().skip(1) {
                jobs.push(
                    thread::Builder::new()
                        .spawn_scoped(scope, move || worker.run(source, sql))
                        .map_err(|e| e.to_string())?,
                );
            }
            let mut outputs = vec![self.workers[0].run(source, sql)?];
            for job in jobs {
                outputs.push(job.join().map_err(|_| "ORA-00600: batch worker failed")??);
            }
            Ok::<_, String>(outputs)
        })?;
        let mut result = vec![String::new(); sql.len()];
        for (worker, completed) in self.workers.iter().zip(completed) {
            for (index, reply) in completed.replies {
                result[index] = reply;
            }
            for (&index, table) in worker.tables.iter().zip(completed.workspace.db.tables) {
                self.store.db.tables[index] = table;
            }
        }
        Ok(result)
    }
}
