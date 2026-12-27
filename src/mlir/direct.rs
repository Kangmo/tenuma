//! Fuse a filtered resident scan with bound output slots or COUNT(*).
//! Machine code depends on width and ordering. Column offsets, literals,
//! candidates and results are local to the invocation, including after DDL.
pub(crate) use super::filter::FilterTemplates;
use super::*;
use crate::codegen::packed::Filter;
use crate::jit_emitter::{operations, Context, Emitter, MachineCode};
use crate::sql::{plsql::PlException, PreparedExpr, RowCtx};
use std::sync::OnceLock;

mod output;
#[cfg(test)]
mod tests;
use super::ordering::Slot;
use output::{Output, Projection};

const MAX_COLUMNS: usize = 16;
enum Predicate {
    All,
    Scalar(PreparedExpr),
    Bound(super::filter::Filter),
}

struct OrderingPlan {
    keys: Vec<(usize, bool, bool)>,
    first_only: bool,
}

impl OrderingPlan {
    // An equality probe supplies table positions in stable source order.
    // Prove monotonicity on the live version, including unmatched rows.
    // A rounded key cannot prove the order of distinct wide integers.
    fn first_in_order(
        &self,
        source: &Projection<'_>,
        group: &mut crate::store::ProbeGroup<'_>,
    ) -> bool {
        let (true, [(key, ascending, _)]) = (self.first_only, self.keys.as_slice()) else {
            return false;
        };
        let column = *key;
        group.ordered_by(column, *ascending, |positions| {
            let mut previous = if *ascending {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            };
            for position in positions {
                #[cfg(test)]
                tests::ORDER_VISITS.with(|n| n.set(n.get() + 1));
                let row = &source.table.rows[position];
                let Some(bits) = row.get(column).and_then(Value::narrow_key) else {
                    return false;
                };
                let next = f64::from_bits(bits);
                if (*ascending && next < previous) || (!*ascending && next > previous) {
                    return false;
                }
                previous = next;
            }
            true
        })
    }
}

struct Direct;
struct Frame<'a, 'b> {
    projection: Projection<'b>,
    columns: &'b [String],
    positions: crate::store::Positions<'a>,
    predicate: &'b mut Predicate,
    ordering: Option<&'b OrderingPlan>,
    first_in_order: bool,
    selected: &'a mut Vec<usize>,
    next: usize,
    position: usize,
    output: Output<'a>,
    count: i64,
    error: Option<PlException>,
}
impl Context for Direct {
    type Frame<'a, 'b: 'a> = Frame<'a, 'b>;
    fn fail<'a, 'b: 'a>(frame: &mut Frame<'a, 'b>, error: PlException) {
        frame.error = Some(error);
    }
}
operations!(Direct, Frame);
type Site = OnceLock<Result<MachineCode<Direct>, PlException>>;
static SITES: [Site; MAX_COLUMNS + 1] = [const { Site::new() }; MAX_COLUMNS + 1];

static ORDERED: [Site; MAX_COLUMNS + 1] = [const { Site::new() }; MAX_COLUMNS + 1];

impl Frame<'_, '_> {
    #[inline]
    fn candidate(&mut self) -> Option<(usize, bool)> {
        let index = self.positions.next()?;
        #[cfg(test)]
        tests::VISITS.with(|n| n.set(n.get() + 1));
        #[cfg(test)]
        tests::LAST_SLOTS.set(self.projection.slots.as_ptr());
        let table = self.projection.table;
        let mut ctx = RowCtx::new(&table.cols, &table.rows[index], &[]);
        ctx.rownum = index as i64 + 1;
        let matched = match self.predicate {
            Predicate::All => true,
            Predicate::Scalar(p) => p.matches(&ctx),
            Predicate::Bound(p) => p.matches(ctx.vals),
        };
        Some((index, matched))
    }

    // A width-specific native site handles a whole row while the source
    // cells are hot. The generated back edge still drives every candidate.
    fn stream<const WIDTH: usize>(&mut self) -> crate::jit_emitter::Eval {
        #[cfg(test)]
        tests::STREAM_CALLS.with(|n| n.set(n.get() + 1));
        if let Some((position, true)) = self.candidate() {
            if self.count == 0 {
                self.output
                    .start_stream(self.columns, self.positions.total())?;
            }
            self.count += 1;
            self.output.begin_row(WIDTH);
            for column in 0..WIDTH {
                let value = self.projection.field(&position, column);
                self.output.field(column, value, column + 1 == WIDTH)?;
            }
        }
        if self.positions.len() != 0 {
            return Ok(true);
        }
        let count = self.count as usize;
        if count == 0 {
            self.output.start(self.columns, 0)?;
        } else if self.positions.total() != 1 {
            self.output.finish_stream(self.positions.total(), count)?;
        }
        Ok(false)
    }
}

fn compile_stream(width: usize) -> Result<MachineCode<Direct>, PlException> {
    let mut code = Emitter::<Direct>::new();
    let head = code.label();
    let done = code.label();
    code.bind(head);
    macro_rules! bind_width {
        ($($n:literal),+) => {
            match width {
                $($n => code.call(done, |frame: &mut Frame| frame.stream::<$n>()),)+
                _ => unreachable!("validated direct projection width"),
            }
        }
    }
    bind_width!(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16);
    code.if_false(done);
    code.jump(head);
    code.bind(done);
    code.finish()
}

fn compile(width: usize, ordered: bool) -> Result<MachineCode<Direct>, PlException> {
    if width > 0 && !ordered {
        return compile_stream(width);
    }
    let mut code = Emitter::<Direct>::new();
    let head = code.label();
    let done = code.label();
    let finish = code.label();
    code.bind(head);
    code.call(done, move |frame: &mut Frame| {
        let Some((index, matched)) = frame.candidate() else {
            return Ok(false);
        };
        if matched {
            if width == 0 {
                frame.count += 1;
            } else {
                frame.selected.push(index);
                if frame.first_in_order {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    });
    code.if_false(finish);
    code.jump(head);
    code.bind(finish);
    if width == 0 {
        code.call(done, |frame: &mut Frame| {
            frame.output.count(frame.columns, frame.count)?;
            Ok(true)
        });
    } else {
        project_ordered(&mut code, done, width);
    }
    code.bind(done);
    code.finish()
}

// The emitted projection loop visits only rows that survive ordering and
// FETCH. Every output site has a fixed column and separator position.
fn project_ordered(code: &mut Emitter<Direct>, done: crate::jit_emitter::Label, width: usize) {
    code.call(done, move |frame: &mut Frame| {
        let order = frame.ordering.unwrap();
        super::pipeline::order_rows(
            frame.selected,
            &order.keys,
            order.first_only,
            frame.projection.table,
        );
        frame.output.start(frame.columns, frame.selected.len())?;
        Ok(true)
    });
    let head = code.label();
    code.bind(head);
    code.call(done, move |frame: &mut Frame| {
        let Some(&position) = frame.selected.get(frame.next) else {
            return Ok(false);
        };
        frame.next += 1;
        frame.position = position;
        frame.output.begin_row(width);
        Ok(true)
    });
    code.if_false(done);
    for column in 0..width {
        code.call(done, move |frame: &mut Frame| {
            let value = frame.projection.field(&frame.position, column);
            frame.output.field(column, value, column + 1 == width)?;
            Ok(true)
        });
    }
    code.jump(head);
}

fn kernel(width: usize, ordered: bool) -> Result<&'static MachineCode<Direct>, String> {
    let sites = if ordered { &ORDERED } else { &SITES };
    sites[width]
        .get_or_init(|| compile(width, ordered))
        .as_ref()
        .map_err(PlException::to_ora_string)
}

pub(crate) struct Plan<'a> {
    name: &'a str,
    columns: &'a [String],
    probe: Option<crate::store::Probe>,
    packed: Option<Filter>,
    slots: [usize; MAX_COLUMNS],
    width: usize,
    predicate: Predicate,
    ordering: Option<Box<OrderingPlan>>,
}

impl<'a> Plan<'a> {
    pub(crate) fn bind(stmt: &'a Statement, store: &Store) -> Option<Self> {
        Self::bind_with(stmt, store, PreparedExpr::new, None)
    }

    pub(crate) fn bind_with(
        stmt: &'a Statement,
        store: &Store,
        prepare: impl FnOnce(&'a Expr) -> PreparedExpr,
        filters: Option<&mut FilterTemplates<'a>>,
    ) -> Option<Self> {
        let Statement::Select {
            tables,
            joins,
            cols,
            select_exprs: expressions,
            where_expr,
            group_by,
            having,
            order,
            limit,
            fetch_with_ties,
            fetch_percent,
            distinct,
            for_update,
            derived,
            offset,
            grouping_sets,
            sample,
            connect_by,
            connect_start,
            pivot,
            model_rules,
            ..
        } = stmt
        else {
            return None;
        };
        let [name] = tables.as_slice() else {
            return None;
        };
        if (where_expr.is_none() && order.is_empty())
            || !joins.is_empty()
            || !derived.is_empty()
            || !group_by.is_empty()
            || !grouping_sets.is_empty()
            || having.is_some()
            || *fetch_with_ties
            || *fetch_percent
            || (limit.is_some() && (order.is_empty() || *limit != Some(1)))
            || offset.is_some()
            || *distinct
            || *for_update
            || sample.is_some()
            || connect_by.is_some()
            || connect_start.is_some()
            || pivot.is_some()
            || !model_rules.is_empty()
            || cols.len() != expressions.len()
            || cols.iter().any(|c| c == "*" || c.ends_with(".*"))
        {
            return None;
        }
        if name.eq_ignore_ascii_case("DUAL")
            || expressions.is_empty()
            || expressions.len() > MAX_COLUMNS
        {
            return None;
        }
        let table = store.db.table(name)?;
        let schema = RowCtx::new(&table.cols, &[], &[]);
        let mut slots = [0; MAX_COLUMNS];
        let count = matches!(expressions.as_slice(), [Expr::Call {name,args,distinct:false}]
        if sqlmod::is_count_star(name,args));
        if count && !order.is_empty() {
            return None;
        }
        let width = if count { 0 } else { expressions.len() };
        for (slot, expression) in slots.iter_mut().zip(&expressions[..width]) {
            let Expr::Col(column) = expression else {
                return None;
            };
            if column.eq_ignore_ascii_case("ROWNUM") {
                return None;
            }
            *slot = schema.slot(column)?;
        }

        let ordering = if order.is_empty() {
            None
        } else {
            Some(Box::new(OrderingPlan {
                keys: ordering::resolve(
                    order,
                    cols,
                    &table.cols,
                    std::iter::repeat(name.as_str()),
                    |key, _| {
                        Ok(match key {
                            Slot::Output(index) => slots[index],
                            Slot::Source(index) => index,
                        })
                    },
                )
                .ok()?,
                first_only: limit.is_some(),
            }))
        };
        let predicate = match where_expr {
            None => Predicate::All,
            Some(condition) if crate::codegen::codegen_type(condition).is_some() => {
                Predicate::Scalar(prepare(condition))
            }
            Some(condition) if ordering.is_some() => Predicate::Bound(
                super::filter::Filter::bind_with(condition, &schema, false, filters)?,
            ),
            Some(_) => return None,
        };
        Some(Self {
            name,
            columns: cols,
            probe: where_expr
                .as_ref()
                .and_then(|condition| crate::store::Probe::bind(table, condition)),
            slots,
            width,
            packed: if count {
                Filter::bind(where_expr.as_ref()?, &schema)
            } else {
                None
            },
            predicate,
            ordering,
        })
    }

    pub(crate) fn prepare(&mut self, schema: &RowCtx) -> Result<(), String> {
        kernel(self.width, self.ordering.is_some())?;
        if let Predicate::Scalar(predicate) = &mut self.predicate {
            predicate.prepare(schema)?;
        }
        if let Some(filter) = &self.packed {
            filter.prepare();
        }
        Ok(())
    }

    pub(crate) fn execute(mut self, store: &mut Store) -> Result<Vec<Vec<Value>>, String> {
        let mut rows = Vec::new();
        self.run(store, &mut Vec::new(), Output::Rows(&mut rows))?;
        Ok(rows)
    }

    pub(crate) fn reply_into(
        &mut self,
        store: &mut Store,
        selected: &mut Vec<usize>,
        text: &mut ReplyText,
    ) -> Result<(), String> {
        self.run(store, selected, Output::Reply(text))
    }

    fn run(
        &mut self,
        store: &mut Store,
        selected: &mut Vec<usize>,
        mut output: Output<'_>,
    ) -> Result<(), String> {
        // Only capacity is reused. Positions belong to this statement's version.
        selected.clear();
        if let Some(filter) = &self.packed {
            if let Some(values) = store.packed_values(self.name, filter) {
                if let Some(count) = filter.count(values) {
                    if sqlmod::native::tracing() {
                        eprintln!("sql-native: packed-count rows={}", values.len());
                    }
                    output
                        .count(self.columns, count)
                        .map_err(|e| e.to_ora_string())?;
                    return Ok(());
                }
            }
        }
        let width = self.width;
        let ordering = self.ordering.as_deref();
        let ordered = ordering.is_some();
        let code = kernel(width, ordered)?;
        let table = store
            .db
            .version(self.name)
            .ok_or("ORA-00942: bound table missing")?;
        let mut group = store.lookups.probe_group(table, self.probe.as_ref());
        let projection = Projection {
            table,
            slots: &self.slots,
        };
        let first_in_order = ordering
            .zip(group.as_mut())
            .is_some_and(|(order, group)| order.first_in_order(&projection, group));
        let hits = group.map(crate::store::ProbeGroup::into_positions);
        let positions = crate::store::positions(table.rows.len(), hits);
        let mut frame = Frame {
            projection,
            first_in_order,
            columns: self.columns,
            positions,
            predicate: &mut self.predicate,
            ordering,
            selected,
            next: 0,
            position: 0,
            output,
            count: 0,
            error: None,
        };
        code.run(&mut frame);
        if sqlmod::native::tracing() {
            let kind = if ordered {
                "resident-order"
            } else {
                "resident"
            };
            eprintln!("sql-native: {kind} bytes={} width={width}", code.byte_count);
        }
        if let Some(error) = frame.error {
            return Err(error.to_ora_string());
        }
        Ok(())
    }
}
