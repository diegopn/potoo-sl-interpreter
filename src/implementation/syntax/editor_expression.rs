use super::super::model::Stmt;
use super::declarations::assignment_position;
use super::{statement_parts, strip_block_comments, strip_line_comment, strip_parentheses};

/// Original text used to explain a selected statement.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditorExpression {
    pub text: Option<String>,
    pub target: Option<String>,
    /// UTF-8 byte range of the first decimal integer literal in text, excluding its sign.
    pub integer_range: Option<std::ops::Range<usize>>,
}

fn integer_range(text: &str) -> Option<std::ops::Range<usize>> {
    use super::super::model::TokenKind;
    let tokens = super::lexer::expression_tokens(text, 1).ok()?;
    let mut characters = text.char_indices().peekable();
    let mut column = 1;
    for token in tokens {
        if !matches!(token.kind, TokenKind::Number(_)) {
            continue;
        }
        while column < token.column {
            characters.next()?;
            column += 1;
        }
        let (start, _) = *characters.peek()?;
        let end = start + token.end_column - token.column;
        let literal = &text[start..end];
        if literal
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'_')
            && literal.replace('_', "").parse::<i64>().is_ok()
        {
            return Some(start..end);
        }
    }
    None
}

fn nonempty(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

// Reuse the same statement and comment boundaries used by the parser.
// Multiline statements are deliberately omitted until their source map is available.
fn selected_statement(source: &str, line: usize, column: usize) -> Option<String> {
    let cleaned = strip_block_comments(source).ok()?;
    let row = strip_line_comment(cleaned.lines().nth(line.checked_sub(1)?)?);
    for (offset, part) in statement_parts(row) {
        let trimmed = part.trim();
        let start = row[..offset + part.find(trimmed)?].chars().count() + 1;
        if start == column {
            return nonempty(trimmed);
        }
    }
    None
}

/// Returns original text for a statement starting at a one-based position.
/// Invalid programs and unsupported or multiline statements return None.
pub fn editor_expression(source: &str, line: usize, column: usize) -> Option<EditorExpression> {
    let program = super::parse(source).ok()?;
    let mut statements: Vec<_> = program.body.iter().collect();
    for routine in program.routines.values() {
        statements.extend(&routine.body);
    }
    while let Some(statement) = statements.pop() {
        let (at, statement) = match statement {
            Stmt::Located(at, inner) => (Some(*at), inner.as_ref()),
            statement => (None, statement),
        };
        if at.is_some_and(|at| (at.line, at.column) == (line, column)) {
            let selected = selected_statement(source, line, column)?;
            let mut result = EditorExpression::default();
            match statement {
                Stmt::If(..) | Stmt::While(..) => {
                    let open = selected.find('{').unwrap_or(selected.len());
                    let (_, condition) = selected[..open].split_once(char::is_whitespace)?;
                    result.text = nonempty(strip_parentheses(condition));
                }
                Stmt::Assign(..) => {
                    let index = assignment_position(&selected)?;
                    result.target = nonempty(&selected[..index]);
                    result.text = nonempty(&selected[index + crate::ASSIGNMENT_OPERATOR.len()..]);
                }
                Stmt::Read(_) => {
                    let (_, args) = selected.split_once('(')?;
                    result.target = nonempty(args.strip_suffix(')')?);
                }
                Stmt::Print(_) => {
                    let (_, args) = selected.split_once('(')?;
                    result.text = nonempty(args.strip_suffix(')')?);
                }
                Stmt::Return(Some(_)) => {
                    result.text = nonempty(selected.strip_prefix("retorna")?);
                }
                _ => return None,
            }
            result.integer_range = result.text.as_deref().and_then(integer_range);
            return Some(result);
        }
        match statement {
            Stmt::If(_, yes, no) => {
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
    None
}
