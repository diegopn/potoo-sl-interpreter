//! A host-driven interpreter for the documented core of the SL/SLE language.

/// Canonical spelling of the assignment operator for source presentation.
pub const ASSIGNMENT_OPERATOR: &str = "=";

mod implementation;

pub use implementation::*;

pub use implementation::source_call_arguments as call_arguments;
