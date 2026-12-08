use super::*;

struct RoutineBody {
    locals: HashMap<String, Value>,
    constants: HashSet<String>,
    initializers: Vec<(String, Expr, bool)>,
    body: Vec<Stmt>,
}

impl Parser<'_> {
    pub(super) fn parse_routine(
        &mut self,
        line: usize,
        header: &str,
    ) -> Result<Routine, Diagnostic> {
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
        let saved_scope = self.scope_variables.clone();
        let saved_constants = self.scope_constants.clone();
        let previous_shapes = self.array_shapes.clone();
        let previous_defaults = self.array_defaults.clone();
        let previous_variable_types = self.variable_types.clone();
        let previous_types = self.type_aliases.clone();
        let parameters = self.routine_parameters(line, &rest[open + 1..close], open + 1)?;
        self.at += 1;
        let parsed_body = self.routine_body(line)?;
        self.scope_variables = saved_scope;
        self.scope_constants = saved_constants;
        self.array_shapes = previous_shapes;
        self.array_defaults = previous_defaults;
        self.variable_types = previous_variable_types;
        self.type_aliases = previous_types;
        Ok(Routine {
            name,
            parameters,
            locals: parsed_body.locals,
            constants: parsed_body.constants,
            initializers: parsed_body.initializers,
            body: parsed_body.body,
            returns_type,
        })
    }

    fn routine_parameters(
        &mut self,
        line: usize,
        source: &str,
        column: usize,
    ) -> Result<Vec<Parameter>, Diagnostic> {
        let mut parameters = Vec::new();
        let mut local_scope = self.scope_variables.clone();
        for param in split_parameter_list(source) {
            if param.trim().is_empty() {
                continue;
            }
            let Some((name_part, type_text)) = param.split_once(':') else {
                return Err(diagnostic(
                    line,
                    column,
                    "expected `name : type` for parameter",
                ));
            };
            let mut name_part = name_part.trim();
            let by_reference = name_part.starts_with("ref ");
            if by_reference {
                name_part = name_part[4..].trim();
            }
            if !valid_identifier(name_part) {
                return Err(diagnostic(line, column, "invalid parameter name"));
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
                    column,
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
        Ok(parameters)
    }

    fn routine_body(&mut self, line: usize) -> Result<RoutineBody, Diagnostic> {
        let mut local_scope = self.scope_variables.clone();
        let mut locals = HashMap::new();
        let mut initializers = Vec::new();
        let mut in_local_types = false;
        let mut in_local_constants = false;
        let mut constants = HashSet::new();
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
                available_constants.extend(constants.iter().cloned());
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
                constants.insert(constant);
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
                initializers.push((local.to_owned(), expression, true));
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
                initializers.push((local_names[0].to_owned(), expression, false));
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
        Ok(RoutineBody {
            locals,
            constants,
            initializers,
            body,
        })
    }
}
