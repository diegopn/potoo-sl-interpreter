use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Name,
    Dot,
    Open(char),
    Close(char),
    Comma,
    Other,
}

struct Token {
    line: usize,
    column: usize,
    range: Range<usize>,
    kind: Kind,
}

// The language lexer keeps literals and comments opaque. Only delimiters
// between the call's arguments participate in the grouping below.
fn arguments(
    source: &str,
    line: usize,
    column: usize,
    tokens: impl IntoIterator<Item = Token>,
) -> Vec<String> {
    let mut tokens = tokens
        .into_iter()
        .skip_while(|token| (token.line, token.column) != (line, column));
    let Some(first) = tokens.next() else {
        return Vec::new();
    };
    if first.kind != Kind::Name {
        return Vec::new();
    }
    let open = loop {
        let Some(token) = tokens.next() else {
            return Vec::new();
        };
        match token.kind {
            Kind::Name | Kind::Dot => {}
            Kind::Open('(') => break token,
            _ => return Vec::new(),
        }
    };
    let mut start = open.range.end;
    let mut stack = Vec::new();
    let mut result = Vec::new();
    for token in tokens {
        match token.kind {
            Kind::Open(c) => stack.push(c),
            Kind::Close(')') if stack.is_empty() => {
                let Some(last) = source.get(start..token.range.start) else {
                    return Vec::new();
                };
                if !last.trim().is_empty() {
                    result.push(last.trim().to_owned());
                }
                return result;
            }
            Kind::Close(c) => {
                let expected = match c {
                    ')' => '(',
                    ']' => '[',
                    '}' => '{',
                    _ => return Vec::new(),
                };
                if stack.pop() != Some(expected) {
                    return Vec::new();
                }
            }
            Kind::Comma if stack.is_empty() => {
                let Some(argument) = source.get(start..token.range.start) else {
                    return Vec::new();
                };
                result.push(argument.trim().to_owned());
                start = token.range.end;
            }
            _ => {}
        }
    }
    Vec::new()
}

// Map native lexer columns back to original UTF-8 byte offsets.
fn line_tokens(source: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut offset = 0;
    let Some(Ok(clean)) = super::scan_source_regions(source, |_, _, _| {}, &|| false) else {
        return tokens;
    };
    for (line_number, (raw, clean)) in source
        .split_inclusive('\n')
        .zip(clean.split_inclusive('\n'))
        .enumerate()
    {
        let line = raw.trim_end_matches(['\r', '\n']);
        let clean = clean.trim_end_matches(['\r', '\n']);
        let chars: Vec<_> = line
            .char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(line.len()))
            .collect();
        use super::super::model::TokenKind as T;
        use super::{
            lexer::expression_tokens as expression_tokens_for_arguments,
            strip_line_comment as strip_line_comment_for_arguments,
        };
        let line = strip_line_comment_for_arguments(clean);
        if let Ok(native) = expression_tokens_for_arguments(line, line_number + 1) {
            for token in native {
                let Some(&byte) = chars.get(token.column.saturating_sub(1)) else {
                    continue;
                };
                let start = offset + byte;
                let kind = match token.kind {
                    T::Name(_) => Kind::Name,
                    T::Dot => Kind::Dot,
                    T::LParen => Kind::Open('('),
                    T::RParen => Kind::Close(')'),
                    T::LBracket => Kind::Open('['),
                    T::RBracket => Kind::Close(']'),
                    T::LBrace => Kind::Open('{'),
                    T::RBrace => Kind::Close('}'),
                    T::Comma => Kind::Comma,
                    _ => Kind::Other,
                };
                let end = if matches!(
                    kind,
                    Kind::Open(_) | Kind::Close(_) | Kind::Comma | Kind::Dot
                ) {
                    start + 1
                } else {
                    start
                };
                tokens.push(Token {
                    line: line_number + 1,
                    column: token.column,
                    range: start..end,
                    kind,
                });
            }
        } else {
            tokens.push(Token {
                line: line_number + 1,
                column: 1,
                range: offset..offset,
                kind: Kind::Other,
            });
        }
        offset += raw.len();
    }
    tokens
}

/// Returns the original argument text of a call at a one-based source position.
pub fn call_arguments(source: &str, line: usize, column: usize) -> Vec<String> {
    arguments(source, line, column, line_tokens(source))
}
