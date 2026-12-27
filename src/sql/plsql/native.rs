//! Native PL/SQL for blocks outside the unboxed numeric subset.
//! The program owns its literals, SQL plans and compiled scalar expressions.
//! Execution state lives in the current invocation, including on recursion.
mod lower;

use super::*;
use crate::jit_emitter::{compile_error, Context, MachineCode};
use std::collections::VecDeque;
use std::ops::RangeInclusive;
use std::sync::{Arc, LazyLock, Mutex};

struct BlockContext;
crate::jit_emitter::operations!(BlockContext, Runtime);

impl Context for BlockContext {
    type Frame<'a, 'b: 'a> = Runtime<'a, 'b>;

    fn fail<'a, 'b: 'a>(runtime: &mut Self::Frame<'a, 'b>, error: PlException) {
        runtime.pending = Some(error);
    }
}

#[derive(Default)]
struct LoopState {
    range: Option<RangeInclusive<i64>>,
    iterations: i64,
}

impl LoopState {
    fn guard(&mut self) -> Result<(), PlException> {
        self.iterations += 1;
        if self.iterations > MAX_LOOP_ITERATIONS {
            return Err(PlException::new(
                "VALUE_ERROR",
                "loop iteration limit exceeded",
            ));
        }
        Ok(())
    }
}

struct Runtime<'call, 'store> {
    executor: &'call mut PlExecutor<'store>,
    env: &'call mut PlEnv,
    frame_depth: usize,
    loops: Vec<LoopState>,
    cursor_bindings: Vec<(String, Option<CursorState>)>,
    selector: Value,
    pending: Option<PlException>,
    caught: Option<PlException>,
    flow: PlFlow,
}

struct Program {
    code: MachineCode<BlockContext>,
    loop_count: usize,
    size: usize,
}

impl Program {
    fn run(&self, executor: &mut PlExecutor, env: &mut PlEnv) -> Result<PlFlow, PlException> {
        env.push_frame();
        let mut runtime = Runtime {
            executor,
            frame_depth: env.frames.len(),
            env,
            loops: (0..self.loop_count).map(|_| LoopState::default()).collect(),
            cursor_bindings: Vec::new(),
            selector: Value::Null,
            pending: None,
            caught: None,
            flow: PlFlow::Normal,
        };
        self.code.run(&mut runtime);
        runtime.env.frames.truncate(runtime.frame_depth - 1);
        // Restore shadowed cursors on normal return, EXIT and exception alike.
        for (name, previous) in runtime.cursor_bindings.into_iter().rev() {
            if let Some(cursor) = previous {
                runtime.executor.cursors.insert(name, cursor);
            } else {
                runtime.executor.cursors.remove(&name);
            }
        }
        if std::env::var_os("ORACLE_PLSQL_TRACE").is_some() {
            eprintln!("plsql-native: block bytes={}", self.code.byte_count);
        }
        match runtime.pending {
            Some(exception) => Err(exception),
            None => Ok(runtime.flow),
        }
    }
}

// Unlike a numeric mapping, this cache entry must keep its typed operands
// alive too. Bound the serialized keys and RX mappings together.
const CACHE_BYTES: usize = 4 * 1024 * 1024;
#[derive(Default)]
struct ProgramCache {
    entries: HashMap<Arc<[u8]>, Arc<Program>>,
    order: VecDeque<Arc<[u8]>>,
    bytes: usize,
}

impl ProgramCache {
    fn insert(&mut self, key: Vec<u8>, program: Arc<Program>) {
        let bytes = key.len().saturating_add(program.size);
        if bytes > CACHE_BYTES || self.entries.contains_key(key.as_slice()) {
            return;
        }
        while self.bytes > CACHE_BYTES - bytes {
            let oldest = self.order.pop_front().expect("invalid native cache size");
            let old = self
                .entries
                .remove(&oldest)
                .expect("missing native cache entry");
            self.bytes -= oldest.len() + old.size;
        }
        let key: Arc<[u8]> = key.into();
        self.bytes += bytes;
        self.entries.insert(key.clone(), program);
        self.order.push_back(key);
    }
}

static CACHE: LazyLock<Mutex<ProgramCache>> = LazyLock::new(Default::default);

pub(super) fn execute(
    block: &PlBlock,
    executor: &mut PlExecutor,
    env: &mut PlEnv,
) -> Result<PlFlow, PlException> {
    let key = bincode::serialize(block).map_err(|_| compile_error("invalid block"))?;
    let lock = || {
        CACHE
            .lock()
            .map_err(|_| compile_error("code cache unavailable"))
    };
    let cached = lock()?.entries.get(key.as_slice()).cloned();
    let program = if let Some(hit) = cached {
        hit
    } else {
        let program = Arc::new(lower::compile(block)?);
        lock()?.insert(key, program.clone());
        program
    };
    // Recursive stored functions must never inherit a cache lock.
    program.run(executor, env)
}
