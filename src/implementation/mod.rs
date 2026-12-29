use std::collections::{HashMap, HashSet};
use std::fmt;

mod memory;
mod model;
mod runtime;
mod syntax;

use memory::{MAX_STRING_BYTES, array_bytes, initial_value, make_array, type_bytes, value_bytes};
use model::*;

pub use model::{Diagnostic, Program, Span, Value};
pub use runtime::{Execution, Host, HostResponse, Interpreter, RuntimeError};
pub use syntax::parse;

fn diagnostic(line: usize, column: usize, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        span: Span { line, column },
        message: message.into(),
    }
}
