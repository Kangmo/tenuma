// mlir/expr.rs — expression-level MLIR.
//
// SQL and PL/SQL expressions are lowered from the AST (`Expr`) into a flat
// list of SSA-style instructions before evaluation. Each instruction produces
// exactly one value, indexed by its position in the list; the root index is
// the expression's result. Native lowering selects helpers and branches
// before the first row. No instruction list is interpreted at execution.

use crate::sql::ast::{Expr, Value};
use crate::sql::{cmp_val, RowCtx};

#[derive(Debug, Clone)]
pub enum Instr {
    Const(Value),
    Col(String),
    Slot(usize),
    NumericIn { expr: usize, set: Box<NumericSet>, negated: bool },
    Bin { op: String, left: usize, right: usize },
    Un { op: String, inner: usize },
    Call { name: String, args: Vec<usize>, distinct: bool },
    In { expr: usize, list: Vec<usize>, negated: bool },
    Like { expr: usize, pattern: usize, escape: Option<usize>, negated: bool },
    Between { expr: usize, lo: usize, hi: usize, negated: bool },
    IsNull { expr: usize, negated: bool },
    DistinctFrom { left: usize, right: usize, negated: bool },
    Case { base: Option<usize>, whens: Vec<(usize, usize)>, else_: Option<usize> },
    Cast { expr: usize, ty: String },
    Bind(String),
    QuantifiedValues { op: String, left: usize, values: Vec<Value>, all: bool },
    /// Subqueries, EXISTS, quantified (unresolved) and window functions are
    /// resolved by the executor before row evaluation; if one reaches here it
    /// evaluates to NULL, matching the previous tree-walking behaviour.
    Opaque(Expr),
    GroupCall { name: String, args: Vec<Expr>, distinct: bool },
}

#[derive(Debug, Clone)]
pub struct Program {
    pub instrs: Vec<Instr>,
    pub root: usize,
}

impl Program {
    // A prepared program is local to one operator with a stable input schema.
    pub(crate) fn bind(&mut self, row: &RowCtx) {
        if self.instrs.iter().any(|i| matches!(i, Instr::Call {name, ..}
            if matches!(name.as_str(), "NEXTVAL" | "CURRVAL"))) { return; }
        for instr in &mut self.instrs {
            if let Instr::Col(name) = instr {
                if !name.eq_ignore_ascii_case("ROWNUM") {
                    if let Some(index) = row.slot(name) { *instr = Instr::Slot(index); }
                }
            }
        }
    }
}

/// Precompute large constant lists once. Preserve exact int comparisons,
/// numeric coercion, nonnumeric probes and SQL's separate UNKNOWN result.
#[derive(Debug, Clone, Default)]
pub struct NumericSet {
    buckets: std::collections::HashMap<u64, Vec<Value>>,
    has_null: bool,
}

pub(super) const MIN_HASH_LIST: usize = 16;

impl NumericSet {
    fn build(list: &[Expr]) -> Option<Self> {
        if list.len() < MIN_HASH_LIST { return None; }
        let mut set = Self::default();
        for expr in list {
            let Expr::Lit(value) = expr else { return None };
            if value.is_null() { set.has_null = true; }
            else { set.buckets.entry(value.numeric_key()?).or_default().push(value.clone()); }
        }
        Some(set)
    }

    pub(crate) fn test(&self, value: &Value, negated: bool) -> Value {
        if value.is_null() { return Value::Null; }
        let equal = |item: &Value| cmp_val(value, item).is_eq();
        let found = match value.numeric_key() {
            Some(key) => self.buckets.get(&key).is_some_and(|bucket| bucket.iter().any(equal)),
            None => self.buckets.values().flatten().any(equal),
        };
        if found { Value::Bool(!negated) }
        else if self.has_null { Value::Null }
        else { Value::Bool(negated) }
    }
}

/// Lower an AST expression into MLIR instructions (post-order: operands are
/// emitted before the instruction that consumes them).
pub fn lower(expr: &Expr) -> Program {
    let mut instrs = Vec::new();
    let root = lower_into(expr, &mut instrs);
    Program { instrs, root }
}

fn lower_into(expr: &Expr, instrs: &mut Vec<Instr>) -> usize {
    let push = |instrs: &mut Vec<Instr>, instr: Instr| -> usize {
        instrs.push(instr);
        instrs.len() - 1
    };
    match expr {
        Expr::Lit(value) => push(instrs, Instr::Const(value.clone())),
        Expr::Col(name) => push(instrs, Instr::Col(name.clone())),
        Expr::Bin { op, left, right } => {
            let left = lower_into(left, instrs);
            let right = lower_into(right, instrs);
            push(instrs, Instr::Bin { op: op.clone(), left, right })
        }
        Expr::Un { op, inner } => {
            let inner = lower_into(inner, instrs);
            push(instrs, Instr::Un { op: op.clone(), inner })
        }
        Expr::Call { name, args, distinct } if crate::sql::is_agg(name) || name=="GROUPING" => {
            // Retain dependencies for projection pruning and purity analysis.
            for arg in args { lower_into(arg, instrs); }
            push(instrs, Instr::GroupCall {name:name.clone(), args:args.clone(), distinct:*distinct})
        }
        Expr::Call { name, args, distinct } => {
            let args = args.iter().map(|a| lower_into(a, instrs)).collect();
            push(instrs, Instr::Call { name: name.clone(), args, distinct: *distinct })
        }
        Expr::In { expr, list, negated } => {
            let expr = lower_into(expr, instrs);
            if let Some(set) = NumericSet::build(list) {
                return push(instrs, Instr::NumericIn {expr, set: Box::new(set), negated: *negated});
            }
            let list = list.iter().map(|e| lower_into(e, instrs)).collect();
            push(instrs, Instr::In { expr, list, negated: *negated })
        }
        Expr::Like { expr, pattern, escape, negated } => {
            let expr = lower_into(expr, instrs);
            let pattern = lower_into(pattern, instrs);
            let escape = escape.as_ref().map(|e| lower_into(e, instrs));
            push(instrs, Instr::Like { expr, pattern, escape, negated: *negated })
        }
        Expr::Between { expr, lo, hi, negated } => {
            let expr = lower_into(expr, instrs);
            let lo = lower_into(lo, instrs);
            let hi = lower_into(hi, instrs);
            push(instrs, Instr::Between { expr, lo, hi, negated: *negated })
        }
        Expr::IsNull { expr, negated } => {
            let expr = lower_into(expr, instrs);
            push(instrs, Instr::IsNull { expr, negated: *negated })
        }
        Expr::DistinctFrom { left, right, negated } => {
            let left = lower_into(left, instrs);
            let right = lower_into(right, instrs);
            push(instrs, Instr::DistinctFrom { left, right, negated: *negated })
        }
        Expr::Case { base, whens, else_ } => {
            let base = base.as_ref().map(|b| lower_into(b, instrs));
            let whens = whens.iter().map(|(w, r)| (lower_into(w, instrs), lower_into(r, instrs))).collect();
            let else_ = else_.as_ref().map(|e| lower_into(e, instrs));
            push(instrs, Instr::Case { base, whens, else_ })
        }
        Expr::Cast { expr, ty } => {
            let expr = lower_into(expr, instrs);
            push(instrs, Instr::Cast { expr, ty: ty.clone() })
        }
        Expr::Bind(name) => push(instrs, Instr::Bind(name.clone())),
        Expr::QuantifiedValues { op, left, values, all } => {
            let left = lower_into(left, instrs);
            push(instrs, Instr::QuantifiedValues { op: op.clone(), left, values: values.clone(), all: *all })
        }
        Expr::Prior(_) | Expr::Subquery(_) | Expr::InSubquery { .. } | Expr::Exists(_)
        | Expr::Quantified { .. } | Expr::Window { .. } => push(instrs, Instr::Opaque(expr.clone())),
    }
}

/// Execute an already lowered program through the typed native compiler.
pub fn run(program: &Program, row: &RowCtx) -> Value {
    crate::sql::plsql::expression::Program::from_ir(program)
        .expect("SQL JIT publication failed")
        .sql(row, &mut Vec::new(), None, None)
}
