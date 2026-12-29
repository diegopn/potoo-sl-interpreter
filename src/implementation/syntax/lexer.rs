use super::*;

pub(super) fn trim_source_line(source: &str) -> &str {
    let bytes = source.as_bytes();
    let has_ascii_whitespace_at_edge = bytes.first().is_some_and(|byte| byte.is_ascii_whitespace())
        || bytes.last().is_some_and(|byte| byte.is_ascii_whitespace());

    if has_ascii_whitespace_at_edge {
        source.trim_ascii().trim()
    } else {
        source.trim()
    }
}

pub(super) fn expression_tokens(source: &str, line: usize) -> Result<Vec<Token>, Diagnostic> {
    let mut at = 0;
    let mut column = 1;
    let mut tokens = Vec::new();
    while at < source.len() {
        let c = source[at..]
            .chars()
            .next()
            .expect("byte offset must point to a character boundary");
        let token_column = column;
        if c.is_whitespace() {
            at += c.len_utf8();
            column += 1;
            continue;
        }
        if c == '"' || c == '\'' {
            let delimiter = c;
            at += c.len_utf8();
            column += 1;
            let content_start = at;
            let mut segment_start = at;
            let mut value: Option<String> = None;
            let mut closed = false;
            while at < source.len() {
                let current = source[at..]
                    .chars()
                    .next()
                    .expect("byte offset must point to a character boundary");
                if current == delimiter {
                    at += current.len_utf8();
                    column += 1;
                    closed = true;
                    break;
                }
                if current == '\\' {
                    value
                        .get_or_insert_with(String::new)
                        .push_str(&source[segment_start..at]);
                    at += current.len_utf8();
                    column += 1;
                    let Some(next) = source[at..].chars().next() else {
                        break;
                    };
                    value
                        .as_mut()
                        .expect("escape initializes the string")
                        .push(match next {
                            'n' => '\n',
                            'r' => '\r',
                            't' => '\t',
                            other => other,
                        });
                    at += next.len_utf8();
                    column += 1;
                    segment_start = at;
                } else {
                    at += current.len_utf8();
                    column += 1;
                }
            }
            if !closed {
                return Err(Diagnostic {
                    span: Span {
                        line,
                        column: token_column,
                    },
                    message: "unterminated string literal".into(),
                });
            }
            let value = match value {
                Some(mut value) => {
                    value.push_str(&source[segment_start..at - delimiter.len_utf8()]);
                    value
                }
                None => source[content_start..at - delimiter.len_utf8()].to_owned(),
            };
            tokens.push(Token {
                kind: TokenKind::String(value),
                column: token_column,
            });
            continue;
        }
        if c.is_ascii_digit()
            || c == '.'
                && source
                    .as_bytes()
                    .get(at + 1)
                    .is_some_and(u8::is_ascii_digit)
        {
            let start = at;
            while at < source.len() && source.as_bytes()[at].is_ascii_digit() {
                at += 1;
                column += 1;
            }
            if source.as_bytes().get(at) == Some(&b'.') {
                at += 1;
                column += 1;
                while at < source.len() && source.as_bytes()[at].is_ascii_digit() {
                    at += 1;
                    column += 1;
                }
            }
            if matches!(source.as_bytes().get(at), Some(b'e' | b'E')) {
                at += 1;
                column += 1;
                if matches!(source.as_bytes().get(at), Some(b'+' | b'-')) {
                    at += 1;
                    column += 1;
                }
                let exponent_start = at;
                while at < source.len() && source.as_bytes()[at].is_ascii_digit() {
                    at += 1;
                    column += 1;
                }
                if exponent_start == at {
                    return Err(Diagnostic {
                        span: Span {
                            line,
                            column: token_column,
                        },
                        message: "scientific notation requires exponent digits".into(),
                    });
                }
            }
            let text = &source[start..at];
            let number: f64 = text.parse().map_err(|_| Diagnostic {
                span: Span {
                    line,
                    column: token_column,
                },
                message: format!("invalid number `{text}`"),
            })?;
            if !number.is_finite() {
                return Err(Diagnostic {
                    span: Span {
                        line,
                        column: token_column,
                    },
                    message: format!("number `{text}` is outside the supported range"),
                });
            }
            tokens.push(Token {
                kind: TokenKind::Number(number),
                column: token_column,
            });
            continue;
        }
        if is_identifier_start(c) {
            let start = at;
            while at < source.len() {
                let current = source[at..]
                    .chars()
                    .next()
                    .expect("byte offset must point to a character boundary");
                if !is_identifier_continue(current) {
                    break;
                }
                at += current.len_utf8();
                column += 1;
            }
            tokens.push(Token {
                kind: TokenKind::Name(source[start..at].to_owned()),
                column: token_column,
            });
            continue;
        }
        if source[at..].starts_with("...") {
            tokens.push(Token {
                kind: TokenKind::Ellipsis,
                column: token_column,
            });
            at += 3;
            column += 3;
            continue;
        }
        let symbolic = if source[at..].starts_with("&&") {
            Some("and")
        } else if source[at..].starts_with("||") {
            Some("or")
        } else if c == '!' && !source[at..].starts_with("!=") {
            Some("not")
        } else {
            None
        };
        if let Some(word) = symbolic {
            let length = if word == "not" { 1 } else { 2 };
            tokens.push(Token {
                kind: TokenKind::Name(word.to_owned()),
                column: token_column,
            });
            at += length;
            column += length;
            continue;
        }
        let mut kind = match c {
            '(' => Some(TokenKind::LParen),
            ')' => Some(TokenKind::RParen),
            '[' => Some(TokenKind::LBracket),
            ']' => Some(TokenKind::RBracket),
            '{' => Some(TokenKind::LBrace),
            '}' => Some(TokenKind::RBrace),
            '.' => Some(TokenKind::Dot),
            ',' => Some(TokenKind::Comma),
            '+' => Some(TokenKind::Plus),
            '-' => Some(TokenKind::Minus),
            '*' => Some(TokenKind::Star),
            '/' => Some(TokenKind::Slash),
            '%' => Some(TokenKind::Percent),
            '^' => Some(TokenKind::Caret),
            '=' => Some(TokenKind::Eq),
            '<' => Some(TokenKind::Lt),
            '>' => Some(TokenKind::Gt),
            _ => None,
        };
        if let Some(current) = kind.take() {
            at += 1;
            column += 1;
            let next = source[at..].chars().next();
            let paired = match (c, next) {
                ('=', Some('=')) => Some(TokenKind::Eq),
                ('<', Some('=')) => Some(TokenKind::Le),
                ('>', Some('=')) => Some(TokenKind::Ge),
                ('<', Some('>')) => Some(TokenKind::Ne),
                ('!', Some('=')) => Some(TokenKind::Ne),
                _ => None,
            };
            let kind = if let Some(pair) = paired {
                at += 1;
                column += 1;
                pair
            } else if c == '!' {
                return Err(Diagnostic {
                    span: Span {
                        line,
                        column: token_column,
                    },
                    message: "expected `!=`".into(),
                });
            } else {
                current
            };
            tokens.push(Token {
                kind,
                column: token_column,
            });
            continue;
        }
        if c == '!' && source.as_bytes().get(at + 1) == Some(&b'=') {
            tokens.push(Token {
                kind: TokenKind::Ne,
                column: token_column,
            });
            at += 2;
            column += 2;
            continue;
        }
        return Err(Diagnostic {
            span: Span {
                line,
                column: token_column,
            },
            message: format!("unsupported character `{c}`"),
        });
    }
    tokens.push(Token {
        kind: TokenKind::Eof,
        column,
    });
    Ok(tokens)
}

#[cfg(test)]
mod token_tests {
    use super::{TokenKind, expression_tokens};

    #[test]
    fn token_columns_count_unicode_scalars_and_strings_decode_escapes() {
        let tokens = expression_tokens("\"á🙂\\n\" + 1e2", 4).expect("expression should tokenize");

        assert_eq!(tokens[0].column, 1);
        assert_eq!(tokens[0].kind, TokenKind::String("á🙂\n".to_owned()));
        assert_eq!(tokens[1].column, 8);
        assert_eq!(tokens[1].kind, TokenKind::Plus);
        assert_eq!(tokens[2].column, 10);
        assert_eq!(tokens[2].kind, TokenKind::Number(100.0));
    }

    #[test]
    fn multiple_string_escapes_keep_the_segments_between_them() {
        let tokens =
            expression_tokens("\"before\\nmid\\tend\"", 1).expect("expression should tokenize");

        assert_eq!(
            tokens[0].kind,
            TokenKind::String("before\nmid\tend".to_owned())
        );
    }
}
