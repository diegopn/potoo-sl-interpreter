use super::declarations::*;
use super::expressions::is_word;
use super::*;

impl Parser<'_> {
    pub(super) fn block(&mut self, stop_word: &str) -> Result<Vec<Stmt>, Vec<Diagnostic>> {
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

    pub(super) fn brace_block(&mut self, line: usize) -> Result<Vec<Stmt>, Vec<Diagnostic>> {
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

    pub(super) fn eval_block(
        &mut self,
        line: usize,
        header: &str,
    ) -> Result<Stmt, Vec<Diagnostic>> {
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
                let condition = self
                    .expression_at(condition, case_line, &header)
                    .map_err(|error| vec![error])?;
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

    pub(super) fn eval_case_body(&mut self) -> Result<Vec<Stmt>, Vec<Diagnostic>> {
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

    fn if_branches(&mut self, line: usize, condition: Expr) -> Result<Stmt, Vec<Diagnostic>> {
        let mut yes = Vec::new();
        loop {
            let Some((branch_line, source)) = self.lines.get(self.at).cloned() else {
                return Err(vec![diagnostic(line, 1, "block is missing `}`")]);
            };
            self.at += 1;
            if source == "}" {
                let mut no = Vec::new();
                if self
                    .lines
                    .get(self.at)
                    .is_some_and(|(_, text)| text == "sino" || text == "sino {")
                {
                    let (else_line, header) = self.lines[self.at].clone();
                    self.at += 1;
                    if header == "sino" {
                        if self.lines.get(self.at).is_none_or(|(_, text)| text != "{") {
                            return Err(vec![diagnostic(else_line, 1, "expected a braced block")]);
                        }
                        self.at += 1;
                    }
                    no = self.brace_block(else_line)?;
                }
                return Ok(Stmt::If(condition, yes, no));
            }
            if source == "sino" {
                let no = self.brace_block(branch_line)?;
                return Ok(Stmt::If(condition, yes, no));
            }
            if let Some(next) = source.strip_prefix("sino si ") {
                let next = self
                    .expression_at(strip_parentheses(next.trim()), branch_line, &source)
                    .map_err(|error| vec![error])?;
                if self.depth >= 32 {
                    return Err(vec![diagnostic(
                        branch_line,
                        1,
                        "statement nesting limit exceeded",
                    )]);
                }
                self.depth += 1;
                let nested = self.if_branches(branch_line, next);
                self.depth -= 1;
                let nested = nested?;
                return Ok(Stmt::If(
                    condition,
                    yes,
                    vec![Stmt::Located(
                        Span {
                            line: branch_line,
                            column: self
                                .source_columns
                                .get(&(branch_line, source.clone()))
                                .copied()
                                .unwrap_or(1),
                        },
                        Box::new(nested),
                    )],
                ));
            }
            yes.push(self.statement(branch_line, &source)?);
        }
    }

    pub(super) fn statement(
        &mut self,
        line_number: usize,
        source: &str,
    ) -> Result<Stmt, Vec<Diagnostic>> {
        if self.depth >= 32 {
            return Err(vec![diagnostic(
                line_number,
                1,
                "statement nesting limit exceeded",
            )]);
        }
        self.depth += 1;
        let result = self.statement_kind(line_number, source);
        self.depth -= 1;
        let column = self
            .source_columns
            .get(&(line_number, source.to_owned()))
            .copied()
            .unwrap_or(1);
        Ok(Stmt::Located(
            Span {
                line: line_number,
                column,
            },
            Box::new(result?),
        ))
    }

    pub(super) fn statement_kind(
        &mut self,
        line_number: usize,
        source: &str,
    ) -> Result<Stmt, Vec<Diagnostic>> {
        if source == "eval" || source.starts_with("eval ") {
            return self.eval_block(line_number, source);
        }
        if source.starts_with("si ") {
            let open = if let Some(open) = source.find('{') {
                open
            } else {
                if self.lines.get(self.at).is_none_or(|(_, line)| line != "{") {
                    return Err(vec![diagnostic(line_number, 1, "expected a braced block")]);
                }
                self.at += 1;
                source.len()
            };
            let condition = strip_parentheses(source[3..open].trim());
            let condition = self
                .expression_at(condition, line_number, source)
                .map_err(|e| vec![e])?;
            return self.if_branches(line_number, condition);
        }
        if source.starts_with("mientras ") {
            let open = if let Some(open) = source.find('{') {
                open
            } else {
                if self.lines.get(self.at).is_none_or(|(_, line)| line != "{") {
                    return Err(vec![diagnostic(line_number, 1, "expected a braced block")]);
                }
                self.at += 1;
                source.len()
            };
            let condition = strip_parentheses(source[9..open].trim());
            let condition = self
                .expression_at(condition, line_number, source)
                .map_err(|e| vec![e])?;
            return Ok(Stmt::While(condition, self.brace_block(line_number)?));
        }
        if source.starts_with("desde ") {
            let open = if let Some(open) = source.find('{') {
                open
            } else {
                if self.lines.get(self.at).is_none_or(|(_, line)| line != "{") {
                    return Err(vec![diagnostic(line_number, 1, "expected a braced block")]);
                }
                self.at += 1;
                source.len()
            };
            let header = source[6..open].trim();
            let Some(position) = assignment_position(header) else {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "expected `target=start` in `desde`",
                )]);
            };
            let target = self
                .target_at(header[..position].trim(), line_number, source)
                .map_err(|error| vec![error])?;
            self.reject_constant_target(&target, line_number)?;
            if !matches!(
                type_of_target(&target, &self.variable_types),
                Some(TypeSpec::Number)
            ) {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "the `desde` control must be a declared numeric target",
                )]);
            }
            let range = &header[position + 1..];
            let Some(until) = range.find(" hasta ") else {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "expected `hasta` in `desde`",
                )]);
            };
            let start = self
                .expression_at(range[..until].trim(), line_number, source)
                .map_err(|e| vec![e])?;
            let rest = &range[until + 7..];
            let (end_source, step_source) = if let Some(step) = rest.find(" paso ") {
                (&rest[..step], &rest[step + 6..])
            } else {
                (rest, "1")
            };
            let end = self
                .expression_at(end_source.trim(), line_number, source)
                .map_err(|e| vec![e])?;
            let step = self
                .expression_at(step_source.trim(), line_number, source)
                .map_err(|e| vec![e])?;
            return Ok(Stmt::For(
                target,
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
                    let condition = self
                        .expression_at(condition, n, &current)
                        .map_err(|e| vec![e])?;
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
            let args = self.arguments_at(source, line_number)?;
            let targets = args
                .iter()
                .map(|s| self.target_at(s, line_number, source))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| vec![error])?;
            for target in &targets {
                self.reject_constant_target(target, line_number)?;
            }
            return Ok(Stmt::Read(targets));
        }
        if source.starts_with("imprimir(") || source.starts_with("imprimir (") {
            let args = self.arguments_at(source, line_number)?;
            let expressions = args
                .iter()
                .map(|s| self.expression_at(s, line_number, source))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| vec![error])?;
            return Ok(Stmt::Print(expressions));
        }
        if source.starts_with("dim(") || source.starts_with("dim (") {
            let args = self.arguments_at(source, line_number)?;
            if args.len() < 2 {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "`dim` needs an array and at least one dimension",
                )]);
            }
            let target = self
                .target_at(args[0].trim(), line_number, source)
                .map_err(|error| vec![error])?;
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
                .map(|s| self.expression_at(s, line_number, source))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| vec![error])?;
            let default =
                initial_value_from_spec(&element_type, line_number).map_err(|error| vec![error])?;
            return Ok(Stmt::Dim(target, default, shape, dimensions));
        }
        if source == "salir" {
            return Ok(Stmt::ExitLoop);
        }
        if source == "retorna" || source.starts_with("retorna ") || source.starts_with("retorna(") {
            let expression = source["retorna".len()..].trim();
            return Ok(Stmt::Return(if expression.is_empty() {
                None
            } else {
                Some(
                    self.expression_at(expression, line_number, source)
                        .map_err(|e| vec![e])?,
                )
            }));
        }
        if let Some(open) = source.find('(') {
            if source.trim_end().ends_with(')') && valid_identifier(source[..open].trim()) {
                let name = source[..open].trim().to_owned();
                let args = self
                    .arguments_at(source, line_number)?
                    .iter()
                    .map(|s| self.expression_at(s, line_number, source))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|error| vec![error])?;
                return Ok(Stmt::Call(name, args, line_number));
            }
        }
        if let Some(position) = assignment_position(source) {
            let target = self
                .target_at(source[..position].trim(), line_number, source)
                .map_err(|e| vec![e])?;
            self.reject_constant_target(&target, line_number)?;
            let expression = self
                .expression_at(source[position + 1..].trim(), line_number, source)
                .map_err(|e| vec![e])?;
            return Ok(Stmt::Assign(target, expression));
        }
        Err(vec![diagnostic(
            line_number,
            1,
            format!("unsupported SL statement `{source}`"),
        )])
    }

    pub(super) fn reject_constant_target(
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
