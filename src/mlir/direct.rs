//! Fuse a filtered resident scan with bound output slots or COUNT(*).
//! Machine code depends only on output width. Column offsets, literals,
//! candidates and results are local to the invocation, including after DDL.
use super::*;
use crate::jit_emitter::{operations, Context, Emitter, MachineCode};
use crate::sql::{plsql::PlException, PreparedExpr, RowCtx};
use std::sync::OnceLock;

const MAX_COLUMNS: usize = 16;
struct Direct;
struct Frame<'a, 'b> {
    table: &'b Table,
    positions: &'a mut dyn Iterator<Item = usize>,
    predicate: PreparedExpr,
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

fn compile(width: usize) -> Result<MachineCode<Direct>, PlException> {
    let mut code = Emitter::<Direct>::new();
    let head = code.label();
    let done = code.label();
    code.bind(head);
    code.call(done, |frame: &mut Frame| {
        let Some(index) = frame.positions.next() else {
            return Ok(false);
        };
        frame.position = index;
        Ok(true)
    });
    code.if_false(done);
    code.call(done, |frame: &mut Frame| {
        let mut ctx = RowCtx::new(&frame.table.cols, &frame.table.rows[frame.position], &[]);
        ctx.rownum = frame.position as i64 + 1;
        Ok(frame.predicate.matches(&ctx))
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
    code.bind(done);
    code.finish()
}

/// None requests ordinary native planning. A publication or runtime error
/// in a selected plan is returned to the caller, never retried as another plan.
pub(super) fn scan(
    store: &mut Store,
    name: &str,
    expressions: &[Expr],
    condition: &Expr,
) -> Option<Result<Vec<Vec<Value>>, String>> {
    if name.eq_ignore_ascii_case("DUAL")
        || expressions.is_empty()
        || expressions.len() > MAX_COLUMNS
    {
        return None;
    }
    // Numeric lowering excludes subqueries and volatile expressions. The
    // prepared predicate still uses typed code for NULL and mixed-type rows.
    crate::codegen::codegen_type(condition)?;
    let table = store.db.table(name)?;
    let schema = RowCtx::new(&table.cols, &[], &[]);
    let mut slots = [0; MAX_COLUMNS];
    let count = matches!(expressions, [Expr::Call {name,args,distinct:false}]
        if sqlmod::is_count_star(name,args));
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
    let code = match SITES[width].get_or_init(|| compile(width)) {
        Ok(code) => code,
        Err(error) => return Some(Err(error.to_ora_string())),
    };
    let hits = store.candidates(name, Some(condition));
    let table = store.db.table(name)?;
    let mut positions = crate::store::positions(table.rows.len(), hits.as_deref());
    let mut frame = Frame {
        table,
        positions: &mut positions,
        predicate: PreparedExpr::new(condition),
        slots,
        position: 0,
        output: Vec::new(),
        count: 0,
        error: None,
    };
    code.run(&mut frame);
    if sqlmod::native::tracing() {
        eprintln!(
            "sql-native: resident bytes={} width={width}",
            code.byte_count
        );
    }
    if let Some(error) = frame.error {
        return Some(Err(error.to_ora_string()));
    }
    if count {
        frame.output.push(vec![Value::Int(frame.count)]);
    }
    Some(Ok(frame.output))
}
