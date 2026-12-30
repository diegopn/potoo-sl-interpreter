use std::collections::{HashMap, HashSet};
use std::fmt;

mod editor;
mod editor_parse;
pub use editor_parse::{EditorParse, parse_for_editor};
mod editor_line;
pub use editor_line::{
    EditorCall, EditorConstruct, EditorDimension, EditorLineAnalysis, EditorSymbol, editor_line,
};
mod inspection;
mod language_info;
mod memory;
mod model;
mod runtime;
mod syntax;

use memory::{MAX_STRING_BYTES, array_bytes, initial_value, make_array, type_bytes, value_bytes};
use model::*;

pub use editor::{SourceRegion, SourceRegionKind, editor_regions};
pub use inspection::{SourceConstruct, SourceInfo, SourceSymbol};
pub use language_info::{BUILTIN_FUNCTIONS, LANGUAGE_KEYWORDS, RESERVED_WORDS};
pub use model::{Diagnostic, Program, Span, Value};
pub use runtime::{Execution, Host, HostResponse, Interpreter, RuntimeError};
pub use syntax::source_call_arguments;
pub use syntax::{ConstantCondition, constant_conditions};
pub use syntax::{EditorExpression, editor_expression};
pub use syntax::{EditorToken, EditorTokenKind, editor_tokens};
pub use syntax::{declared_names_in_partial_source, parse, parse_with_inspection};

fn diagnostic(line: usize, column: usize, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        span: Span { line, column },
        message: message.into(),
    }
}
