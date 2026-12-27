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
    if let Statement::Compound {
        op,
        all,
        left,
        right,
        order,
        limit,
    } = stmt
    {
        lower(left, inputs, code, done);
        lower(right, inputs, code, done);
        let (op, all, order, limit) = (op.clone(), *all, order.clone(), *limit);
        code.call(done, move |f: &mut Frame| {
            let (rc, rr) = f.stack.pop().unwrap();
            let (lc, lr) = f.stack.pop().unwrap();
            if lc.len() != rc.len() {
                return Err(PlException::from_ora_message(
                    "ORA-01789: Query has wrong number of result columns",
                ));
            }
            let mut rows = sqlmod::combine_sets(&op, all, lr, rr);
            sqlmod::sort_and_limit_rows(&lc, &mut rows, &order, limit);
            f.stack.push((lc, rows));
            Ok(true)
        });
    } else {
        let index = inputs.len();
        inputs.push(stmt);
        code.call(done, move |f: &mut Frame| {
            let result = select_rows(f.store, f.inputs[index])
                .map_err(|e| PlException::from_ora_message(&e))?;
            f.stack.push(result);
            Ok(true)
        });
    }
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
