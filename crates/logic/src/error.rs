//! One error type for all use cases.

/// A refusal the user can act on. The screen turns the code into a sentence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppError {
    /// Stable code, also the screen text key.
    pub code: &'static str,
    /// Technical hint for developers. Never holds names, amounts, numbers or passwords.
    pub hint: String,
}

impl AppError {
    /// Builds an error that needs no further hint.
    pub fn new(code: &'static str) -> AppError {
        AppError { code, hint: String::new() }
    }

    /// Builds an error with a technical hint.
    pub fn with_hint(code: &'static str, hint: impl ToString) -> AppError {
        AppError { code, hint: hint.to_string() }
    }
}
