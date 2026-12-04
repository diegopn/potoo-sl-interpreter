fn trim_source_line(source: &str) -> &str {
    let bytes = source.as_bytes();
    let has_ascii_whitespace_at_edge = bytes
        .first()
        .is_some_and(|byte| byte.is_ascii_whitespace())
        || bytes.last().is_some_and(|byte| byte.is_ascii_whitespace());

    if has_ascii_whitespace_at_edge {
        source.trim_ascii().trim()
    } else {
        source.trim()
    }
}

fn leading_whitespace_count(source: &str) -> usize {
    let ascii_prefix = source
        .as_bytes()
        .iter()
        .take_while(|byte| byte.is_ascii_whitespace())
        .count();
    ascii_prefix
        + source[ascii_prefix..]
            .chars()
            .take_while(|character| character.is_whitespace())
            .count()
}

fn expression_tokens(source: &str, line: usize) -> Result<Vec<Token>, Diagnostic> {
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
        let tokens = expression_tokens("\"á🙂\\n\" + 1e2", 4)
            .expect("expression should tokenize");

        assert_eq!(tokens[0].column, 1);
        assert_eq!(tokens[0].kind, TokenKind::String("á🙂\n".to_owned()));
        assert_eq!(tokens[1].column, 8);
        assert_eq!(tokens[1].kind, TokenKind::Plus);
        assert_eq!(tokens[2].column, 10);
        assert_eq!(tokens[2].kind, TokenKind::Number(100.0));
    }

    #[test]
    fn multiple_string_escapes_keep_the_segments_between_them() {
        let tokens = expression_tokens("\"before\\nmid\\tend\"", 1)
            .expect("expression should tokenize");

        assert_eq!(
            tokens[0].kind,
            TokenKind::String("before\nmid\tend".to_owned())
        );
    }
}

struct ExprParser {
    tokens: Vec<Token>,
    at: usize,
    line: usize,
}

impl ExprParser {
    fn parse(source: &str, line: usize) -> Result<Expr, Diagnostic> {
        let mut parser = Self {
            tokens: expression_tokens(source, line)?,
            at: 0,
            line,
        };
        let expression = parser.expression(0)?;
        if parser.current().kind != TokenKind::Eof {
            return Err(parser.error("unexpected text after expression"));
        }
        Ok(expression)
    }

    fn expression(&mut self, min_precedence: u8) -> Result<Expr, Diagnostic> {
        let mut left = self.prefix()?;
        loop {
            if self.take(&TokenKind::Dot) {
                let token = self.current().clone();
                let TokenKind::Name(field) = token.kind else {
                    return Err(self.error("expected field name after dot"));
                };
                self.at += 1;
                left = Expr::Field(Box::new(left), field);
                continue;
            }
            if self.current().kind == TokenKind::LBracket {
                self.at += 1;
                let mut indices = Vec::new();
                loop {
                    indices.push(self.expression(0)?);
                    if self.take(&TokenKind::Comma) {
                        continue;
                    }
                    break;
                }
                self.expect(TokenKind::RBracket, "expected closing bracket")?;
                left = match left {
                    Expr::Variable(name) => Expr::Index(name, indices),
                    expression => Expr::NestedIndex(Box::new(expression), indices),
                };
                continue;
            }
            let Some((operator, precedence, right_assoc)) = self.operator() else {
                break;
            };
            if precedence < min_precedence {
                break;
            }
            self.at += 1;
            let right = self.expression(precedence + u8::from(!right_assoc))?;
            left = Expr::Binary(Box::new(left), operator, Box::new(right));
        }
        Ok(left)
    }

    fn prefix(&mut self) -> Result<Expr, Diagnostic> {
        let token = self.current().clone();
        match token.kind {
            TokenKind::Number(number) => {
                self.at += 1;
                Ok(Expr::Number(number))
            }
            TokenKind::String(text) => {
                self.at += 1;
                Ok(Expr::String(text))
            }
            TokenKind::Name(name) if is_word(&name, "true") || is_word(&name, "verdadero") => {
                self.at += 1;
                Ok(Expr::Boolean(true))
            }
            TokenKind::Name(name) if is_word(&name, "false") || is_word(&name, "falso") => {
                self.at += 1;
                Ok(Expr::Boolean(false))
            }
            TokenKind::Name(name) if name == "TRUE" || name == "SI" => {
                self.at += 1;
                Ok(Expr::Boolean(true))
            }
            TokenKind::Name(name) if name == "FALSE" || name == "NO" => {
                self.at += 1;
                Ok(Expr::Boolean(false))
            }
            TokenKind::Name(name) if is_word(&name, "not") || is_word(&name, "no") => {
                self.at += 1;
                Ok(Expr::Unary(Unary::Not, Box::new(self.expression(3)?)))
            }
            TokenKind::Name(name) => {
                if !valid_identifier(&name) {
                    return Err(Diagnostic {
                        span: Span {
                            line: self.line,
                            column: token.column,
                        },
                        message: format!("reserved word `{name}` cannot be used as a value"),
                    });
                }
                self.at += 1;
                if self.take(&TokenKind::LParen) {
                    let mut args = Vec::new();
                    if self.current().kind != TokenKind::RParen {
                        loop {
                            args.push(self.expression(0)?);
                            if self.take(&TokenKind::Comma) {
                                continue;
                            }
                            break;
                        }
                    }
                    self.expect(TokenKind::RParen, "expected `)`")?;
                    Ok(Expr::Call(name, args, self.line))
                } else {
                    Ok(Expr::Variable(name))
                }
            }
            TokenKind::Minus => {
                self.at += 1;
                Ok(Expr::Unary(Unary::Negate, Box::new(self.expression(6)?)))
            }
            TokenKind::Plus => {
                self.at += 1;
                Ok(Expr::Unary(Unary::Positive, Box::new(self.expression(6)?)))
            }
            TokenKind::LParen => {
                self.at += 1;
                let value = self.expression(0)?;
                self.expect(TokenKind::RParen, "expected closing parenthesis")?;
                Ok(value)
            }
            TokenKind::LBrace => {
                self.at += 1;
                let mut values = Vec::new();
                if self.current().kind != TokenKind::RBrace {
                    loop {
                        if self.take(&TokenKind::Ellipsis) {
                            values.push(None);
                            if self.current().kind != TokenKind::RBrace {
                                return Err(self.error("array fill marker must be the last item"));
                            }
                            break;
                        }
                        values.push(Some(self.expression(0)?));
                        if self.take(&TokenKind::Comma) {
                            continue;
                        }
                        break;
                    }
                }
                self.expect(TokenKind::RBrace, "expected closing brace")?;
                Ok(Expr::ArrayLiteral(values))
            }
            _ => Err(Diagnostic {
                span: Span {
                    line: self.line,
                    column: token.column,
                },
                message: "expected expression".into(),
            }),
        }
    }

    fn operator(&self) -> Option<(Op, u8, bool)> {
        use TokenKind as T;
        let result = match &self.current().kind {
            T::Name(word) if is_word(word, "or") || is_word(word, "o") => (Op::Or, 1, false),
            T::Name(word) if is_word(word, "and") || is_word(word, "y") => (Op::And, 2, false),
            T::Eq => (Op::Eq, 3, false),
            T::Ne => (Op::Ne, 3, false),
            T::Lt => (Op::Lt, 3, false),
            T::Le => (Op::Le, 3, false),
            T::Gt => (Op::Gt, 3, false),
            T::Ge => (Op::Ge, 3, false),
            T::Plus => (Op::Add, 4, false),
            T::Minus => (Op::Sub, 4, false),
            T::Star => (Op::Mul, 5, false),
            T::Slash => (Op::Div, 5, false),
            T::Percent => (Op::Mod, 5, false),
            T::Caret => (Op::Pow, 6, false),
            _ => return None,
        };
        Some(result)
    }

    fn current(&self) -> &Token {
        &self.tokens[self.at.min(self.tokens.len() - 1)]
    }

    fn take(&mut self, expected: &TokenKind) -> bool {
        if std::mem::discriminant(&self.current().kind) == std::mem::discriminant(expected) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, expected: TokenKind, message: &str) -> Result<(), Diagnostic> {
        if self.take(&expected) {
            Ok(())
        } else {
            Err(self.error(message))
        }
    }

    fn error(&self, message: &str) -> Diagnostic {
        Diagnostic {
            span: Span {
                line: self.line,
                column: self.current().column,
            },
            message: message.into(),
        }
    }
}

fn is_word(actual: &str, expected: &str) -> bool {
    actual == expected
}

struct Parser<'a> {
    lines: &'a [(usize, String)],
    at: usize,
    variables: HashMap<String, Value>,
    constants: HashSet<String>,
    initializers: Vec<(String, Expr, bool)>,
    array_shapes: HashMap<String, Vec<Option<usize>>>,
    array_defaults: HashMap<String, Value>,
    variable_types: HashMap<String, TypeSpec>,
    type_aliases: HashMap<String, TypeSpec>,
    routines: HashMap<String, Routine>,
    scope_variables: HashSet<String>,
    scope_constants: HashSet<String>,
}

pub fn parse(source: &str) -> Result<Program, Vec<Diagnostic>> {
    let mut lines = Vec::new();
    let mut line_columns = HashMap::new();
    for (index, raw) in source.lines().enumerate() {
        let code = strip_line_comment(raw);
        let column = leading_whitespace_count(code) + 1;
        let line = trim_source_line(code).to_owned();
        if !line.is_empty() {
            line_columns.insert(index + 1, column);
            lines.push((index + 1, line));
        }
    }
    let start = lines.iter().position(|(_, line)| is_word(line, "inicio"));
    let Some(start) = start else {
        return Err(vec![diagnostic(1, 1, "program is missing `inicio`")]);
    };
    let mut parser = Parser {
        lines: &lines,
        at: start + 1,
        variables: HashMap::from([
            ("TRUE".to_owned(), Value::Boolean(true)),
            ("FALSE".to_owned(), Value::Boolean(false)),
            ("SI".to_owned(), Value::Boolean(true)),
            ("NO".to_owned(), Value::Boolean(false)),
        ]),
        constants: HashSet::from([
            "TRUE".to_owned(),
            "FALSE".to_owned(),
            "SI".to_owned(),
            "NO".to_owned(),
        ]),
        initializers: Vec::new(),
        array_shapes: HashMap::new(),
        array_defaults: HashMap::new(),
        variable_types: HashMap::new(),
        type_aliases: HashMap::new(),
        routines: HashMap::new(),
        scope_variables: HashSet::new(),
        scope_constants: HashSet::from([
            "TRUE".to_owned(),
            "FALSE".to_owned(),
            "SI".to_owned(),
            "NO".to_owned(),
        ]),
    };
    let mut cursor = 0;
    let mut in_types = false;
    let mut in_constants = false;
    while cursor < start {
        let (line_number, line) = lines[cursor].clone();
        if line == "tipos" {
            in_types = true;
            in_constants = false;
            cursor += 1;
            continue;
        }
        if line == "const" {
            in_types = false;
            in_constants = true;
            cursor += 1;
            continue;
        }
        if line == "var" {
            in_types = false;
            in_constants = false;
            cursor += 1;
            continue;
        }
        if line.starts_with("programa ") {
            cursor += 1;
            continue;
        }
        if in_constants {
            parser
                .declare_constant(&line, line_number)
                .map_err(|error| vec![error])?;
            cursor += 1;
            continue;
        }
        let (declaration, initializer) = split_declaration_initializer(&line);
        let Some((names, type_text)) = declaration.split_once(':') else {
            if in_types {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "type declarations must use `name : type`",
                )]);
            }
            let Some(expression) = initializer else {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "unsupported declaration syntax",
                )]);
            };
            let name = declaration.trim();
            if !valid_identifier(name)
                || parser.variables.contains_key(name)
                || parser.type_aliases.contains_key(name)
            {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    format!("invalid or duplicate variable `{name}`"),
                )]);
            }
            let expression =
                ExprParser::parse(expression, line_number).map_err(|error| vec![error])?;
            parser.variables.insert(name.to_owned(), Value::Number(0.0));
            parser.scope_variables.insert(name.to_owned());
            parser
                .initializers
                .push((name.to_owned(), expression, true));
            cursor += 1;
            continue;
        };
        let mut next = cursor + 1;
        let type_spec = parse_type_spec(&lines, &mut next, type_text.trim(), &parser.type_aliases)
            .map_err(|error| vec![error])?;
        if in_types {
            if initializer.is_some() {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "type declarations cannot have initializers",
                )]);
            }
            for name in names.split(',').map(str::trim) {
                if !valid_identifier(name) {
                    return Err(vec![diagnostic(
                        line_number,
                        1,
                        format!("invalid type name '{name}'"),
                    )]);
                }
                let key = name.to_owned();
                if parser.type_aliases.insert(key, type_spec.clone()).is_some() {
                    return Err(vec![diagnostic(
                        line_number,
                        1,
                        format!("duplicate type definition '{name}'"),
                    )]);
                }
            }
        } else if let Err(error) = parser.declare(names.trim(), type_spec, line_number) {
            return Err(vec![error]);
        }
        if !in_types {
            if let Some(initializer) = initializer {
                let names: Vec<_> = names.split(',').map(str::trim).collect();
                if names.len() != 1 {
                    return Err(vec![diagnostic(
                        line_number,
                        1,
                        "an initialized declaration must name one variable",
                    )]);
                }
                let expression =
                    ExprParser::parse(initializer, line_number).map_err(|error| vec![error])?;
                parser
                    .initializers
                    .push((names[0].to_owned(), expression, false));
            }
        }
        cursor = next;
    }
    let body = parser.block("fin")?;
    if parser.at >= parser.lines.len() || !is_word(&parser.lines[parser.at].1, "fin") {
        let line = parser.lines.last().map_or(1, |(n, _)| *n);
        return Err(vec![diagnostic(line, 1, "program is missing `fin`")]);
    }
    parser.at += 1;
    while parser.at < parser.lines.len() {
        let (line, header) = parser.lines[parser.at].clone();
        if !header.starts_with("subrutina ") {
            return Err(vec![diagnostic(
                line,
                1,
                format!("unsupported declaration after main program: `{header}`"),
            )]);
        }
        let routine = parser.routine(line, &header).map_err(|error| vec![error])?;
        let key = routine.name.to_owned();
        if parser.routines.insert(key.clone(), routine).is_some() {
            return Err(vec![diagnostic(
                line,
                1,
                format!("subroutine `{key}` is declared twice"),
            )]);
        }
    }
    let program = Program {
        variables: parser.variables,
        constants: parser.constants,
        initializers: parser.initializers,
        body,
        routines: parser.routines,
        line_columns,
    };
    validate_constant_reference_arguments(&program)?;
    Ok(program)
}

fn strip_line_comment(line: &str) -> &str {
    if !line.contains("//") {
        return line;
    }

    let mut quote = None;
    let mut escaped = false;
    let mut chars = line.char_indices().peekable();
    while let Some((index, character)) = chars.next() {
        if let Some(delimiter) = quote {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == delimiter {
                quote = None;
            }
        } else if character == '"' || character == '\'' {
            quote = Some(character);
        } else if character == '/' && chars.peek().is_some_and(|(_, next)| *next == '/') {
            return &line[..index];
        }
    }
    line
}

impl Parser<'_> {
    fn declare_constant(&mut self, source: &str, line: usize) -> Result<(), Diagnostic> {
        let (name, value, type_spec) = parse_constant_declaration(
            source,
            line,
            &self.variables,
            &self.constants,
            &self.type_aliases,
        )?;
        self.variables.insert(name.clone(), value);
        self.variable_types.insert(name.clone(), type_spec);
        self.constants.insert(name.clone());
        self.scope_constants.insert(name);
        Ok(())
    }

    fn declare(&mut self, names: &str, type_spec: TypeSpec, line: usize) -> Result<(), Diagnostic> {
        let value = initial_value_from_spec(&type_spec);
        for name in names.split(',').map(str::trim) {
            if name.is_empty() || !valid_identifier(name) {
                return Err(diagnostic(line, 1, format!("invalid identifier `{name}`")));
            }
            if self
                .variables
                .insert(name.to_owned(), value.clone())
                .is_some()
            {
                return Err(diagnostic(
                    line,
                    1,
                    format!("duplicate declaration `{name}`"),
                ));
            }
            self.scope_variables.insert(name.to_owned());
            self.variable_types
                .insert(name.to_owned(), type_spec.clone());
            if let TypeSpec::Array(shape, element_type) = &type_spec {
                let element = initial_value_from_spec(element_type);
                self.array_shapes.insert(name.to_owned(), shape.clone());
                self.array_defaults.insert(name.to_owned(), element);
            }
        }
        Ok(())
    }

    fn routine(&mut self, line: usize, header: &str) -> Result<Routine, Diagnostic> {
        let rest = header["subrutina ".len()..].trim();
        let open = rest
            .find('(')
            .ok_or_else(|| diagnostic(line, 1, "subroutine parameters must use parentheses"))?;
        let close = rest[open + 1..]
            .find(')')
            .map(|n| n + open + 1)
            .ok_or_else(|| diagnostic(line, open + 1, "expected `)` in subroutine header"))?;
        let name = rest[..open].trim().to_owned();
        if !valid_identifier(&name) {
            return Err(diagnostic(line, 1, "invalid subroutine name"));
        }
        let suffix = rest[close + 1..].trim();
        let returns_type = if suffix.is_empty() {
            None
        } else {
            let Some(position) = suffix.find("retorna ") else {
                return Err(diagnostic(line, close + 1, "expected retorna tipo"));
            };
            let mut type_cursor = self.at + 1;
            Some(parse_type_spec(
                &self.lines,
                &mut type_cursor,
                suffix[position + "retorna ".len()..].trim(),
                &self.type_aliases,
            )?)
        };
        let mut parameters = Vec::new();
        let saved_scope = self.scope_variables.clone();
        let saved_constants = self.scope_constants.clone();
        let previous_shapes = self.array_shapes.clone();
        let previous_defaults = self.array_defaults.clone();
        let previous_variable_types = self.variable_types.clone();
        let previous_types = self.type_aliases.clone();
        let mut local_scope = saved_scope.clone();
        for param in split_parameter_list(&rest[open + 1..close]) {
            if param.trim().is_empty() {
                continue;
            }
            let Some((name_part, type_text)) = param.split_once(':') else {
                return Err(diagnostic(
                    line,
                    open + 1,
                    "expected `name : type` for parameter",
                ));
            };
            let mut name_part = name_part.trim();
            let by_reference = name_part.starts_with("ref ");
            if by_reference {
                name_part = name_part[4..].trim();
            }
            if !valid_identifier(name_part) {
                return Err(diagnostic(line, open + 1, "invalid parameter name"));
            }
            let mut type_cursor = self.at + 1;
            let type_spec = parse_type_spec(
                &self.lines,
                &mut type_cursor,
                type_text.trim(),
                &self.type_aliases,
            )?;
            let param_name = name_part.to_owned();
            if !local_scope.insert(param_name.clone()) {
                return Err(diagnostic(
                    line,
                    open + 1,
                    format!("duplicate parameter `{param_name}`"),
                ));
            }
            self.scope_variables.insert(param_name.clone());
            self.variable_types
                .insert(param_name.clone(), type_spec.clone());
            if let TypeSpec::Array(shape, element_type) = &type_spec {
                let default = initial_value_from_spec(element_type);
                self.array_shapes.insert(param_name.clone(), shape.clone());
                self.array_defaults.insert(param_name.clone(), default);
            }
            parameters.push(Parameter {
                name: param_name,
                by_reference,
                type_spec,
            });
        }
        self.at += 1;
        let mut locals = HashMap::new();
        let mut local_initializers = Vec::new();
        let mut in_local_types = false;
        let mut in_local_constants = false;
        let mut local_constants = HashSet::new();
        while self.at < self.lines.len() && !is_word(&self.lines[self.at].1, "inicio") {
            let (decl_line, declaration) = self.lines[self.at].clone();
            self.at += 1;
            if is_word(&declaration, "tipos") {
                in_local_types = true;
                in_local_constants = false;
                continue;
            }
            if is_word(&declaration, "const") {
                in_local_types = false;
                in_local_constants = true;
                continue;
            }
            if is_word(&declaration, "var") {
                in_local_types = false;
                in_local_constants = false;
                continue;
            }
            if in_local_constants {
                let mut values = self.variables.clone();
                values.extend(locals.clone());
                let mut available_constants = self.constants.clone();
                available_constants.extend(local_constants.iter().cloned());
                let (constant, value, type_spec) = parse_constant_declaration(
                    &declaration,
                    decl_line,
                    &values,
                    &available_constants,
                    &self.type_aliases,
                )?;
                if !local_scope.insert(constant.clone()) {
                    return Err(diagnostic(
                        decl_line,
                        1,
                        format!("duplicate local constant `{constant}`"),
                    ));
                }
                locals.insert(constant.clone(), value);
                self.scope_variables.insert(constant.clone());
                self.scope_constants.insert(constant.clone());
                self.variable_types.insert(constant.clone(), type_spec);
                local_constants.insert(constant);
                continue;
            }
            let (local_declaration, initializer) = split_declaration_initializer(&declaration);
            let Some((names, type_text)) = local_declaration.split_once(':') else {
                let Some(expression) = initializer else {
                    return Err(diagnostic(
                        decl_line,
                        1,
                        "unsupported subroutine declaration",
                    ));
                };
                let local = local_declaration.trim();
                if !valid_identifier(local) || !local_scope.insert(local.to_owned()) {
                    return Err(diagnostic(
                        decl_line,
                        1,
                        format!("invalid or duplicate local `{local}`"),
                    ));
                }
                let expression = ExprParser::parse(expression, decl_line)?;
                locals.insert(local.to_owned(), Value::Number(0.0));
                self.scope_variables.insert(local.to_owned());
                local_initializers.push((local.to_owned(), expression, true));
                continue;
            };
            if in_local_types && initializer.is_some() {
                return Err(diagnostic(
                    decl_line,
                    1,
                    "local type declarations cannot have initializers",
                ));
            }
            let type_spec = parse_type_spec(
                &self.lines,
                &mut self.at,
                type_text.trim(),
                &self.type_aliases,
            )?;
            if in_local_types {
                for alias in names.split(',').map(str::trim) {
                    if !valid_identifier(alias) {
                        return Err(diagnostic(decl_line, 1, "invalid local type name"));
                    }
                    let key = alias.to_owned();
                    if self.type_aliases.insert(key, type_spec.clone()).is_some() {
                        return Err(diagnostic(decl_line, 1, "duplicate local type definition"));
                    }
                }
                continue;
            }
            let value = initial_value_from_spec(&type_spec);
            let local_names: Vec<_> = names.split(',').map(str::trim).collect();
            if initializer.is_some() && local_names.len() != 1 {
                return Err(diagnostic(
                    decl_line,
                    1,
                    "an initialized declaration must name one variable",
                ));
            }
            for local in &local_names {
                if !valid_identifier(local) || !local_scope.insert((*local).to_owned()) {
                    return Err(diagnostic(
                        decl_line,
                        1,
                        format!("invalid or duplicate local `{local}`"),
                    ));
                }
                locals.insert((*local).to_owned(), value.clone());
                self.scope_variables.insert((*local).to_owned());
                self.variable_types
                    .insert((*local).to_owned(), type_spec.clone());
                if let TypeSpec::Array(shape, element_type) = &type_spec {
                    let default = initial_value_from_spec(element_type);
                    self.array_shapes.insert((*local).to_owned(), shape.clone());
                    self.array_defaults.insert((*local).to_owned(), default);
                }
            }
            if let Some(initializer) = initializer {
                let expression = ExprParser::parse(initializer, decl_line)?;
                local_initializers.push((local_names[0].to_owned(), expression, false));
            }
        }
        if self.at >= self.lines.len() {
            return Err(diagnostic(line, 1, "subroutine is missing `inicio`"));
        }
        self.at += 1;
        let body = self.block("fin").map_err(|errors| {
            errors
                .first()
                .cloned()
                .unwrap_or_else(|| diagnostic(line, 1, "invalid subroutine body"))
        })?;
        if self.at >= self.lines.len() || !is_word(&self.lines[self.at].1, "fin") {
            return Err(diagnostic(line, 1, "subroutine is missing `fin`"));
        }
        self.at += 1;
        self.scope_variables = saved_scope;
        self.scope_constants = saved_constants;
        self.array_shapes = previous_shapes;
        self.array_defaults = previous_defaults;
        self.variable_types = previous_variable_types;
        self.type_aliases = previous_types;
        Ok(Routine {
            name,
            parameters,
            locals,
            constants: local_constants,
            initializers: local_initializers,
            body,
            returns_type,
        })
    }

    fn block(&mut self, stop_word: &str) -> Result<Vec<Stmt>, Vec<Diagnostic>> {
        let mut statements = Vec::new();
        while self.at < self.lines.len() {
            let (line_number, line) = self.lines[self.at].clone();
            if is_word(&line, stop_word) {
                break;
            }
            if line == "}" {
                break;
            }
            self.at += 1;
            statements.push(self.statement(line_number, &line)?);
        }
        Ok(statements)
    }

    fn brace_block(&mut self, line: usize) -> Result<Vec<Stmt>, Vec<Diagnostic>> {
        let mut statements = Vec::new();
        while self.at < self.lines.len() {
            let (line_number, current) = self.lines[self.at].clone();
            self.at += 1;
            if current == "}" {
                return Ok(statements);
            }
            statements.push(self.statement(line_number, &current)?);
        }
        Err(vec![diagnostic(line, 1, "block is missing `}`")])
    }

    fn eval_block(&mut self, line: usize, header: &str) -> Result<Stmt, Vec<Diagnostic>> {
        if !header.contains('{') {
            if self.at >= self.lines.len() || self.lines[self.at].1 != "{" {
                return Err(vec![diagnostic(
                    line,
                    1,
                    "eval is missing an opening brace",
                )]);
            }
            self.at += 1;
        }
        let mut cases = Vec::new();
        let mut otherwise = Vec::new();
        let mut saw_otherwise = false;
        loop {
            if self.at >= self.lines.len() {
                return Err(vec![diagnostic(line, 1, "eval is missing a closing brace")]);
            }
            let (case_line, header) = self.lines[self.at].clone();
            if header == "}" {
                self.at += 1;
                break;
            }
            if header.starts_with("caso ") {
                if saw_otherwise {
                    return Err(vec![diagnostic(case_line, 1, "caso cannot follow sino")]);
                }
                let condition_text = header[5..].trim();
                let condition = strip_parentheses(condition_text);
                let condition =
                    ExprParser::parse(condition, case_line).map_err(|error| vec![error])?;
                self.at += 1;
                let body = self.eval_case_body()?;
                cases.push((condition, body));
                continue;
            }
            if header == "sino" {
                if saw_otherwise {
                    return Err(vec![diagnostic(
                        case_line,
                        1,
                        "eval has more than one sino",
                    )]);
                }
                saw_otherwise = true;
                self.at += 1;
                otherwise = self.eval_case_body()?;
                continue;
            }
            return Err(vec![diagnostic(
                case_line,
                1,
                "expected caso, sino, or a closing brace in eval",
            )]);
        }
        if cases.is_empty() {
            return Err(vec![diagnostic(line, 1, "eval requires at least one caso")]);
        }
        Ok(Stmt::Eval(cases, otherwise))
    }

    fn eval_case_body(&mut self) -> Result<Vec<Stmt>, Vec<Diagnostic>> {
        let mut statements = Vec::new();
        while self.at < self.lines.len() {
            let (line, source) = self.lines[self.at].clone();
            if source == "}" || source.starts_with("caso ") || source == "sino" {
                break;
            }
            self.at += 1;
            statements.push(self.statement(line, &source)?);
        }
        Ok(statements)
    }

    fn statement(&mut self, line_number: usize, source: &str) -> Result<Stmt, Vec<Diagnostic>> {
        let statement = self.statement_kind(line_number, source)?;
        Ok(Stmt::Located(line_number, Box::new(statement)))
    }

    fn statement_kind(
        &mut self,
        line_number: usize,
        source: &str,
    ) -> Result<Stmt, Vec<Diagnostic>> {
        if source == "eval" || source.starts_with("eval ") {
            return self.eval_block(line_number, source);
        }
        if source.starts_with("si ") {
            let Some(open) = source.find('{') else {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "`si` requires a braced block",
                )]);
            };
            let condition = strip_parentheses(source[3..open].trim());
            let condition = ExprParser::parse(condition, line_number).map_err(|e| vec![e])?;
            let yes = self.brace_block(line_number)?;
            let no = if self.at < self.lines.len()
                && (self.lines[self.at].1 == "sino" || self.lines[self.at].1.starts_with("sino "))
            {
                let (else_line, else_header) = self.lines[self.at].clone();
                self.at += 1;
                if !else_header.contains('{') {
                    return Err(vec![diagnostic(
                        else_line,
                        1,
                        "`sino` requires a braced block",
                    )]);
                }
                self.brace_block(else_line)?
            } else {
                Vec::new()
            };
            return Ok(Stmt::If(condition, yes, no));
        }
        if source.starts_with("mientras ") {
            let Some(open) = source.find('{') else {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "`mientras` requires a braced block",
                )]);
            };
            let condition = strip_parentheses(source[9..open].trim());
            let condition = ExprParser::parse(condition, line_number).map_err(|e| vec![e])?;
            return Ok(Stmt::While(condition, self.brace_block(line_number)?));
        }
        if source.starts_with("desde ") {
            let Some(open) = source.find('{') else {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "`desde` requires a braced block",
                )]);
            };
            let header = source[6..open].trim();
            let Some((name, range)) = header.split_once('=') else {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "expected `name=start` in `desde`",
                )]);
            };
            let Some(until) = range.find(" hasta ") else {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "expected `hasta` in `desde`",
                )]);
            };
            let start =
                ExprParser::parse(range[..until].trim(), line_number).map_err(|e| vec![e])?;
            let rest = &range[until + 7..];
            let (end_source, step_source) = if let Some(step) = rest.find(" paso ") {
                (&rest[..step], &rest[step + 6..])
            } else {
                (rest, "1")
            };
            let end = ExprParser::parse(end_source.trim(), line_number).map_err(|e| vec![e])?;
            let step = ExprParser::parse(step_source.trim(), line_number).map_err(|e| vec![e])?;
            let name = name.trim();
            if !self.scope_variables.contains(name) {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    format!("undeclared loop variable `{name}`"),
                )]);
            }
            if self.scope_constants.contains(name) {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    format!("constant `{name}` cannot be modified"),
                )]);
            }
            return Ok(Stmt::For(
                name.to_owned(),
                start,
                end,
                step,
                self.brace_block(line_number)?,
            ));
        }
        if is_word(source, "repetir") {
            let mut body = Vec::new();
            while self.at < self.lines.len() {
                let (n, current) = self.lines[self.at].clone();
                if current.starts_with("hasta ") {
                    self.at += 1;
                    let condition = strip_parentheses(current[5..].trim());
                    let condition = ExprParser::parse(condition, n).map_err(|e| vec![e])?;
                    return Ok(Stmt::Repeat(body, condition));
                }
                self.at += 1;
                body.push(self.statement(n, &current)?);
            }
            return Err(vec![diagnostic(
                line_number,
                1,
                "`repetir` is missing `hasta`",
            )]);
        }
        if source.starts_with("leer(") || source.starts_with("leer (") {
            let args = call_arguments(source, line_number)?;
            let targets = args
                .iter()
                .map(|s| parse_target(s, line_number))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| vec![error])?;
            for target in &targets {
                self.reject_constant_target(target, line_number)?;
            }
            return Ok(Stmt::Read(targets));
        }
        if source.starts_with("imprimir(") || source.starts_with("imprimir (") {
            let args = call_arguments(source, line_number)?;
            let expressions = args
                .iter()
                .map(|s| ExprParser::parse(s, line_number))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| vec![error])?;
            return Ok(Stmt::Print(expressions));
        }
        if source.starts_with("dim(") || source.starts_with("dim (") {
            let args = call_arguments(source, line_number)?;
            if args.len() < 2 {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "`dim` needs an array and at least one dimension",
                )]);
            }
            let target = parse_target(args[0].trim(), line_number).map_err(|error| vec![error])?;
            self.reject_constant_target(&target, line_number)?;
            let type_spec = type_of_target(&target, &self.variable_types).ok_or_else(|| {
                vec![diagnostic(
                    line_number,
                    1,
                    "DIM target is not a declared value",
                )]
            })?;
            let TypeSpec::Array(shape, element_type) = type_spec else {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "DIM target must be an array",
                )]);
            };
            if !shape.iter().any(Option::is_none) {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "DIM target must have at least one open dimension",
                )]);
            }
            let dimensions = args[1..]
                .iter()
                .map(|s| ExprParser::parse(s, line_number))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| vec![error])?;
            let default = initial_value_from_spec(&element_type);
            return Ok(Stmt::Dim(target, default, shape, dimensions));
        }
        if source == "retorna" || source.starts_with("retorna ") || source.starts_with("retorna(") {
            let expression = source["retorna".len()..].trim();
            return Ok(Stmt::Return(if expression.is_empty() {
                None
            } else {
                Some(ExprParser::parse(expression, line_number).map_err(|e| vec![e])?)
            }));
        }
        if let Some(open) = source.find('(') {
            if source.trim_end().ends_with(')') && valid_identifier(source[..open].trim()) {
                let name = source[..open].trim().to_owned();
                let args = call_arguments(source, line_number)?
                    .iter()
                    .map(|s| ExprParser::parse(s, line_number))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|error| vec![error])?;
                return Ok(Stmt::Call(name, args, line_number));
            }
        }
        if let Some(position) = assignment_position(source) {
            let target =
                parse_target(source[..position].trim(), line_number).map_err(|e| vec![e])?;
            self.reject_constant_target(&target, line_number)?;
            let expression = ExprParser::parse(source[position + 1..].trim(), line_number)
                .map_err(|e| vec![e])?;
            return Ok(Stmt::Assign(target, expression));
        }
        Err(vec![diagnostic(
            line_number,
            1,
            format!("unsupported SL statement `{source}`"),
        )])
    }

    fn reject_constant_target(
        &self,
        target: &Target,
        line_number: usize,
    ) -> Result<(), Vec<Diagnostic>> {
        if let Some(name) = target_root_name(target)
            && self.scope_constants.contains(name)
        {
            return Err(vec![diagnostic(
                line_number,
                1,
                format!("constant `{name}` cannot be modified"),
            )]);
        }
        Ok(())
    }
}

fn parse_type_spec(
    lines: &[(usize, String)],
    cursor: &mut usize,
    source: &str,
    aliases: &HashMap<String, TypeSpec>,
) -> Result<TypeSpec, Diagnostic> {
    let text = source.trim();
    if text == "numerico" || text == "numeric" {
        return Ok(TypeSpec::Number);
    }
    if text == "cadena" || text == "string" {
        return Ok(TypeSpec::String);
    }
    if text == "logico" || text == "booleano" || text == "boolean" {
        return Ok(TypeSpec::Boolean);
    }
    if text.starts_with("vector ") || text.starts_with("matriz ") {
        let rest = &text[7..];
        let type_line = lines.get(cursor.saturating_sub(1)).map_or(1, |line| line.0);
        let open = rest
            .find('[')
            .ok_or_else(|| diagnostic(type_line, 1, "array type needs dimensions"))?;
        let close = rest[open + 1..]
            .find(']')
            .map(|index| index + open + 1)
            .ok_or_else(|| diagnostic(type_line, 1, "array type is missing a closing bracket"))?;
        let shape = parse_shape(&rest[open + 1..close])
            .ok_or_else(|| diagnostic(type_line, 1, "invalid array dimensions"))?;
        if text.starts_with("vector ") && shape.len() != 1 {
            return Err(diagnostic(
                type_line,
                1,
                "a vector has exactly one dimension",
            ));
        }
        let element = parse_type_spec(lines, cursor, rest[close + 1..].trim(), aliases)?;
        return Ok(TypeSpec::Array(shape, Box::new(element)));
    }
    if text == "registro" || text.starts_with("registro ") {
        if !text.contains('{') {
            let Some((line, opening)) = lines.get(*cursor) else {
                return Err(diagnostic(1, 1, "record type is missing an opening brace"));
            };
            if opening != "{" {
                return Err(diagnostic(
                    *line,
                    1,
                    "record type is missing an opening brace",
                ));
            }
            *cursor += 1;
        }
        let mut fields = Vec::new();
        let mut names = HashSet::new();
        loop {
            let Some((line, declaration)) = lines.get(*cursor) else {
                return Err(diagnostic(1, 1, "record type is missing a closing brace"));
            };
            if declaration == "}" {
                *cursor += 1;
                break;
            }
            let Some((field_names, field_type)) = declaration.split_once(':') else {
                return Err(diagnostic(
                    *line,
                    1,
                    "expected field name and type in record",
                ));
            };
            let field_names: Vec<_> = field_names.split(',').map(str::trim).collect();
            let field_line = *line;
            *cursor += 1;
            let field_spec = parse_type_spec(lines, cursor, field_type.trim(), aliases)?;
            for name in field_names {
                if !valid_identifier(name) {
                    return Err(diagnostic(
                        field_line,
                        1,
                        format!("invalid record field '{name}'"),
                    ));
                }
                if !names.insert(name.to_owned()) {
                    return Err(diagnostic(
                        field_line,
                        1,
                        format!("duplicate record field '{name}'"),
                    ));
                }
                fields.push((name.to_owned(), field_spec.clone()));
            }
        }
        if fields.is_empty() {
            return Err(diagnostic(
                lines.get(cursor.saturating_sub(1)).map_or(1, |line| line.0),
                1,
                "a record must contain at least one field",
            ));
        }
        return Ok(TypeSpec::Record(fields));
    }
    aliases.get(text).cloned().ok_or_else(|| {
        let line = lines.get(cursor.saturating_sub(1)).map_or(1, |item| item.0);
        diagnostic(line, 1, format!("unknown or unsupported SL type '{text}'"))
    })
}

fn initial_value_from_spec(type_spec: &TypeSpec) -> Value {
    match type_spec {
        TypeSpec::Number => Value::Number(0.0),
        TypeSpec::String => Value::String(String::new()),
        TypeSpec::Boolean => Value::Boolean(false),
        TypeSpec::Array(shape, element) => build_array(shape, &initial_value_from_spec(element)),
        TypeSpec::Record(fields) => Value::Record(
            fields
                .iter()
                .map(|(name, field_type)| (name.clone(), initial_value_from_spec(field_type)))
                .collect(),
        ),
    }
}

fn parse_constant_declaration(
    source: &str,
    line: usize,
    values: &HashMap<String, Value>,
    constants: &HashSet<String>,
    aliases: &HashMap<String, TypeSpec>,
) -> Result<(String, Value, TypeSpec), Diagnostic> {
    let Some((name, expression_source)) = source.split_once('=') else {
        return Err(diagnostic(
            line,
            1,
            "a constant declaration must use `name = value`",
        ));
    };
    let name = name.trim();
    if !valid_identifier(name) || values.contains_key(name) || aliases.contains_key(name) {
        return Err(diagnostic(
            line,
            1,
            format!("invalid or duplicate constant `{name}`"),
        ));
    }
    let expression = ExprParser::parse(expression_source.trim(), line)?;
    let value = evaluate_constant(&expression, values, constants)
        .map_err(|message| diagnostic(line, 1, message))?;
    let type_spec = match &value {
        Value::Number(_) => TypeSpec::Number,
        Value::String(_) => TypeSpec::String,
        Value::Boolean(_) => TypeSpec::Boolean,
        _ => {
            return Err(diagnostic(
                line,
                1,
                "SL constants must have a scalar literal value",
            ));
        }
    };
    Ok((name.to_owned(), value, type_spec))
}

fn split_declaration_initializer(source: &str) -> (&str, Option<&str>) {
    let mut quote = None;
    let mut escaped = false;
    let mut nesting = 0usize;
    for (index, character) in source.char_indices() {
        if let Some(delimiter) = quote {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == delimiter {
                quote = None;
            }
            continue;
        }
        match character {
            '"' | '\'' => quote = Some(character),
            '[' | '{' | '(' => nesting += 1,
            ']' | '}' | ')' => nesting = nesting.saturating_sub(1),
            '=' if nesting == 0 => {
                return (source[..index].trim(), Some(source[index + 1..].trim()));
            }
            _ => {}
        }
    }
    (source.trim(), None)
}

fn evaluate_constant(
    expression: &Expr,
    values: &HashMap<String, Value>,
    constants: &HashSet<String>,
) -> Result<Value, String> {
    match expression {
        Expr::Number(value) => Ok(Value::Number(*value)),
        Expr::String(value) => Ok(Value::String(value.clone())),
        Expr::Boolean(value) => Ok(Value::Boolean(*value)),
        Expr::Variable(name) if constants.contains(name) => values
            .get(name)
            .cloned()
            .ok_or_else(|| format!("constant `{name}` has no value")),
        Expr::Variable(name) => Err(format!(
            "constant expression cannot read non-constant `{name}`"
        )),
        Expr::Unary(operator, inner) => {
            let value = evaluate_constant(inner, values, constants)?;
            match operator {
                Unary::Negate => number(value)
                    .map(|number| Value::Number(-number))
                    .map_err(|error| error.message),
                Unary::Positive => number(value)
                    .map(Value::Number)
                    .map_err(|error| error.message),
                Unary::Not => boolean(value)
                    .map(|value| Value::Boolean(!value))
                    .map_err(|error| error.message),
            }
        }
        Expr::Binary(left, operator, right) => {
            let left = evaluate_constant(left, values, constants)?;
            if matches!(operator, Op::And)
                && !boolean(left.clone()).map_err(|error| error.message)?
            {
                return Ok(Value::Boolean(false));
            }
            if matches!(operator, Op::Or) && boolean(left.clone()).map_err(|error| error.message)? {
                return Ok(Value::Boolean(true));
            }
            let right = evaluate_constant(right, values, constants)?;
            binary(left, *operator, right).map_err(|error| error.message)
        }
        Expr::Index(..)
        | Expr::Field(..)
        | Expr::NestedIndex(..)
        | Expr::ArrayLiteral(..)
        | Expr::Call(..) => Err("constant expression must be a scalar constant expression".into()),
    }
}

fn parse_shape(source: &str) -> Option<Vec<Option<usize>>> {
    let shape: Vec<Option<usize>> = source
        .split(',')
        .map(|part| {
            let value = part.trim();
            if value == "*" {
                Some(None)
            } else {
                value.parse().ok().map(Some)
            }
        })
        .collect::<Option<Vec<_>>>()?;
    if shape.is_empty() || shape.iter().any(|n| *n == Some(0)) {
        None
    } else {
        Some(shape)
    }
}

fn build_array(dims: &[Option<usize>], base: &Value) -> Value {
    let Some(size) = dims[0] else {
        return Value::Array(Vec::new());
    };
    if dims.len() == 1 {
        Value::Array(vec![base.clone(); size])
    } else {
        Value::Array((0..size).map(|_| build_array(&dims[1..], base)).collect())
    }
}

fn valid_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(is_identifier_start)
        && name.chars().count() <= 32
        && chars.all(is_identifier_continue)
        && !is_reserved_word(name)
}

fn is_identifier_start(character: char) -> bool {
    character.is_ascii_alphabetic() || character == '_' || character == 'ñ' || character == 'Ñ'
}

fn is_identifier_continue(character: char) -> bool {
    is_identifier_start(character) || character.is_ascii_digit()
}

fn is_reserved_word(name: &str) -> bool {
    matches!(
        name,
        "and"
            | "archivo"
            | "caso"
            | "const"
            | "constantes"
            | "desde"
            | "eval"
            | "falso"
            | "false"
            | "fin"
            | "hasta"
            | "inicio"
            | "lib"
            | "libext"
            | "matriz"
            | "mientras"
            | "not"
            | "no"
            | "or"
            | "o"
            | "paso"
            | "subrutina"
            | "programa"
            | "ref"
            | "registro"
            | "repetir"
            | "retorna"
            | "si"
            | "sino"
            | "TRUE"
            | "FALSE"
            | "SI"
            | "NO"
            | "tipos"
            | "true"
            | "var"
            | "variables"
            | "verdadero"
            | "vector"
            | "y"
    )
}

fn call_arguments(source: &str, line: usize) -> Result<Vec<String>, Vec<Diagnostic>> {
    let open = source
        .find('(')
        .ok_or_else(|| vec![diagnostic(line, 1, "expected `(`")])?;
    if !source.trim_end().ends_with(')') {
        return Err(vec![diagnostic(line, source.len(), "expected `)`")]);
    }
    let body = &source[open + 1..source.trim_end().len() - 1];
    Ok(split_top_level(body, ',')
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>())
}

fn split_top_level(source: &str, delimiter: char) -> Vec<&str> {
    let mut result = Vec::new();
    let (mut start, mut depth, mut quote) = (0, 0_i32, false);
    for (i, c) in source.char_indices() {
        if c == '"' {
            quote = !quote;
        } else if !quote {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ if c == delimiter && depth == 0 => {
                    result.push(&source[start..i]);
                    start = i + c.len_utf8();
                }
                _ => {}
            }
        }
    }
    result.push(&source[start..]);
    result
}

fn split_parameter_list(source: &str) -> Vec<String> {
    let mut result = Vec::new();
    let (mut start, mut depth, mut quote) = (0, 0_i32, false);
    for (index, character) in source.char_indices() {
        if character == '"' || character == '\'' {
            quote = !quote;
        } else if !quote {
            match character {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                ',' | ';' if depth == 0 => {
                    result.push(source[start..index].trim().to_owned());
                    start = index + character.len_utf8();
                }
                _ => {}
            }
        }
    }
    result.push(source[start..].trim().to_owned());
    result
}

fn assignment_position(source: &str) -> Option<usize> {
    let (mut depth, mut quote) = (0_i32, false);
    for (i, c) in source.char_indices() {
        if c == '"' {
            quote = !quote;
        } else if !quote {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                '=' if depth == 0 => {
                    if source.as_bytes().get(i + 1) == Some(&b'=')
                        || i > 0 && matches!(source.as_bytes()[i - 1], b'<' | b'>' | b'=')
                    {
                        continue;
                    }
                    return Some(i);
                }
                _ => {}
            }
        }
    }
    None
}

fn parse_target(source: &str, line: usize) -> Result<Target, Diagnostic> {
    let expression = ExprParser::parse(source, line)?;
    target_from_expression(&expression)
        .ok_or_else(|| diagnostic(line, 1, "invalid assignment target"))
}

fn strip_parentheses(source: &str) -> &str {
    let text = source.trim();
    if !text.starts_with('(') || !text.ends_with(')') {
        return text;
    }
    let mut depth = 0_i32;
    let mut quote = false;
    for (i, byte) in text.bytes().enumerate() {
        if byte == b'"' {
            quote = !quote;
        } else if !quote {
            match byte {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 && i + 1 != text.len() {
                        return text;
                    }
                }
                _ => {}
            }
        }
    }
    if depth == 0 {
        &text[1..text.len() - 1]
    } else {
        text
    }
}

fn diagnostic(line: usize, column: usize, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        span: Span { line, column },
        message: message.into(),
    }
}
