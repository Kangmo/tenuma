//! SSE2 count over an indexed group of finite numbers. Generate one
//! loop per comparison, independent of the key and threshold bindings.
use super::{Code, Emitter};
use crate::sql::{ast::Expr, RowCtx};
use std::sync::OnceLock;

type Count = unsafe extern "C" fn(*const f64, usize, f64) -> i64;

// Intel CMPPD predicate encodings. Ordered inputs make NLE and NLT
// equivalent to greater-than and greater-than-or-equal, respectively.
#[derive(Clone, Copy)]
#[repr(u8)]
enum Comparison {
    Less = 1,
    LessEqual = 2,
    Greater = 6,
    GreaterEqual = 5,
}

pub(crate) struct Filter {
    pub group: usize,
    pub key: u64,
    pub measure: usize,
    threshold: f64,
    comparison: Comparison,
}

impl Filter {
    pub fn bind(expr: &Expr, schema: &RowCtx) -> Option<Self> {
        let Expr::Bin { op, left, right } = expr else {
            return None;
        };
        if op != "and" {
            return None;
        }
        let ((group, key), range) = match (&**left, &**right) {
            (Expr::Bin { op, left, right }, range) if op == "=" => {
                (Self::operand(left, right, schema)?, range)
            }
            (range, Expr::Bin { op, left, right }) if op == "=" => {
                (Self::operand(left, right, schema)?, range)
            }
            _ => return None,
        };
        let Expr::Bin { op, left, right } = range else {
            return None;
        };
        let comparison = match op.as_str() {
            "<" => Comparison::Less,
            "<=" => Comparison::LessEqual,
            ">" => Comparison::Greater,
            ">=" => Comparison::GreaterEqual,
            _ => return None,
        };
        let (measure, threshold) = Self::operand(left, right, schema)?;
        Some(Self {
            group,
            key,
            measure,
            threshold: f64::from_bits(threshold),
            comparison,
        })
    }

    fn operand(left: &Expr, right: &Expr, schema: &RowCtx) -> Option<(usize, u64)> {
        let (Expr::Col(column), Expr::Lit(value)) = (left, right) else {
            return None;
        };
        if column.eq_ignore_ascii_case("ROWNUM") {
            return None;
        }
        Some((schema.slot(column)?, value.numeric_key()?))
    }

    fn kernel(&self, tail: usize) -> Option<&'static Code> {
        // Generate distinct tails so an odd group never reads past its end.
        static SITES: [[OnceLock<Option<Code>>; 2]; 8] =
            [const { [const { OnceLock::new() }; 2] }; 8];
        SITES[self.comparison as usize][tail]
            .get_or_init(|| compile(self.comparison, tail != 0))
            .as_ref()
    }

    pub fn prepare(&self) {
        // Earlier writes may change parity. A missing optional kernel
        // selects the already compiled scalar scan.
        for tail in 0..=1 {
            let _ = self.kernel(tail);
        }
    }

    pub fn count(&self, values: &[f64]) -> Option<i64> {
        if values.len() < 2 {
            return None;
        }
        let tail = values.len() % 2;
        let code = self.kernel(tail)?;
        // SAFETY: Linux x86-64 SysV passes the slice base in rdi, the
        // nonzero even prefix length in rsi and threshold in xmm0. Only
        // the odd-length site accesses values[prefix]. Code is static RX.
        let count: Count = unsafe { std::mem::transmute(code.entry()) };
        Some(unsafe { count(values.as_ptr(), values.len() - tail, self.threshold) })
    }
}

fn compile(comparison: Comparison, tail: bool) -> Option<Code> {
    let mut code = Emitter {
        bytes: Vec::new(),
        constants: Vec::new(),
        depth: 0,
    };
    code.emit_all(&[0x31, 0xc0]); // xor eax,eax
    code.emit_all(&[0x66, 0x0f, 0xef, 0xd2]); // pxor xmm2,xmm2
    code.emit_all(&[0x66, 0x0f, 0x14, 0xc0]); // unpcklpd xmm0,xmm0
    let start = code.bytes.len();
    code.emit_all(&[0x66, 0x0f, 0x10, 0x0c, 0xc7]); // movupd xmm1,[rdi+rax*8]
    code.emit_all(&[0x66, 0x0f, 0xc2, 0xc8, comparison as u8]); // cmppd xmm1,xmm0
    code.emit_all(&[0x66, 0x0f, 0xfb, 0xd1]); // psubq xmm2,xmm1 (true is -1)
    code.emit_all(&[0x48, 0x83, 0xc0, 0x02]); // add rax,2
    code.emit_all(&[0x48, 0x39, 0xf0]); // cmp rax,rsi
    let distance = i8::try_from(code.bytes.len() + 2 - start).ok()?;
    code.emit_all(&[0x72, (-distance) as u8]); // jb start
    if tail {
        // The memory form of MOVSD clears the high lane.
        code.emit_all(&[0xf2, 0x0f, 0x10, 0x0c, 0xc7]); // movsd xmm1,[rdi+rax*8]
        code.emit_all(&[0xf2, 0x0f, 0xc2, 0xc8, comparison as u8]); // cmpsd
        code.emit_all(&[0x66, 0x0f, 0xfb, 0xd1]); // psubq xmm2,xmm1
    }
    code.emit_all(&[0x66, 0x0f, 0x70, 0xca, 0x4e]); // pshufd xmm1,xmm2,78
    code.emit_all(&[0x66, 0x0f, 0xd4, 0xd1]); // paddq xmm2,xmm1
    code.emit_all(&[0x66, 0x48, 0x0f, 0x7e, 0xd0]); // movq rax,xmm2
    code.emit(0xc3);
    Code::publish(&code.bytes, Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_every_tail_and_predicate_to_scalar_results() {
        let values = [-3.5, -0., 0., 0.1, 1., 1., 3., 5., 9., -0.25];
        for comparison in [
            Comparison::Less,
            Comparison::LessEqual,
            Comparison::Greater,
            Comparison::GreaterEqual,
        ] {
            for threshold in [-3.5, 0., 0.1, 1., 5., 10.] {
                let filter = Filter {
                    group: 0,
                    key: 0,
                    measure: 1,
                    comparison,
                    threshold,
                };
                for len in 0..=values.len() {
                    let slice = &values[..len];
                    let expected = slice
                        .iter()
                        .filter(|&&v| match comparison {
                            Comparison::Less => v < threshold,
                            Comparison::LessEqual => v <= threshold,
                            Comparison::Greater => v > threshold,
                            Comparison::GreaterEqual => v >= threshold,
                        })
                        .count() as i64;
                    assert_eq!(filter.count(slice), (len >= 2).then_some(expected));
                }
            }
        }
    }
}
