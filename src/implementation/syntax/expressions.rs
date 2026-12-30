use super::declarations::valid_identifier;
use super::lexer::expression_tokens;
use super::*;

pub(super) struct ExprParser {
    tokens: Vec<Token>,
    at: usize,
    line: usize,
    depth: usize,
    operators: usize,
}

impl ExprParser {
    pub(super) fn parse(source: &str, line: usize) -> Result<Expr, Diagnostic> {
        let mut parser = Self {
            tokens: expression_tokens(source, line)?,
            at: 0,
            line,
            depth: 0,
            operators: 0,
        };
        let expression = parser.expression(0)?;
        if parser.current().kind != TokenKind::Eof {
            return Err(parser.error("unexpected text after expression"));
        }
        Ok(expression)
    }

    fn expression(&mut self, min_precedence: u8) -> Result<Expr, Diagnostic> {
        if self.depth >= 32 {
            return Err(self.error("expression nesting limit exceeded"));
        }
        self.depth += 1;
        let result = self.expression_inner(min_precedence);
        self.depth -= 1;
        result
    }
    fn expression_inner(&mut self, min_precedence: u8) -> Result<Expr, Diagnostic> {
        let mut left = self.prefix()?;
        loop {
            if self.current().kind == TokenKind::Dot || self.current().kind == TokenKind::LBracket {
                self.operators += 1;
                if self.operators > 128 {
                    return Err(self.error("expression size limit exceeded"));
                }
            }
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
            if self.current().kind == TokenKind::Assign {
                return Err(self.error("use `==` for equality in SL; `=` is for assignment"));
            }
            if let TokenKind::Name(word) = &self.current().kind {
                let replacement = match word.as_str() {
                    "y" => Some("and"),
                    "o" => Some("or"),
                    _ => None,
                };
                if let Some(replacement) = replacement {
                    return Err(self.error(&format!(
                        "use `{replacement}` instead of `{word}` for logical operations in SL"
                    )));
                }
            }
            let Some((operator, precedence, right_assoc)) = self.operator() else {
                break;
            };
            if precedence < min_precedence {
                break;
            }
            self.operators += 1;
            if self.operators > 128 {
                return Err(self.error("expression size limit exceeded"));
            }
            self.at += 1;
            if matches!(self.current().kind, TokenKind::Plus | TokenKind::Minus) {
                return Err(self.error(
                    "parenthesize a signed operand after a binary operator, for example 3 + (-2)",
                ));
            }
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
            TokenKind::Name(name) if name == "TRUE" || name == "SI" => {
                self.at += 1;
                Ok(Expr::Boolean(true))
            }
            TokenKind::Name(name) if name == "FALSE" || name == "NO" => {
                self.at += 1;
                Ok(Expr::Boolean(false))
            }
            TokenKind::Name(name)
                if name == "no"
                    && self
                        .tokens
                        .get(self.at + 1)
                        .is_some_and(|next| match &next.kind {
                            TokenKind::Name(word) => {
                                !matches!(word.as_str(), "and" | "or" | "y" | "o")
                            }
                            TokenKind::Number(_) | TokenKind::String(_) => true,
                            _ => false,
                        }) =>
            {
                Err(self.error("use `not` for logical negation in SL; `no` is an identifier"))
            }
            TokenKind::Name(name) if is_word(&name, "not") => {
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
            T::Name(word) if is_word(word, "or") => (Op::Or, 1, false),
            T::Name(word) if is_word(word, "and") => (Op::And, 2, false),
            T::ShortAnd => (Op::ShortAnd, 2, false),
            T::ShortOr => (Op::ShortOr, 1, false),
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
            T::Caret => (Op::Pow, 6, true),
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

pub(super) fn is_word(actual: &str, expected: &str) -> bool {
    actual == expected
}
