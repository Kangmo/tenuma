use myutil::{greet, Config};
use demo_app::Calculator;

fn main() {
    let config = Config { rate: 0.5, name: "demo".into() };
    let c = Calculator::new(config);
    let v = c.add(10, 5);
    println!("{} {}", greet("world"), v);
}
