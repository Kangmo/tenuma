// mlir/expr.rs — expression-level MLIR.
//
// SQL and PL/SQL expressions are lowered from the AST (`Expr`) into a flat
// list of SSA-style instructions before evaluation. Each instruction produces
// exactly one value, indexed by its position in the list; the root index is
// the expression's result. The interpreter below walks the instruction list
// in order, so every `eval` call — from the relational executor (mlir.rs)
// and from the PL/SQL interpreter (sql::plsql) — executes the same lowered
// form. Machine-code generation (src/codegen.rs) consumes this same IR.

use crate::sql::ast::{Expr, Value};
use crate::sql::{cast_value, cmp_val, eval_bin, eval_call, eval_un, like_match, truthy, RowCtx};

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

    fn test(&self, value: &Value, negated: bool) -> Value {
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

/// Execute a lowered program against one row context.
pub fn run(program: &Program, row: &RowCtx) -> Value {
    run_in(program, row, &mut Vec::new())
}

pub(crate) fn run_in(program: &Program, row: &RowCtx, values: &mut Vec<Value>) -> Value {
    values.clear();
    values.reserve(program.instrs.len());
    for instr in &program.instrs {
        values.push(step(program, instr, values, row));
    }
    std::mem::replace(&mut values[program.root], Value::Null)
}

fn at(values: &[Value], index: usize) -> Value { values[index].clone() }

fn step(program: &Program, instr: &Instr, values: &[Value], row: &RowCtx) -> Value {
    match instr {
        Instr::Const(value) => value.clone(),
        Instr::Slot(index) => row.vals.get(*index).cloned().unwrap_or(Value::Null),
        Instr::NumericIn {expr, set, negated} => set.test(&values[*expr], *negated),
        Instr::Col(name) => {
            if name.eq_ignore_ascii_case("ROWNUM") && row.rownum > 0 { return Value::Int(row.rownum); }
            row.lookup(name).unwrap_or(Value::Null)
        }
        Instr::Bin { op, left, right } => eval_bin(op, at(values, *left), at(values, *right)),
        Instr::Un { op, inner } => eval_un(op, at(values, *inner)),
        Instr::Call { name, args, .. } => {
            // eval_call takes Exprs; rebuild each argument as a literal of its
            // computed value, except column references, which must stay
            // columns (NEXTVAL/CURRVAL take a sequence name, not a value).
            let takes_name = matches!(name.as_str(), "NEXTVAL" | "CURRVAL");
            let arg_exprs: Vec<Expr> = args.iter().map(|&i| match (&program.instrs[i], takes_name) {
                (Instr::Col(col_name), true) => Expr::Col(col_name.clone()),
                _ => Expr::Lit(at(values, i)),
            }).collect();
            eval_call(name, &arg_exprs, &RowCtx::new(&[], &[], &[]))
        }
        Instr::In { expr, list, negated } => {
            let v = at(values, *expr);
            if v.is_null() { return Value::Null; }
            let mut saw_null = false;
            for &item in list {
                let iv = at(values, item);
                if iv.is_null() { saw_null = true; continue; }
                if cmp_val(&v, &iv) == std::cmp::Ordering::Equal { return Value::Bool(!negated); }
            }
            if saw_null { Value::Null } else { Value::Bool(*negated) }
        }
        Instr::Like { expr, pattern, escape, negated } => {
            let v = at(values, *expr);
            let p = at(values, *pattern);
            if v.is_null() || p.is_null() { return Value::Null; }
            let esc = escape.map(|e| at(values, e)).and_then(|e| match e { Value::Text(s) => s.chars().next(), _ => None });
            Value::Bool(if *negated { !like_match(&p.to_text(), &v.to_text(), esc) } else { like_match(&p.to_text(), &v.to_text(), esc) })
        }
        Instr::Between { expr, lo, hi, negated } => {
            let v = at(values, *expr);
            let a = at(values, *lo);
            let b = at(values, *hi);
            if v.is_null() || a.is_null() || b.is_null() { return Value::Null; }
            let inside = cmp_val(&v, &a) != std::cmp::Ordering::Less
                && cmp_val(&v, &b) != std::cmp::Ordering::Greater;
            Value::Bool(if *negated { !inside } else { inside })
        }
        Instr::IsNull { expr, negated } => Value::Bool(at(values, *expr).is_null() != *negated),
        Instr::DistinctFrom { left, right, negated } => {
            let l = at(values, *left);
            let r = at(values, *right);
            let distinct = match (&l, &r) {
                (Value::Null, Value::Null) => false,
                (Value::Null, _) | (_, Value::Null) => true,
                _ => cmp_val(&l, &r) != std::cmp::Ordering::Equal,
            };
            Value::Bool(distinct != *negated)
        }
        Instr::Case { base, whens, else_ } => {
            let base_v = base.map(|i| at(values, i));
            for &(when_idx, result_idx) in whens {
                let hit = match &base_v {
                    Some(bv) => {
                        let wv = at(values, when_idx);
                        !bv.is_null() && !wv.is_null() && cmp_val(bv, &wv) == std::cmp::Ordering::Equal
                    }
                    None => truthy(at(values, when_idx)),
                };
                if hit { return at(values, result_idx); }
            }
            match else_ { Some(e) => at(values, *e), None => Value::Null }
        }
        Instr::Cast { expr, ty } => cast_value(&at(values, *expr), ty),
        Instr::Bind(_) => Value::Null,
        Instr::QuantifiedValues { op, left, values: candidates, all } => {
            // Three-valued: ANY is decided by one TRUE, ALL by one FALSE.
            // A NULL comparison is UNKNOWN and only decides when no decisive
            // comparison exists. Empty set: ALL is true, ANY is false.
            let left_value = at(values, *left);
            let mut saw_unknown = false;
            for candidate in candidates {
                match eval_bin(op, left_value.clone(), candidate.clone()) {
                    Value::Bool(true) if !all => return Value::Bool(true),
                    Value::Bool(false) if *all => return Value::Bool(false),
                    Value::Null => saw_unknown = true,
                    _ => {}
                }
            }
            if saw_unknown { Value::Null } else { Value::Bool(*all) }
        }
        Instr::Opaque(_) => Value::Null,
    }
}
