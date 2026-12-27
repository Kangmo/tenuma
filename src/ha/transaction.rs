use super::{writers::Turn, Engine, Snapshot, State};
use crate::sql::{
    self,
    ast::Statement,
    lexer::{Lexer, Tok},
    parser::Parser,
};
use crate::store::{Lookups, Store};

struct Transaction {
    base: u64,
    store: Store,
    sequences: sql::Sequences,
    savepoints: Vec<(String, sql::Sequences)>,
    dirty: bool,
}

impl Transaction {
    fn new(snapshot: &Snapshot, lookups: &mut Lookups) -> Self {
        let mut store = Store::memory();
        store.db = snapshot.state.db.clone();
        store.lookups = std::mem::take(lookups);
        Self {
            base: snapshot.generation,
            store,
            sequences: snapshot.state.sequences.clone(),
            savepoints: Vec::new(),
            dirty: false,
        }
    }

    fn apply(&mut self, stmt: &Statement) -> Result<String, String> {
        let read = matches!(
            stmt,
            Statement::Select { .. }
                | Statement::Compound { .. }
                | Statement::Values(_)
                | Statement::Describe(_)
                | Statement::Show(..)
                | Statement::Savepoint(_)
                | Statement::RollbackTo(_)
                | Statement::Empty
        );
        let before = read.then(|| self.sequences.clone());
        sql::swap_sequences(&mut self.sequences);
        let reply = sql::exec_stmt(stmt, &mut self.store);
        sql::swap_sequences(&mut self.sequences);
        if matches!(stmt, Statement::Error(_)) || reply.starts_with("ORA-") {
            return Err(reply);
        }
        match stmt {
            Statement::Savepoint(name) => {
                self.savepoints
                    .retain(|(n, _)| !name.eq_ignore_ascii_case(n));
                self.savepoints.push((name.clone(), self.sequences.clone()));
            }
            Statement::RollbackTo(name) => {
                if let Some(index) = self
                    .savepoints
                    .iter()
                    .rposition(|(n, _)| name.eq_ignore_ascii_case(n))
                {
                    self.sequences = self.savepoints[index].1.clone();
                    self.savepoints.truncate(index + 1);
                }
            }
            _ => {}
        }
        self.dirty |= before.as_ref() != Some(&self.sequences);
        Ok(reply)
    }

    fn finish(
        self,
        engine: &Engine,
        lookups: &mut Lookups,
        turn: Option<Turn<'_>>,
    ) -> Result<(), String> {
        *lookups = self.store.lookups;
        if !self.dirty {
            return Ok(());
        }
        let db = self.store.db;
        // Candidate validation covers the child side. A parent delete or key
        // update can also invalidate previously committed child rows.
        for table in &db.tables {
            if !table.constraints.foreign_keys.is_empty() {
                for row in &table.rows {
                    sql::validate_references(&db, table, row)?;
                }
            }
        }
        engine.commit(
            self.base,
            State {
                db,
                sequences: self.sequences,
            },
            turn,
        )
    }
}

#[derive(Default)]
pub(super) struct Session {
    // Positions and packed values are guarded by weak version handles.
    // A different committed table version cannot match a previous lookup.
    lookups: Lookups,
    transaction: Option<Transaction>,
    aborted: bool,
}

impl Session {
    pub fn execute(&mut self, line: &str, engine: &Engine) -> String {
        let command = line.trim_end_matches(';').trim_end();
        if command.eq_ignore_ascii_case("status") {
            return format!(
                "PRIMARY member={} generation={}",
                engine.member,
                engine.snapshot().generation
            );
        }
        if command.eq_ignore_ascii_case("rollback") {
            self.transaction = None;
            self.aborted = false;
            return "Rollback".into();
        }
        if self.aborted {
            return "ORA-02091: transaction rolled back, issue ROLLBACK".into();
        }
        if ["begin", "begin transaction", "start transaction"]
            .iter()
            .any(|s| command.eq_ignore_ascii_case(s))
        {
            if self.transaction.is_some() {
                return "ORA-01453: transaction already active".into();
            }
            self.transaction = Some(Transaction::new(&engine.snapshot(), &mut self.lookups));
            return "Begin".into();
        }

        let explicit = self.transaction.is_some();
        let tokens = Lexer::new(line).tokens();
        // The SQL parser uses routine names from the chosen snapshot. Use
        // the lexer's normalized keyword before selecting that snapshot.
        let dml = matches!(tokens.first(), Some(Tok::Ident(keyword))
            if matches!(keyword.as_str(), "INSERT" | "UPDATE" | "DELETE" | "MERGE"));
        let turn = (!explicit && dml).then(|| engine.writers.enter());
        let mut tx = self
            .transaction
            .take()
            .unwrap_or_else(|| Transaction::new(&engine.snapshot(), &mut self.lookups));
        sql::plsql::restore_routine_names(&tx.store.db.routines);
        let stmt = Parser::new(tokens).parse();
        match stmt {
            Statement::Commit => {
                return tx
                    .finish(engine, &mut self.lookups, turn)
                    .map_or_else(|e| e, |_| "Commit".into())
            }
            Statement::Rollback => return "Rollback".into(),
            Statement::Savepoint(_) | Statement::RollbackTo(_) if !explicit => {
                return "ORA-01086: start a transaction first".into();
            }
            _ => {}
        }
        tx.store.reply_limit = Some(engine.limits.reply_bytes);
        let result = tx.apply(&stmt);
        self.complete(engine, tx, explicit, turn, result, String::len)
            .unwrap_or_else(|error| error)
    }

    pub fn batch<'r>(
        &mut self,
        body: &str,
        workers: usize,
        engine: &Engine,
        buffers: &'r mut sql::batch::ReplyBuffers,
    ) -> Result<Vec<&'r str>, String> {
        if self.aborted {
            return Err("ORA-02091: transaction rolled back, issue ROLLBACK".into());
        }
        let explicit = self.transaction.is_some();
        let mut turn = None;
        let input = (|| {
            // Bound the number of parsed statements as well as the wire bytes.
            const MAX_STATEMENTS: usize = 16_384;
            let lines: Vec<_> = body
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .take(MAX_STATEMENTS + 1)
                .collect();
            if lines.len() > MAX_STATEMENTS {
                return Err("ORA-00096: too many statements in batch".into());
            }
            sql::batch::check_limits(lines.len(), workers)?;
            // The calling session handles the first lane. Parsing, binding
            // and execution join all additional threads between stages.
            let reserve = || {
                if workers == 1 {
                    return Ok(None);
                }
                engine
                    .limits
                    .batch_threads
                    .reserve(workers - 1)
                    .map(Some)
                    .ok_or("ORA-00020: batch worker capacity exceeded")
            };
            let mut threads = reserve()?;
            let parsed = sql::batch::parse_batch(&lines, workers)?;
            let writes = parsed
                .iter()
                .any(|s| !matches!(s, Statement::Select { .. }));
            if !explicit && writes {
                // Parsing has joined its workers. Do not hold their slots
                // while another session runs SQL or syncs its replicas.
                drop(threads);
                turn = Some(engine.writers.enter());
                threads = reserve()?;
            }
            Ok::<_, String>((parsed, threads, writes))
        })();
        let mut tx = self
            .transaction
            .take()
            .unwrap_or_else(|| Transaction::new(&engine.snapshot(), &mut self.lookups));
        let result = input.and_then(|(parsed, _threads, writes)| {
            tx.store.reply_limit = Some(engine.limits.reply_bytes);
            let plan = sql::batch::Batch::prepare(&mut tx.store, &parsed, workers)?;
            let replies = plan.execute_into(buffers)?;
            tx.dirty |= writes;
            Ok(replies)
        });
        self.complete(engine, tx, explicit, turn, result, |rows| {
            super::wire::batch_len(rows)
        })
    }

    fn complete<T>(
        &mut self,
        engine: &Engine,
        tx: Transaction,
        explicit: bool,
        turn: Option<Turn<'_>>,
        result: Result<T, String>,
        length: impl FnOnce(&T) -> usize,
    ) -> Result<T, String> {
        // Reject before retaining the private transaction or publishing
        // an autocommit, even for operations with custom reply formats.
        let result = result.and_then(|reply| {
            if length(&reply) > engine.limits.reply_bytes {
                Err(crate::mlir::REPLY_TOO_LARGE.into())
            } else {
                Ok(reply)
            }
        });
        match result {
            Err(error) => {
                self.aborted = explicit;
                Err(error)
            }
            Ok(reply) if explicit => {
                self.transaction = Some(tx);
                Ok(reply)
            }
            Ok(reply) => tx.finish(engine, &mut self.lookups, turn).map(|_| reply),
        }
    }
}
