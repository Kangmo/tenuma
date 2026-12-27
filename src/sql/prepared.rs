//! A prepared scalar has two native ABIs. A column can change between
//! numeric, text and NULL even within one scan.
use super::{truthy, Expr, RowCtx, TypedCode, Value};
use crate::{
    codegen::Prepared,
    mlir::expr::{self, Instr},
};
use std::sync::{Arc, OnceLock};

mod arguments;
mod templates;
use arguments::Arguments;
pub(super) use templates::Templates;

pub(crate) struct PreparedExpr {
    binding: Binding,
    scratch: Vec<Value>,
}

enum Binding {
    Local {
        native: Option<Prepared>,
        typed: LocalCode,
    },
    Shared {
        program: Arc<Parameterized>,
        arguments: Arguments,
    },
}

// The typed emitter owns its operands after publication. Keeping the
// source and the executable in separate fields also enlarged every
// shared site, since both kinds of binding use the same enum.
enum LocalCode {
    Pending { ir: expr::Program, bound: bool },
    Native(TypedCode),
}

impl LocalCode {
    fn kernel(&mut self) -> Result<&TypedCode, String> {
        if let Self::Pending { ir, .. } = self {
            let code = TypedCode::from_ir(ir).map_err(|e| e.to_ora_string())?;
            *self = Self::Native(code);
        }
        let Self::Native(code) = self else {
            unreachable!("successful compilation publishes the typed kernel")
        };
        Ok(code)
    }
}

struct Parameterized {
    numeric: Option<Prepared>,
    ir: expr::Program,
    code: OnceLock<Result<TypedCode, super::plsql::PlException>>,
}

impl Parameterized {
    fn kernel(&self) -> Result<&TypedCode, String> {
        self.code
            .get_or_init(|| TypedCode::from_ir(&self.ir))
            .as_ref()
            .map_err(|e| e.to_ora_string())
    }
}

impl PreparedExpr {
    pub(crate) fn new(expr: &Expr) -> Self {
        Self {
            binding: Binding::Local {
                native: Prepared::new(expr),
                typed: LocalCode::Pending {
                    ir: expr::lower(expr),
                    bound: false,
                },
            },
            scratch: Vec::new(),
        }
    }

    /// Resolve window and PRIOR operands once while binding the operator.
    pub(crate) fn inputs(&mut self, mut bind: impl FnMut(&Expr) -> Option<usize>) {
        let Binding::Local {
            typed: LocalCode::Pending { ir, .. },
            ..
        } = &mut self.binding
        else {
            unreachable!("window and PRIOR inputs must be bound before compilation")
        };
        for instruction in &mut ir.instrs {
            if let Instr::Opaque(e) = instruction {
                if let Some(index) = bind(e) {
                    *instruction = Instr::Input(index);
                }
            }
        }
    }

    pub(crate) fn evaluate(&mut self, row: &RowCtx) -> Value {
        self.with_inputs(row, &[])
    }

    fn bind_schema(&mut self, row: &RowCtx) {
        if let Binding::Local {
            typed: LocalCode::Pending { ir, bound },
            native,
        } = &mut self.binding
        {
            if !*bound {
                if let Some(native) = native {
                    native.bind(row);
                }
                ir.bind(row);
                *bound = true;
            }
        }
    }

    /// Prepare typed exits too. Numeric columns can contain NULL at execution.
    pub(crate) fn prepare(&mut self, schema: &RowCtx) -> Result<(), String> {
        self.bind_schema(schema);
        match &mut self.binding {
            Binding::Local { typed, .. } => {
                typed.kernel()?;
            }
            Binding::Shared { program, .. } => {
                program.kernel()?;
            }
        }
        Ok(())
    }

    pub(crate) fn with_inputs(&mut self, row: &RowCtx, inputs: &[Value]) -> Value {
        self.bind_schema(row);
        let (code, values): (&TypedCode, &[Value]) = match &mut self.binding {
            Binding::Local { native, typed } => {
                if let Some(value) = native.as_mut().and_then(|kernel| kernel.run(row)) {
                    return value;
                }
                (typed.kernel().expect("SQL JIT publication failed"), inputs)
            }
            Binding::Shared { program, arguments } => {
                let (values, frame) = arguments.parts();
                if let Some(kernel) = &program.numeric {
                    if let Some(value) = kernel.run_bound(row, frame) {
                        return value;
                    }
                }
                (
                    program.kernel().expect("SQL JIT publication failed"),
                    values,
                )
            }
        };
        code.with_inputs(row, &mut self.scratch, None, None, values)
    }

    pub(crate) fn matches(&mut self, row: &RowCtx) -> bool {
        truthy(self.evaluate(row))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::ast::Column;

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn assignment_storage_fits_three_cache_lines() {
        const CACHE_LINE_BYTES: usize = 64;
        let bytes = size_of::<crate::sql::mutation::Assignment>();
        assert!(
            bytes <= 3 * CACHE_LINE_BYTES,
            "SET operand uses {bytes} bytes"
        );
    }

    #[test]
    fn local_exit_keeps_the_bound_column_and_numeric_entry() {
        let columns = [Column {
            name: "V".into(),
            ..Default::default()
        }];
        let schema = RowCtx::new(&columns, &[], &[]);
        for eager in [false, true] {
            let mut site = PreparedExpr::new(&Expr::Col("V".into()));
            if eager {
                site.prepare(&schema).unwrap();
            }
            for _ in 0..2 {
                for value in [
                    Value::Float(7.0),
                    Value::Null,
                    Value::Text("local".into()),
                    Value::Int(9_007_199_254_740_993),
                    Value::Float(11.0),
                ] {
                    let row = RowCtx::new(&columns, std::slice::from_ref(&value), &[]);
                    let actual = site.evaluate(&row);
                    match (actual, value) {
                        (Value::Float(a), Value::Float(b)) => assert_eq!(a, b),
                        (Value::Null, Value::Null) => {}
                        (Value::Text(a), Value::Text(b)) => assert_eq!(a, b),
                        (Value::Int(a), Value::Int(b)) => assert_eq!(a, b),
                        (got, expected) => panic!("got {got:?} for {expected:?}"),
                    }
                }
                assert!(matches!(
                    site.binding,
                    Binding::Local {
                        typed: LocalCode::Native(_),
                        ..
                    }
                ));
                site.prepare(&schema).unwrap();
            }
        }
    }
}
