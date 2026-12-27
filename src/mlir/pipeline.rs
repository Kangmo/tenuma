//! The operator sequence is a native call chain. A fused scan can consume
//! its following filter and projection or group. The corresponding generated
//! sites then skip over those already-consumed inputs.
use super::*;
use crate::jit_emitter::{operations, Context, Emitter, MachineCode};
use crate::sql::plsql::PlException;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

struct Pipeline;
struct Batch<'a, 'b> {
    store: &'a mut Store,
    pipeline: std::iter::Peekable<std::vec::IntoIter<Op>>,
    current: Vec<Vec<Value>>,
    col_defs: Vec<Column>,
    tables: Vec<String>,
    rownums: Vec<i64>,
    error: &'b mut Option<PlException>,
}
impl Context for Pipeline {
    type Frame<'a, 'b: 'a> = Batch<'a, 'b>;
    fn fail<'a, 'b: 'a>(frame: &mut Batch<'a, 'b>, error: PlException) {
        *frame.error = Some(error);
    }
}
operations!(Pipeline, Batch);

type Code = Arc<MachineCode<Pipeline>>;
type Cache = HashMap<Vec<OpKind>, Code>;
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);

fn compile(shape: &[OpKind]) -> Result<Code, PlException> {
    if let Some(code) = CACHE.lock().unwrap().get(shape).cloned() {
        return Ok(code);
    }
    let mut emitter = Emitter::<Pipeline>::new();
    let done = emitter.label();
    for (index, kind) in shape.iter().enumerate() {
        let remaining = shape.len() - index;
        // Instantiate a different typed call site for each physical operator.
        macro_rules! stage {
            ($method:ident) => {
                emitter.call(done, move |batch: &mut Batch| {
                    if batch.pipeline.len() == remaining {
                        let op = batch.pipeline.next().expect("missing stage");
                        batch.$method(op);
                    }
                    Ok(true)
                })
            };
        }
        match kind {
            OpKind::Seed => stage!(seed),
            OpKind::Scan => stage!(scan),
            OpKind::Const => stage!(constant),
            OpKind::Filter => stage!(filter),
            OpKind::Project => stage!(project),
            OpKind::GroupBy => stage!(group_by),
            OpKind::Distinct => stage!(distinct),
            OpKind::Sort => stage!(sort),
            OpKind::Limit => stage!(limit),
            OpKind::Fetch => stage!(fetch),
        }
    }
    emitter.bind(done);
    let code = Arc::new(emitter.finish()?);
    const MAX_SHAPES: usize = 128;
    const MAX_STAGES: usize = 64;
    if shape.len() <= MAX_STAGES {
        let mut cache = CACHE.lock().unwrap();
        if cache.len() == MAX_SHAPES {
            cache.clear();
        }
        cache.insert(shape.to_vec(), code.clone());
    }
    Ok(code)
}

pub fn execute_ops(store: &mut Store, ops: &mut Vec<Op>) -> RunResult {
    let shape: Vec<_> = ops.iter().map(|op| op.kind.clone()).collect();
    let code = compile(&shape).expect("native pipeline publication failed");
    let mut error = None;
    let mut batch = Batch {
        store,
        pipeline: std::mem::take(ops).into_iter().peekable(),
        current: vec![],
        col_defs: vec![],
        tables: vec![],
        rownums: vec![],
        error: &mut error,
    };
    code.run(&mut batch);
    if let Some(e) = batch.error.take() {
        panic!("{}", e.to_ora_string());
    }
    debug_assert_eq!(batch.pipeline.len(), 0);
    if crate::sql::native::tracing() {
        eprintln!(
            "sql-native: pipeline bytes={} stages={shape:?}",
            code.byte_count
        );
    }
    RunResult {
        rows: batch.current,
    }
}
impl Batch<'_, '_> {
    fn seed(&mut self, op: Op) {
        self.current = op.rows;
        self.col_defs = op.col_defs;
        self.tables = op.tables;
        self.rownums = (1..=self.current.len() as i64).collect();
    }
    fn scan(&mut self, op: Op) {
        if !op.rows.is_empty() {
            // Base rows precomputed by build_base (scan + joins).
            self.current = op.rows;
            self.col_defs = op.col_defs;
            self.tables = op.tables;
        } else if op.table.eq_ignore_ascii_case("DUAL") {
            self.current = vec![vec![Value::Text("X".into())]];
            self.col_defs = vec![Column {
                name: "DUMMY".into(),
                ty: ColTy::Text,
                len: 1,
                ..Default::default()
            }];
            self.tables = vec!["DUAL".into()];
        } else {
            let filter = self.pipeline.next_if(|op| op.kind == OpKind::Filter);
            let condition = filter.as_ref().and_then(|f| f.condition.as_ref());
            if let Some(table) = self.store.db.version(&op.table) {
                let probe = condition.and_then(|e| crate::store::Probe::bind(table, e));
                let hits = self.store.lookups.probe(table, probe.as_ref());
                self.col_defs = table.cols.clone();
                self.tables = vec![op.table; table.cols.len()];
                let consumed;
                (self.current, self.rownums, consumed) =
                    resident::scan(table, &self.tables, hits, condition, self.pipeline.peek());
                if consumed {
                    self.pipeline.next();
                }
                return;
            }
            self.current.clear();
        }
        self.rownums = (1..=self.current.len() as i64).collect();
    }
    fn constant(&mut self, op: Op) {
        if let Some(e) = op.exprs.first() {
            let ctx = sqlmod::RowCtx::new(&[], &[], &[]);
            let v = sqlmod::eval(e, &ctx);
            self.current = vec![vec![Value::Text(op.table.clone()), v]];
        }
    }
    fn filter(&mut self, op: Op) {
        let mut kept = Vec::new();
        let mut kept_rownums = Vec::new();
        let mut predicate = op.condition.as_ref().map(sqlmod::PreparedExpr::new);
        for (idx, r) in std::mem::take(&mut self.current).into_iter().enumerate() {
            let mut ctx = sqlmod::RowCtx::new(&self.col_defs, &r, &self.tables);
            ctx.rownum = idx as i64 + 1;
            if predicate.as_mut().is_none_or(|p| p.matches(&ctx)) {
                kept.push(r);
                kept_rownums.push(idx as i64 + 1);
            }
        }
        self.current = kept;
        self.rownums = kept_rownums;
    }
    fn project(&mut self, op: Op) {
        let mut project: Vec<_> = op.exprs.iter().map(sqlmod::PreparedExpr::new).collect();
        self.current = self
            .current
            .iter()
            .enumerate()
            .map(|(idx, r)| {
                let mut ctx = sqlmod::RowCtx::new(&self.col_defs, r, &self.tables);
                ctx.rownum = self.rownums.get(idx).copied().unwrap_or(idx as i64 + 1);
                project.iter_mut().map(|e| e.evaluate(&ctx)).collect()
            })
            .collect();
    }
    fn group_by(&mut self, op: Op) {
        if let Some(mut groups) = resident::Groups::prepare(&op) {
            for row in &self.current {
                groups.push(&sqlmod::RowCtx::new(&self.col_defs, row, &self.tables));
            }
            self.current = groups.finish(&sqlmod::RowCtx::new(&self.col_defs, &[], &self.tables));
            self.col_defs.clear();
            self.tables.clear();
            return;
        }
        if !op.group_sets.is_empty() {
            // One pass per grouping set; columns outside the active
            // set evaluate to NULL and GROUPING() reports 1 for them.
            let mut out = Vec::new();
            for active_set in &op.group_sets {
                let mut groups: Vec<Vec<Vec<Value>>> = Vec::new();
                let mut seen_keys: Vec<Vec<Value>> = Vec::new();
                for r in &self.current {
                    let key: Vec<Value> = active_set
                        .iter()
                        .map(|k| {
                            sqlmod::eval(k, &sqlmod::RowCtx::new(&self.col_defs, r, &self.tables))
                        })
                        .collect();
                    match seen_keys.iter().position(|gk| {
                        gk.len() == key.len()
                            && gk
                                .iter()
                                .zip(key.iter())
                                .all(|(a, b)| a.to_text() == b.to_text())
                    }) {
                        Some(pi) => groups[pi].push(r.clone()),
                        None => {
                            seen_keys.push(key);
                            groups.push(vec![r.clone()]);
                        }
                    }
                }
                if active_set.is_empty() && groups.is_empty() {
                    groups.push(Vec::new());
                }
                for grows in &groups {
                    if let Some(h) = &op.condition {
                        if !sqlmod::truthy_group_expr_masked(
                            h,
                            grows,
                            &self.col_defs,
                            &self.tables,
                            active_set,
                        ) {
                            continue;
                        }
                    }
                    out.push(
                        op.exprs
                            .iter()
                            .map(|e| {
                                sqlmod::eval_group_expr_masked(
                                    e,
                                    grows,
                                    &self.col_defs,
                                    &self.tables,
                                    active_set,
                                )
                            })
                            .collect(),
                    );
                }
            }
            self.current = out;
            self.col_defs = vec![];
            self.tables = vec![];
            return;
        }
        // Hash group positions, not output order. Keep the original
        // text-based equivalence and move the rows into their groups.
        let mut groups: Vec<Vec<Vec<Value>>> = Vec::new();
        if op.group_keys.is_empty() {
            // A bare aggregate always has one group, even on no input.
            groups.push(std::mem::take(&mut self.current));
        } else {
            let mut positions = std::collections::HashMap::new();
            for row in std::mem::take(&mut self.current) {
                let ctx = sqlmod::RowCtx::new(&self.col_defs, &row, &self.tables);
                let key: Vec<_> = op
                    .group_keys
                    .iter()
                    .map(|k| sqlmod::eval(k, &ctx).to_text())
                    .collect();
                let index = *positions.entry(key).or_insert_with(|| {
                    groups.push(Vec::new());
                    groups.len() - 1
                });
                groups[index].push(row);
            }
        }
        let mut out = Vec::new();
        for grows in &groups {
            if let Some(h) = &op.condition {
                if !sqlmod::truthy_group_expr(h, grows, &self.col_defs, &self.tables) {
                    continue;
                }
            }
            out.push(
                op.exprs
                    .iter()
                    .map(|e| sqlmod::eval_group_expr(e, grows, &self.col_defs, &self.tables))
                    .collect(),
            );
        }
        self.current = out;
        self.col_defs = vec![];
        self.tables = vec![];
    }
    fn distinct(&mut self, _: Op) {
        let mut seen = std::collections::HashSet::new();
        self.current.retain(|r| seen.insert(sqlmod::row_key(r)));
    }
    fn sort(&mut self, op: Op) {
        sort_result(&mut self.current, &op.order);
    }
    fn limit(&mut self, op: Op) {
        if let Some(Expr::Lit(Value::Int(n))) = op.exprs.first() {
            if *n >= 0 {
                self.current.truncate(*n as usize);
            }
        }
    }
    fn fetch(&mut self, op: Op) {
        if let Some((limit, offset, with_ties)) = op.fetch {
            fetch_rows(
                &mut self.current,
                &op.order,
                limit,
                offset,
                with_ties,
                op.fetch_percent,
            );
        }
    }
}

pub(super) fn fetch_rows(
    rows: &mut Vec<Vec<Value>>,
    order: &[ordering::Key],
    limit: i64,
    offset: i64,
    with_ties: bool,
    percent: bool,
) {
    if offset > 0 {
        let skip = offset as usize;
        rows.drain(..skip.min(rows.len()));
    }
    let limit = if percent && limit >= 0 {
        ((limit as f64 * rows.len() as f64) / 100.0).round() as i64
    } else {
        limit
    };
    if limit >= 0 {
        // The parser enables ties only with ORDER BY. If all keys
        // were constant, the empty comparison matches every row.
        if limit > 0 && with_ties && rows.len() > limit as usize {
            let cutoff = &rows[limit as usize - 1];
            let mut keep = limit as usize;
            while keep < rows.len()
                && compare_keys(&rows[keep], cutoff, order, &Materialized).is_eq()
            {
                keep += 1;
            }
            rows.truncate(keep);
        } else {
            rows.truncate(limit as usize);
        }
    }
}

pub(super) fn sort_result(rows: &mut Vec<Vec<Value>>, keys: &[ordering::Key]) {
    if !keys.is_empty() {
        order_rows(rows, keys, false, &Materialized);
    }
}

/// Read a projected sort key from a materialized row or a source position.
pub(super) trait OrderSource<R> {
    fn field<'a>(&'a self, row: &'a R, column: usize) -> Cow<'a, Value>;
}

struct Materialized;
impl OrderSource<Vec<Value>> for Materialized {
    fn field<'a>(&'a self, row: &'a Vec<Value>, column: usize) -> Cow<'a, Value> {
        Cow::Borrowed(row.get(column).unwrap_or(&Value::Null))
    }
}

#[inline]
fn compare_keys<R>(
    a: &R,
    b: &R,
    keys: &[ordering::Key],
    source: &impl OrderSource<R>,
) -> std::cmp::Ordering {
    for &(column, ascending, nulls_first) in keys {
        let left = source.field(a, column);
        let right = source.field(b, column);
        // NULL placement is independent of direction and of the text
        // used to display NULL. The same comparison defines FETCH ties.
        let order = match (left.is_null(), right.is_null()) {
            (true, true) => continue,
            (left_null, right_null) if left_null != right_null => {
                if left_null == nulls_first {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Greater
                }
            }
            _ => {
                let value = sqlmod::cmp_val(&left, &right);
                if ascending {
                    value
                } else {
                    value.reverse()
                }
            }
        };
        if !order.is_eq() {
            return order;
        }
    }
    std::cmp::Ordering::Equal
}

/// Use the same stable comparator for ordinary and fused ORDER BY. A
/// homogeneous numeric top-one request uses a linear selection instead of sorting.
pub(super) fn order_rows<R>(
    rows: &mut Vec<R>,
    keys: &[(usize, bool, bool)],
    first_only: bool,
    source: &impl OrderSource<R>,
) {
    let compare = |a: &R, b: &R| compare_keys(a, b, keys, source);
    // Mixed types use the same stable sort as the general pipeline since
    // pairwise coercion may not define a total order across three types.
    if first_only
        && rows.iter().all(|r| {
            keys.iter()
                .all(|&(i, _, _)| match source.field(r, i).as_ref() {
                    Value::Null => true,
                    Value::Float(n) => n.is_finite(),
                    _ => false,
                })
        })
    {
        if let Some(best) = (0..rows.len()).min_by(|&i, &j| compare(&rows[i], &rows[j])) {
            rows.swap(0, best);
        }
    } else {
        rows.sort_by(compare);
    }
    if first_only {
        rows.truncate(1);
    }
}
