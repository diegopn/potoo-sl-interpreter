/// A direct boolean literal used as a decision condition.
/// Positions are one-based character positions of the literal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstantCondition {
    pub value: bool,
    pub line: usize,
    pub column: usize,
}

use super::lexer::expression_tokens;
use crate::implementation::model::{Expr, Stmt, TokenKind};

/// Returns direct boolean conditions in decisions in a complete program.
pub fn constant_conditions(source: &str) -> Vec<ConstantCondition> {
    let Ok(program) = super::parse(source) else {
        return Vec::new();
    };
    let lines: Vec<_> = source.lines().collect();
    let mut statements: Vec<_> = program.body.iter().collect();
    for routine in program.routines.values() {
        statements.extend(&routine.body);
    }
    let mut output = Vec::new();
    while let Some(statement) = statements.pop() {
        let (at, statement) = match statement {
            Stmt::Located(at, inner) => (Some(*at), inner.as_ref()),
            statement => (None, statement),
        };
        match statement {
            Stmt::If(condition, yes, no) => {
                if let (Expr::Boolean(value), Some(at)) = (condition, at) {
                    if let Some(line) = lines.get(at.line.saturating_sub(1)) {
                        if let Ok(tokens) = expression_tokens(line, at.line) {
                            if let Some(token) = tokens.iter().find(|token| {
                                token.column >= at.column && matches!(&token.kind,
                                    TokenKind::Name(name) if (*value && matches!(name.as_str(), "TRUE" | "SI"))
                                    || (!*value && matches!(name.as_str(), "FALSE" | "NO")))
                            }) {
                                output.push(ConstantCondition { value: *value, line: at.line, column: token.column });
                            }
                        }
                    }
                }
                statements.extend(yes);
                statements.extend(no);
            }
            Stmt::While(_, body) | Stmt::Repeat(body, _) | Stmt::For(_, _, _, _, body) => {
                statements.extend(body)
            }
            Stmt::Eval(cases, otherwise) => {
                for (_, body) in cases {
                    statements.extend(body);
                }
                statements.extend(otherwise);
            }
            _ => {}
        }
    }
    output.sort_by_key(|item| (item.line, item.column));
    output
}
