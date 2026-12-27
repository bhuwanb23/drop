use std::collections::HashMap;

/// Adds two numbers.
pub fn add(a: i32, b: i32) -> i32 {
    // BODY_MARKER_RUST
    a + b
}

pub struct Point {
    pub x: i32,
    pub y: i32,
}

pub enum Color {
    Red,
    Green,
}

pub trait Greeter {
    fn greet(&self) -> String;
    fn greet_loud(&self) -> String {
        self.greet()
    }
}

pub struct LoudGreeter;

impl Greeter for LoudGreeter {
    fn greet(&self) -> String {
        add(1, 2).to_string()
    }
}

impl LoudGreeter {
    pub fn new() -> Self {
        LoudGreeter
    }
}

pub const MAX_POINTS: usize = 10;

static mut COUNTER: i32 = 0;

pub type ScoreMap = HashMap<String, i32>;

#[test]
fn adds_numbers() {
    assert_eq!(add(2, 3), 5);
}

pub mod inner {
    pub fn nested_helper() -> i32 {
        42
    }
}

fn calls_add() -> i32 {
    add(4, 5)
}
