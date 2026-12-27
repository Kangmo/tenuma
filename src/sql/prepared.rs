//! A prepared scalar has two native ABIs. A column can change between
//! numeric, text and NULL even within one scan.
use super::{truthy, Expr, RowCtx, TypedCode, Value};
use crate::{
    codegen::Prepared,
    mlir::expr::{self, Instr},
};
use std::sync::{Arc, OnceLock};

mod templates;
pub(super) use templates::Templates;

pub(crate) struct PreparedExpr {
    native: Option<Prepared>,
    fallback: Fallback,
    scratch: Vec<Value>,
}

enum Fallback {
    Local {
        ir: expr::Program,
        code: Option<TypedCode>,
        bound: bool,
    },
    Shared {
        program: Arc<Parameterized>,
        arguments: Vec<Value>,
    },
}

struct Parameterized {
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
            native: Prepared::new(expr),
            fallback: Fallback::Local {
                ir: expr::lower(expr),
                code: None,
                bound: false,
            },
            scratch: Vec::new(),
        }
    }

    /// Resolve window and PRIOR operands once while binding the operator.
    pub(crate) fn inputs(&mut self, mut bind: impl FnMut(&Expr) -> Option<usize>) {
        let Fallback::Local { ir, .. } = &mut self.fallback else {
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
        if let Fallback::Local { ir, bound, .. } = &mut self.fallback {
            if !*bound {
                if let Some(native) = &mut self.native {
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
        match &mut self.fallback {
            Fallback::Local { ir, code, .. } => {
                *code = Some(TypedCode::from_ir(ir).map_err(|e| e.to_ora_string())?);
            }
            Fallback::Shared { program, .. } => {
                program.kernel()?;
            }
        }
        Ok(())
    }

    pub(crate) fn with_inputs(&mut self, row: &RowCtx, inputs: &[Value]) -> Value {
        self.bind_schema(row);
        if let Some(value) = self.native.as_mut().and_then(|native| native.run(row)) {
            return value;
        }
        let (code, values): (&TypedCode, &[Value]) = match &mut self.fallback {
            Fallback::Local { ir, code, .. } => (
                code.get_or_insert_with(|| {
                    TypedCode::from_ir(ir).expect("SQL JIT publication failed")
                }),
                inputs,
            ),
            Fallback::Shared { program, arguments } => (
                program.kernel().expect("SQL JIT publication failed"),
                arguments,
            ),
        };
        code.with_inputs(row, &mut self.scratch, None, None, values)
    }

    pub(crate) fn matches(&mut self, row: &RowCtx) -> bool {
        truthy(self.evaluate(row))
    }
}
