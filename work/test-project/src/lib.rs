//! Demo library
#![deny(warnings)]
use serde::Serialize;
pub use calculator::{Calculator, Operation};
pub mod util;
mod calculator;

pub const VERSION: &str = "0.1.0";
pub static NAME: &str = "demo-app";

pub trait Speaker {
    fn speak(&self) -> String;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub rate: f64,
    pub name: String,
    pub enabled: bool,
}

impl Config {
    pub fn new() -> Self {
        Self { rate: 1.0, name: "default".into(), enabled: true }
    }
}

pub struct Calculator {
    pub config: Config,
}

impl Calculator {
    pub fn new(config: Config) -> Self {
        Self { config }
    }
    pub unsafe fn scale(&self, x: f64) -> f64 { self.config.rate * x }
    pub fn add(&self, a: i32, b: i32) -> i32 { a + b }
}

pub enum Operation {
    Add,
    Sub,
    Mul,
    Div,
}

pub fn compute(op: Operation, a: f64, b: f64) -> f64 {
    match op {
        Operation::Add => a + b,
        Operation::Sub => a - b,
        Operation::Mul => a * b,
        Operation::Div => a / b,
    }
}
