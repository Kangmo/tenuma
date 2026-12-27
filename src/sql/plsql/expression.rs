//! Native scalar code shared by SQL and PL/SQL. IR traversal ends at compile
//! time. Each generated path leaves exactly one owned value on the scratch
//! stack. Branch targets skip unselected arms, including their side effects.
mod lower;
use super::*;
use crate::jit_emitter::{Context, MachineCode};
use crate::mlir::expr;
use std::sync::LazyLock;

static TRACE_SQL: LazyLock<bool> = LazyLock::new(|| std::env::var_os("ORACLE_SQL_TRACE").is_some());
static TRACE_PL: LazyLock<bool> =
    LazyLock::new(|| std::env::var_os("ORACLE_PLSQL_TRACE").is_some());

struct Scalar;

struct Frame<'a, 's> {
    pl: Option<(&'a mut PlExecutor<'s>, &'a mut PlEnv)>,
    row: &'a RowCtx<'a, 'a>,
    group: Option<&'a [Vec<Value>]>,
    active: Option<&'a [Expr]>,
    stack: &'a mut Vec<Value>,
    pending: Option<PlException>,
}

crate::jit_emitter::operations!(Scalar, Frame);

impl Context for Scalar {
    type Frame<'a, 'b: 'a> = Frame<'a, 'b>;
    fn fail<'a, 'b: 'a>(frame: &mut Frame<'a, 'b>, error: PlException) {
        frame.pending = Some(error);
    }
}

impl Frame<'_, '_> {
    fn pop(&mut self) -> Value {
        self.stack.pop().expect("missing scalar operand")
    }

    fn column(&self, name: &str) -> Value {
        if let Some((_, env)) = &self.pl {
            return env.lookup(name).unwrap_or(Value::Null);
        }
        if let Some(keys) = self.active {
            if !keys
                .iter()
                .any(|e| matches!(e,Expr::Col(col) if col.eq_ignore_ascii_case(name)))
            {
                return Value::Null;
            }
        }
        if name.eq_ignore_ascii_case("ROWNUM") && self.row.rownum > 0 {
            return Value::Int(self.row.rownum);
        }
        self.row.lookup(name).unwrap_or(Value::Null)
    }

    fn call(&mut self, name: &str, count: usize) -> Result<Value, PlException> {
        let start = self.stack.len() - count;
        if let Some((executor, env)) = &mut self.pl {
            if executor
                .store
                .db
                .routines
                .iter()
                .any(|r| r.is_function && r.name.eq_ignore_ascii_case(name))
            {
                let result = executor.invoke_routine(name, &[], Some(&self.stack[start..]), env)?;
                self.stack.truncate(start);
                return Ok(result.unwrap_or(Value::Null));
            }
        }
        let result = crate::sql::scalar_builtin(name, &self.stack[start..], None);
        self.stack.truncate(start);
        Ok(result)
    }

    fn query(&mut self, stmt: &Statement) -> Result<Vec<Vec<Value>>, PlException> {
        let Some((executor, env)) = &mut self.pl else {
            return Err(PlException::new("VALUE_ERROR", "unresolved subquery"));
        };
        let query = substitute_vars_in_statement(stmt, env);
        crate::mlir::select_rows(executor.store, &query)
            .map(|(_, rows)| rows)
            .map_err(|e| PlException::from_ora_message(&e))
    }
}

pub(crate) struct Program(MachineCode<Scalar>);
impl Program {
    pub(super) fn compile(e: &Expr) -> Result<Self, PlException> {
        Self::from_ir(&expr::lower(e))
    }

    pub(crate) fn from_ir(ir: &expr::Program) -> Result<Self, PlException> {
        lower::compile(ir)
    }

    pub(crate) fn size(&self) -> usize {
        self.0.size()
    }

    fn execute(&self, frame: &mut Frame) -> Result<Value, PlException> {
        frame.stack.clear();
        self.0.run(frame);
        if let Some(error) = frame.pending.take() {
            return Err(error);
        }
        debug_assert_eq!(frame.stack.len(), 1);
        Ok(frame.pop())
    }

    pub(super) fn run(
        &self,
        executor: &mut PlExecutor,
        env: &mut PlEnv,
    ) -> Result<Value, PlException> {
        let result = self.execute(&mut Frame {
            pl: Some((executor, env)),
            row: &RowCtx::new(&[], &[], &[]),
            group: None,
            active: None,
            stack: &mut Vec::new(),
            pending: None,
        });
        if *TRACE_PL {
            eprintln!("plsql-native: expression bytes={}", self.0.byte_count);
        }
        result
    }

    pub(crate) fn sql(
        &self,
        row: &RowCtx,
        stack: &mut Vec<Value>,
        group: Option<&[Vec<Value>]>,
        active: Option<&[Expr]>,
    ) -> Value {
        let result = self.execute(&mut Frame {
            pl: None,
            row,
            group,
            active,
            stack,
            pending: None,
        });
        if *TRACE_SQL {
            eprintln!("sql-native: expression bytes={}", self.0.byte_count);
        }
        result.expect("native SQL expression failed")
    }
}

// Unbound code refers to names and receives the current row at invocation.
// Keep cache borrows out of compilation and execution, which can recurse.
use std::cell::RefCell;
use std::sync::Arc;
#[derive(Default)]
struct Cache {
    map: HashMap<Vec<u8>, Arc<Program>>,
    bytes: usize,
}
thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
}
impl Program {
    pub(crate) fn cached(expr: &Expr) -> Arc<Self> {
        const BUDGET: usize = 4 * 1024 * 1024;
        let key = bincode::serialize(expr).expect("scalar serialization");
        if let Some(code) = CACHE.with(|c| c.borrow().map.get(&key).cloned()) {
            return code;
        }
        let code = Arc::new(Self::compile(expr).expect("SQL JIT publication failed"));
        let size = code.size().saturating_add(key.len());
        if size <= BUDGET {
            CACHE.with(|c| {
                let mut cache = c.borrow_mut();
                if cache.bytes > BUDGET - size {
                    *cache = Cache::default();
                }
                cache.bytes += size;
                cache.map.insert(key, code.clone());
            });
        }
        code
    }
}
