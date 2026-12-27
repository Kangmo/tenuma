//! System V x86-64 code for direct calls to typed leaf operations. Only the
//! compiler matches AST variants. At runtime there is no instruction dispatch.
use crate::jit_cache::Code;
use crate::sql::plsql::PlException;
use std::any::Any;
use std::marker::PhantomData;
use std::panic::{catch_unwind, AssertUnwindSafe};

pub(crate) trait Context {
    type Frame<'a, 'b: 'a>;
    #[cfg(test)]
    fn on_invoke() {}
    fn fail<'a, 'b: 'a>(runtime: &mut Self::Frame<'a, 'b>, error: PlException);
}

// Rust cannot express a higher-ranked closure bound over a GAT with a
// lifetime constraint (rust-lang/rust#100013). Apply the closure bound to
// each concrete frame instead. No lifetimes are erased or extended.
pub(crate) trait Operation<C: Context> {
    fn run<'a, 'b: 'a>(&self, runtime: &mut C::Frame<'a, 'b>) -> Eval;
}

macro_rules! operations {
    ($context:ty, $runtime:ident) => {
        impl<F> $crate::jit_emitter::Operation<$context> for F
        where
            F: Fn(&mut $runtime<'_, '_>) -> $crate::jit_emitter::Eval,
        {
            fn run<'a, 'b: 'a>(&self, runtime: &mut $runtime<'a, 'b>) -> $crate::jit_emitter::Eval {
                self(runtime)
            }
        }
    };
}
pub(crate) use operations;

pub(crate) fn compile_error(reason: &str) -> PlException {
    PlException::from_ora_message(&format!("ORA-06550: native code: {reason}"))
}

type Operands = Vec<Box<dyn Any + Send + Sync>>;
pub(crate) type Eval = Result<bool, PlException>;

/// Generated code uses eax < 0 for exceptions and eax == 0 for a false
/// predicate. Each call site hard-wires its own function and operand address.
extern "C" fn invoke<C: Context, F>(runtime: &mut C::Frame<'_, '_>, operand: &F) -> i32
where
    F: Operation<C>,
{
    match catch_unwind(AssertUnwindSafe(|| {
        #[cfg(test)]
        C::on_invoke();
        operand.run(runtime)
    })) {
        Ok(Ok(predicate)) => i32::from(predicate),
        Ok(Err(error)) => {
            C::fail(runtime, error);
            -1
        }
        Err(_) => {
            C::fail(runtime, compile_error("runtime operation failed"));
            -1
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Label(usize);

pub(crate) struct MachineCode<C: Context> {
    _context: PhantomData<C>,
    code: Code,
    // Pinned boxes remain alive across code cache eviction and recursive calls.
    _operands: Operands,
    pub(crate) byte_count: usize,
}

impl<C: Context> MachineCode<C> {
    pub(crate) fn size(&self) -> usize {
        self.code.size()
    }

    pub(crate) fn run(&self, runtime: &mut C::Frame<'_, '_>) {
        // SAFETY: finish() only publishes a complete System V procedure. The
        // borrowed MachineCode pins its RX code and every typed operand for the
        // entire synchronous call. Runtime is reborrowed by one leaf at a time.
        unsafe {
            let entry: unsafe extern "C" fn(&mut C::Frame<'_, '_>) =
                std::mem::transmute(self.code.entry());
            entry(runtime);
        }
    }
}

pub(crate) struct Emitter<C: Context> {
    _context: PhantomData<C>,
    bytes: Vec<u8>,
    operands: Operands,
    labels: Vec<Option<usize>>,
    fixups: Vec<(usize, Label)>,
}

impl<C: Context> Emitter<C> {
    pub(crate) fn new() -> Self {
        Self {
            _context: PhantomData,
            // push rbx aligns rsp before calls. Preserve runtime in rbx.
            bytes: vec![0x53, 0x48, 0x89, 0xfb],
            operands: Vec::new(),
            labels: Vec::new(),
            fixups: Vec::new(),
        }
    }

    pub(crate) fn label(&mut self) -> Label {
        let target = Label(self.labels.len());
        self.labels.push(None);
        target
    }

    pub(crate) fn bind(&mut self, target: Label) {
        debug_assert!(self.labels[target.0].is_none());
        self.labels[target.0] = Some(self.bytes.len());
    }

    fn branch(&mut self, opcode: &[u8], target: Label) {
        self.bytes.extend_from_slice(opcode);
        self.fixups.push((self.bytes.len(), target));
        self.bytes.extend_from_slice(&0_i32.to_le_bytes());
    }

    pub(crate) fn jump(&mut self, target: Label) {
        self.branch(&[0xe9], target);
    }

    pub(crate) fn if_false(&mut self, target: Label) {
        self.branch(&[0x0f, 0x84], target); // jz after test eax, eax
    }

    pub(crate) fn call<F>(&mut self, error: Label, leaf: F)
    where
        F: Operation<C> + Send + Sync + 'static,
    {
        let data = Box::new(leaf);
        let operand = (&*data as *const F) as usize;
        self.operands.push(data);
        let address = invoke::<C, F> as *const () as usize;
        self.bytes.extend_from_slice(&[0x48, 0x89, 0xdf]); // mov rdi, rbx
        self.bytes.extend_from_slice(&[0x48, 0xbe]); // movabs rsi, operand
        self.bytes.extend_from_slice(&operand.to_le_bytes());
        self.bytes.extend_from_slice(&[0x48, 0xb8]); // movabs rax, invoke
        self.bytes.extend_from_slice(&address.to_le_bytes());
        self.bytes.extend_from_slice(&[0xff, 0xd0, 0x85, 0xc0]); // call rax; test eax,eax
        self.branch(&[0x0f, 0x88], error); // js error
    }

    pub(crate) fn finish(mut self) -> Result<MachineCode<C>, PlException> {
        self.bytes.extend_from_slice(&[0x5b, 0xc3]); // pop rbx; ret
        for (position, target) in self.fixups {
            let address = self.labels[target.0].ok_or_else(|| compile_error("unbound branch"))?;
            let rel32 = i32::try_from(address as i64 - (position + 4) as i64)
                .map_err(|_| compile_error("branch out of range"))?;
            self.bytes[position..position + 4].copy_from_slice(&rel32.to_le_bytes());
        }
        let code = Code::publish(&self.bytes, Vec::new())
            .ok_or_else(|| compile_error("unable to publish executable block"))?;
        Ok(MachineCode {
            _context: PhantomData,
            code,
            _operands: self.operands,
            byte_count: self.bytes.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestContext;
    struct Frame<'a, 'b> {
        count: &'a mut usize,
        error: &'b mut Option<PlException>,
    }

    impl Context for TestContext {
        type Frame<'a, 'b: 'a> = Frame<'a, 'b>;
        fn fail<'a, 'b: 'a>(runtime: &mut Self::Frame<'a, 'b>, error: PlException) {
            *runtime.error = Some(error);
        }
    }

    operations!(TestContext, Frame);

    #[test]
    fn branches_and_typed_call_targets_survive_repeated_execution() {
        let mut emitter = Emitter::<TestContext>::new();
        let start = emitter.label();
        let done = emitter.label();
        let limit = Box::new(15);
        emitter.bind(start);
        emitter.call(done, move |frame: &mut Frame| {
            *frame.count += 1;
            Ok(*frame.count < *limit)
        });
        emitter.if_false(done);
        emitter.jump(start);
        emitter.bind(done);
        let code = emitter.finish().unwrap();
        assert!(code.size() >= code.byte_count);
        for mut count in [0, 7] {
            let mut error = None;
            code.run(&mut Frame {
                count: &mut count,
                error: &mut error,
            });
            assert_eq!(count, 15);
            assert!(error.is_none());
        }
    }

    #[test]
    fn failures_leave_native_code_without_running_subsequent_calls() {
        for panic in [false, true] {
            let mut emitter = Emitter::<TestContext>::new();
            let end = emitter.label();
            emitter.call(end, move |_: &mut Frame| {
                assert!(!panic, "test a panicking runtime call");
                Err(PlException::new("NO_DATA_FOUND", ""))
            });
            emitter.call(end, |frame: &mut Frame| {
                *frame.count += 1;
                Ok(true)
            });
            emitter.bind(end);
            let mut count = 0;
            let mut error = None;
            emitter.finish().unwrap().run(&mut Frame {
                count: &mut count,
                error: &mut error,
            });
            assert_eq!(count, 0);
            assert_eq!(
                error.unwrap().name,
                if panic { "ORA_ERROR" } else { "NO_DATA_FOUND" }
            );
        }
    }

    #[test]
    fn rejects_missing_branch_destinations_before_publication() {
        let mut emitter = Emitter::<TestContext>::new();
        let missing = emitter.label();
        emitter.jump(missing);
        assert!(emitter.finish().is_err());
    }
}
