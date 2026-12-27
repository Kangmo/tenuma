// lib.rs — shared crate root for the oracle-rust server.
pub mod auth;
pub mod net;
pub mod sql;
pub mod store;
pub mod ttc;
pub mod mlir;
pub mod codegen;
pub mod plsql_mir;
pub mod plsql_codegen;
pub mod native;
pub mod numa;
pub mod ha;
mod capacity;
mod jit_cache;
mod jit_emitter;
