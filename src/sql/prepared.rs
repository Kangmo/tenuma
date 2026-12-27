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
        ir: expr::Program,
        code: Option<TypedCode>,
        bound: bool,
    },
    Shared {
        program: Arc<Parameterized>,
        arguments: Arguments,
    },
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
                ir: expr::lower(expr),
                code: None,
                bound: false,
            },
            scratch: Vec::new(),
        }
    }

    /// Resolve window and PRIOR operands once while binding the operator.
    pub(crate) fn inputs(&mut self, mut bind: impl FnMut(&Expr) -> Option<usize>) {
        let Binding::Local { ir, .. } = &mut self.binding else {
            unreachable!("batch expressions cannot contain window or PRIOR operands")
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
            ir, bound, native, ..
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
            Binding::Local { ir, code, .. } => {
                *code = Some(TypedCode::from_ir(ir).map_err(|e| e.to_ora_string())?);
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
            Binding::Local {
                native, ir, code, ..
            } => {
                if let Some(value) = native.as_mut().and_then(|kernel| kernel.run(row)) {
                    return value;
                }
                let code = code.get_or_insert_with(|| {
                    TypedCode::from_ir(ir).expect("SQL JIT publication failed")
                });
                (&*code, inputs)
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
