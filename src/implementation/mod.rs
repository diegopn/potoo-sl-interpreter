use std::collections::{HashMap, HashSet};
use std::fmt;

mod model;
mod runtime;
mod syntax;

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
