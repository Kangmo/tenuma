//! Lower set expressions in postorder once. Machine code controls the
//! evaluation order and propagates an error before the next input runs.
use super::*;
use crate::jit_emitter::{operations, Context, Emitter, Label};
use crate::sql::plsql::PlException;

type Relation = (Vec<String>, Vec<Vec<Value>>);
struct Compound;
struct Frame<'a, 'b> {
    store: &'a mut Store,
    inputs: Vec<&'b Statement>,
    stack: Vec<Relation>,
    error: Option<String>,
}
impl Context for Compound {
    type Frame<'a, 'b: 'a> = Frame<'a, 'b>;
    fn fail<'a, 'b: 'a>(frame: &mut Frame<'a, 'b>, error: PlException) {
        frame.error = Some(error.to_ora_string());
    }
}
operations!(Compound, Frame);

fn lower<'b>(
    stmt: &'b Statement,
    inputs: &mut Vec<&'b Statement>,
    code: &mut Emitter<Compound>,
    done: Label,
) {
    let (order, limit, offset, ties, percent) = match stmt {
        Statement::Compound {
            op,
            all,
            left,
            right,
            order,
            limit,
        } => {
            lower(left, inputs, code, done);
            lower(right, inputs, code, done);
            let (op, all) = (op.clone(), *all);
            code.call(done, move |f: &mut Frame| {
                let (rc, rr) = f.stack.pop().unwrap();
                let (lc, lr) = f.stack.pop().unwrap();
                if lc.len() != rc.len() {
                    return Err(PlException::from_ora_message(
                        "ORA-01789: Query has wrong number of result columns",
                    ));
                }
                f.stack.push((lc, sqlmod::combine_sets(&op, all, lr, rr)));
                Ok(true)
            });
            (order, *limit, None, false, false)
        }
        Statement::QueryTail {
            query,
            order,
            limit,
            offset,
            fetch_with_ties,
            fetch_percent,
        } => {
            lower(query, inputs, code, done);
            (order, *limit, *offset, *fetch_with_ties, *fetch_percent)
        }
        _ => {
            let index = inputs.len();
            inputs.push(stmt);
            code.call(done, move |f: &mut Frame| {
                let result = select_rows(f.store, f.inputs[index])
                    .map_err(|e| PlException::from_ora_message(&e))?;
                f.stack.push(result);
                Ok(true)
            });
            return;
        }
    };
    if order.is_empty() && limit.is_none() && offset.is_none() {
        return;
    }
    let order = order.clone();
    code.call(done, move |f: &mut Frame| {
        let (cols, rows) = f.stack.last_mut().expect("query result");
        let keys =
            ordering::outputs(&order, cols).map_err(|e| PlException::from_ora_message(&e))?;
        pipeline::sort_result(rows, &keys);
        if limit.is_some() || offset.is_some() {
            pipeline::fetch_rows(
                rows,
                &keys,
                limit.unwrap_or(i64::MAX),
                offset.unwrap_or(0),
                ties,
                percent,
            );
        }
        Ok(true)
    });
}

pub(super) fn execute(store: &mut Store, stmt: &Statement) -> Result<Relation, String> {
    let mut emitter = Emitter::new();
    let done = emitter.label();
    let mut inputs = Vec::new();
    lower(stmt, &mut inputs, &mut emitter, done);
    emitter.bind(done);
    let code = emitter.finish().map_err(|e| e.to_ora_string())?;
    let mut frame = Frame {
        store,
        inputs,
        stack: Vec::new(),
        error: None,
    };
    code.run(&mut frame);
    if crate::sql::native::tracing() {
        eprintln!("sql-native: compound bytes={}", code.byte_count);
    }
    if let Some(error) = frame.error {
        return Err(error);
    }
    Ok(frame.stack.pop().unwrap())
}
