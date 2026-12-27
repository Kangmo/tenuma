//! Compile a statement family once. Bound data always comes from the
//! invoking session. No executable pointer addresses a parsed statement.
use super::{plsql::PlException, Statement, Store};
use crate::jit_emitter::{operations, Context, Emitter, MachineCode};
use std::sync::{LazyLock, OnceLock};

pub(crate) fn tracing() -> bool {
    static ENABLED: LazyLock<bool> =
        LazyLock::new(|| std::env::var_os("ORACLE_SQL_TRACE").is_some());
    *ENABLED
}

pub(super) struct Command;
pub(super) struct Frame<'a, 'b> {
    statement: &'b Statement,
    store: &'a mut Store,
    result: String,
}
impl Context for Command {
    type Frame<'a, 'b: 'a> = Frame<'a, 'b>;
    fn fail<'a, 'b: 'a>(frame: &mut Frame<'a, 'b>, error: PlException) {
        frame.result = error.to_ora_string();
    }
}
operations!(Command, Frame);

pub(super) type Site = OnceLock<Result<MachineCode<Command>, PlException>>;

pub(super) fn run(
    site: &Site,
    statement: &Statement,
    store: &mut Store,
    body: fn(&Statement, &mut Store) -> String,
) -> String {
    let code = site.get_or_init(|| {
        let mut emitter = Emitter::<Command>::new();
        let end = emitter.label();
        emitter.call(end, move |frame: &mut Frame| {
            frame.result = body(frame.statement, frame.store);
            Ok(true)
        });
        emitter.bind(end);
        emitter.finish()
    });
    let code = match code {
        Ok(c) => c,
        Err(e) => return e.to_ora_string(),
    };
    let mut frame = Frame {
        statement,
        store,
        result: String::new(),
    };
    code.run(&mut frame);
    if tracing() {
        eprintln!("sql-native: statement bytes={}", code.byte_count);
    }
    frame.result
}

// Each expansion has its own typed entry, so the native call invokes only
// the selected implementation. The pattern inside the body binds operands.
macro_rules! statements {
    ($stmt:ident,$store:ident, $($pattern:pat => $body:expr),+ $(,)?) => {{
        #[allow(unused_variables)]
        match $stmt {
            $($pattern => {
                static SITE: $crate::sql::native::Site = std::sync::OnceLock::new();
                $crate::sql::native::run(&SITE,$stmt,$store,|$stmt,$store|{
                    let $pattern = $stmt else { unreachable!("wrong native statement binding") };
                    $body
                })
            })+
        }
    }}
}
pub(super) use statements;
