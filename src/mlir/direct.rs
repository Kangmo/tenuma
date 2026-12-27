//! Fuse a filtered resident scan with bound output slots or COUNT(*).
//! Machine code depends on width and ordering. Column offsets, literals,
//! candidates and results are local to the invocation, including after DDL.
pub(crate) use super::filter::FilterTemplates;
use super::*;
use crate::codegen::packed::Filter;
use crate::jit_emitter::{operations, Context, Emitter, MachineCode};
use crate::sql::{plsql::PlException, PreparedExpr, RowCtx};
use std::sync::OnceLock;

const MAX_COLUMNS: usize = 16;
enum Predicate {
    Scalar(PreparedExpr),
    Bound(super::filter::Filter),
}

struct OrderingPlan {
    keys: Vec<(usize, bool, bool)>,
    first_only: bool,
}

struct Direct;
struct Frame<'a, 'b> {
    table: &'b Table,
    positions: &'a mut dyn Iterator<Item = usize>,
    predicate: Predicate,
    ordering: Option<Box<OrderingPlan>>,
    slots: [usize; MAX_COLUMNS],
    position: usize,
    output: Vec<Vec<Value>>,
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

fn compile(width: usize, ordered: bool) -> Result<MachineCode<Direct>, PlException> {
    let mut code = Emitter::<Direct>::new();
    let head = code.label();
    let done = code.label();
    let finish = code.label();
    code.bind(head);
    code.call(done, |frame: &mut Frame| {
        let Some(index) = frame.positions.next() else {
            return Ok(false);
        };
        frame.position = index;
        Ok(true)
    });
    code.if_false(finish);
    code.call(done, |frame: &mut Frame| {
        let mut ctx = RowCtx::new(&frame.table.cols, &frame.table.rows[frame.position], &[]);
        ctx.rownum = frame.position as i64 + 1;
        Ok(match &mut frame.predicate {
            Predicate::Scalar(p) => p.matches(&ctx),
            Predicate::Bound(p) => p.matches(ctx.vals),
        })
    });
    code.if_false(head);
    if width == 0 {
        code.call(done, |frame: &mut Frame| {
            frame.count += 1;
            Ok(true)
        });
    } else {
        code.call(done, move |frame: &mut Frame| {
            frame.output.push(Vec::with_capacity(width));
            Ok(true)
        });
        for column in 0..width {
            code.call(done, move |frame: &mut Frame| {
                let row = &frame.table.rows[frame.position];
                let value = row.get(frame.slots[column]).unwrap_or(&Value::Null);
                // An unadorned column has NumType::Float in the numeric JIT.
                // Text, NULL and non-finite values use the typed slot semantics.
                let value = match value {
                    Value::Int(n) => Value::Float(*n as f64),
                    Value::Bool(b) => Value::Float(u8::from(*b) as f64),
                    other => other.clone(),
                };
                frame.output.last_mut().unwrap().push(value);
                Ok(true)
            });
        }
    }
    code.jump(head);
    code.bind(finish);
    if ordered {
        code.call(done, |frame: &mut Frame| {
            let order = frame.ordering.as_ref().unwrap();
            super::pipeline::order_rows(&mut frame.output, &order.keys, order.first_only);
            Ok(true)
        });
    }
    code.bind(done);
    code.finish()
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
    pub(crate) columns: &'a [String],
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
            where_expr: Some(condition),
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
        if !joins.is_empty()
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
                keys: resolve_order(order, cols).ok()?,
                first_only: limit.is_some(),
            }))
        };
        let predicate = if crate::codegen::codegen_type(condition).is_some() {
            Predicate::Scalar(prepare(condition))
        } else if ordering.is_some() {
            // Preserve the native comparison and NULL semantics of resident::scan.
            Predicate::Bound(super::filter::Filter::bind_with(
                condition, &schema, false, filters,
            )?)
        } else {
            return None;
        };
        Some(Self {
            name,
            columns: cols,
            probe: crate::store::Probe::bind(table, condition),
            slots,
            width,
            packed: if count {
                Filter::bind(condition, &schema)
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

    pub(crate) fn execute(self, store: &mut Store) -> Result<Vec<Vec<Value>>, String> {
        if let Some(filter) = &self.packed {
            if let Some(values) = store.packed_values(self.name, filter) {
                if let Some(count) = filter.count(values) {
                    if sqlmod::native::tracing() {
                        eprintln!("sql-native: packed-count rows={}", values.len());
                    }
                    return Ok(vec![vec![Value::Int(count)]]);
                }
            }
        }
        let Self {
            name,
            probe,
            slots,
            width,
            predicate,
            ordering,
            ..
        } = self;
        let ordered = ordering.is_some();
        let code = kernel(width, ordered)?;
        let table = store
            .db
            .version(name)
            .ok_or("ORA-00942: bound table missing")?;
        let hits = store.lookups.probe(table, probe.as_ref());
        let mut positions = crate::store::positions(table.rows.len(), hits);
        let mut frame = Frame {
            table,
            positions: &mut positions,
            predicate,
            ordering,
            slots,
            position: 0,
            output: Vec::new(),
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
        if width == 0 {
            frame.output.push(vec![Value::Int(frame.count)]);
        }
        Ok(frame.output)
    }
}
