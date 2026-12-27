//! Native prefix and SSE2 counts over indexed groups of finite numbers.
//! Kernels depend on the comparison, independently of keys and thresholds.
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
        Some((schema.slot(column)?, value.narrow_key()?))
    }

    fn kernel(&self, tail: usize) -> Option<&'static Code> {
        // Generate distinct tails so an odd group never reads past its end.
        static SITES: [[OnceLock<Option<Code>>; 2]; 8] =
            [const { [const { OnceLock::new() }; 2] }; 8];
        SITES[self.comparison as usize][tail]
            .get_or_init(|| compile(self.comparison, tail != 0))
            .as_ref()
    }

    fn prefix_kernel(&self) -> Option<&'static Code> {
        static SITES: [OnceLock<Option<Code>>; 8] = [const { OnceLock::new() }; 8];
        SITES[self.comparison as usize]
            .get_or_init(|| compile_prefix(self.comparison))
            .as_ref()
    }

    pub fn prefix_count(&self, first: i64, counts: &[u32]) -> Option<i64> {
        let last = counts.len().checked_sub(1)?;
        let code = self.prefix_kernel()?;
        // SAFETY: the SysV kernel clamps the derived slot into 0..=last
        // before loading either u32. Both addresses are inside this slice.
        type Prefix = unsafe extern "C" fn(*const u32, i64, usize, f64) -> i64;
        let count: Prefix = unsafe { std::mem::transmute(code.entry()) };
        Some(unsafe { count(counts.as_ptr(), first, last, self.threshold) })
    }

    pub fn prepare(&self) {
        let _ = self.prefix_kernel();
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

// counts[i] is the number of keys below first+i. The strict cut is
// ceil(t), the inclusive cut is floor(t)+1. Compare to trunc(t) to
// handle negative fractions without requiring SSE4.1 rounding.
fn compile_prefix(comparison: Comparison) -> Option<Code> {
    let mut code = Emitter {
        bytes: Vec::new(),
        constants: Vec::new(),
        depth: 0,
    };
    let increment = match comparison {
        Comparison::Less | Comparison::GreaterEqual => 0x97, // seta
        Comparison::LessEqual | Comparison::Greater => 0x93, // setae
    };
    code.emit_all(&[0xf2, 0x48, 0x0f, 0x2c, 0xc0]); // cvttsd2si rax,xmm0
    code.emit_all(&[0xf2, 0x48, 0x0f, 0x2a, 0xc8]); // cvtsi2sd xmm1,rax
    code.emit_all(&[0x66, 0x0f, 0x2e, 0xc1]); // ucomisd xmm0,xmm1
    code.emit_all(&[0x0f, increment, 0xc1]); // setcc cl
    code.emit_all(&[0x0f, 0xb6, 0xc9]); // movzx ecx,cl
    code.emit_all(&[0x48, 0x01, 0xc8]); // add rax,rcx
    code.emit_all(&[0x31, 0xc9]); // xor ecx,ecx
    code.emit_all(&[0x48, 0x29, 0xf0]); // sub rax,rsi (first)
    code.emit_all(&[0x48, 0x0f, 0x48, 0xc1]); // cmovs rax,rcx
    code.emit_all(&[0x48, 0x39, 0xd0]); // cmp rax,rdx (last)
    code.emit_all(&[0x48, 0x0f, 0x47, 0xc2]); // cmova rax,rdx
    code.emit_all(&[0x8b, 0x04, 0x87]); // mov eax,[rdi+rax*4]
    if matches!(comparison, Comparison::Greater | Comparison::GreaterEqual) {
        code.emit_all(&[0x8b, 0x0c, 0x97]); // mov ecx,[rdi+rdx*4]
        code.emit_all(&[0x29, 0xc1]); // sub ecx,eax
        code.emit_all(&[0x89, 0xc8]); // mov eax,ecx
    }
    code.emit(0xc3);
    Code::publish(&code.bytes, Vec::new())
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

    #[test]
    fn prefix_kernel_clamps_signed_and_fractional_thresholds() {
        let values = [-3., -3., -1., 0., 0., 2.];
        let counts = [0, 2, 2, 3, 5, 5, 6];
        let limit = (1_i64 << f64::MANTISSA_DIGITS) - 1;
        for comparison in [
            Comparison::Less,
            Comparison::LessEqual,
            Comparison::Greater,
            Comparison::GreaterEqual,
        ] {
            for threshold in [
                -(limit as f64),
                -3.5,
                -3.,
                -2.5,
                -1.,
                -0.125,
                -0.,
                0.,
                0.25,
                1.,
                2.,
                2.01,
                3.,
                limit as f64,
            ] {
                let filter = Filter {
                    group: 0,
                    key: 0,
                    measure: 1,
                    threshold,
                    comparison,
                };
                filter.prepare();
                let expected = values
                    .iter()
                    .filter(|&&value| match comparison {
                        Comparison::Less => value < threshold,
                        Comparison::LessEqual => value <= threshold,
                        Comparison::Greater => value > threshold,
                        Comparison::GreaterEqual => value >= threshold,
                    })
                    .count() as i64;
                assert_eq!(filter.prefix_count(-3, &counts), Some(expected));
                assert_eq!(filter.prefix_count(-3, &[]), None);
                for origin in [-limit, limit - 1] {
                    let equal = threshold == origin as f64;
                    let less = (origin as f64) < threshold;
                    let hit = match comparison {
                        Comparison::Less => less,
                        Comparison::LessEqual => less || equal,
                        Comparison::Greater => !less && !equal,
                        Comparison::GreaterEqual => !less,
                    };
                    assert_eq!(filter.prefix_count(origin, &[0, 1]), Some(i64::from(hit)));
                }
            }
        }
    }
}
