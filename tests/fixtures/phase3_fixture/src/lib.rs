//! Greeting service fixture for the Phase 3 first-run validation
//! (sub-phase 3.10). The canonical first task adds a `greet`
//! method to `Greeter`; this file intentionally has none yet.

mod validation;

/// Maximum supported name length for greetings.
pub const MAX_NAME_LENGTH: usize = 100;

/// A service that generates personalized greetings.
pub struct Greeter {
    pub default_greeting: String,
}

impl Greeter {
    pub fn new(greeting: String) -> Self {
        Self {
            default_greeting: greeting,
        }
    }
}
