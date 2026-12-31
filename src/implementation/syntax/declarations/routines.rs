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
        let rest = routine_header(header)
            .ok_or_else(|| diagnostic(line, 1, "expected sub or subrutina"))?;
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
                &self.constant_values,
                &self.scope_constants,
            )?)
        };
        // A routine without parameters or declarations cannot change these maps.
        let has_scope_changes = !rest[open + 1..close].trim().is_empty()
            || self
                .lines
                .get(self.at + 1)
                .is_none_or(|(_, line)| !is_word(line, "inicio"));
        let saved_scope = has_scope_changes.then(|| {
            (
                self.constant_values.clone(),
                self.scope_variables.clone(),
                self.scope_constants.clone(),
                self.array_shapes.clone(),
                self.array_defaults.clone(),
                self.variable_types.clone(),
                self.type_aliases.clone(),
            )
        });
        let parameters = self.routine_parameters(line, &rest[open + 1..close], open + 1)?;
        self.at += 1;
        let parsed_body = self.routine_body(line, &parameters)?;
        let local_types = parsed_body
            .locals
            .keys()
            .filter_map(|name| {
                self.variable_types
                    .get(name)
                    .map(|spec| (name.clone(), spec.clone()))
            })
            .collect();
        if let Some((values, variables, constants, shapes, defaults, types, aliases)) = saved_scope
        {
            self.constant_values = values;
            self.scope_variables = variables;
            self.scope_constants = constants;
            self.array_shapes = shapes;
            self.array_defaults = defaults;
            self.variable_types = types;
            self.type_aliases = aliases;
        }
        Ok(Routine {
            name,
            parameters,
            locals: parsed_body.locals,
            local_types,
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
        let mut local_scope = HashSet::new();
        for group in split_top_level(source, ';') {
            let mut names = Vec::new();
            for part in split_top_level(group, ',') {
                let part = part.trim();
                if part.is_empty() {
                    if source.trim().is_empty() {
                        continue;
                    }
                    return Err(diagnostic(line, column, "empty parameter"));
                }
                let Some((name_part, type_text)) = part.split_once(':') else {
                    names.push(part);
                    continue;
                };
                names.push(name_part.trim());
                let mut type_cursor = self.at + 1;
                let type_spec = parse_type_spec(
                    &self.lines,
                    &mut type_cursor,
                    type_text.trim(),
                    &self.type_aliases,
                    &self.constant_values,
                    &self.scope_constants,
                )?;
                let by_reference = names[0].starts_with("ref ");
                for name in names.drain(..) {
                    let name = name.strip_prefix("ref ").unwrap_or(name).trim();
                    if !valid_identifier(name) || !local_scope.insert(name.to_owned()) {
                        return Err(diagnostic(
                            line,
                            column,
                            format!("invalid or duplicate parameter `{name}`"),
                        ));
                    }
                    self.scope_variables.insert(name.to_owned());
                    self.scope_constants.remove(name);
                    self.variable_types
                        .insert(name.to_owned(), type_spec.clone());
                    if let TypeSpec::Array(shape, element_type) = &type_spec {
                        let default = initial_value_from_spec(element_type, line)?;
                        self.array_shapes.insert(name.to_owned(), shape.clone());
                        self.array_defaults.insert(name.to_owned(), default);
                    }
                    parameters.push(Parameter {
                        name: name.to_owned(),
                        by_reference,
                        type_spec: type_spec.clone(),
                    });
                }
            }
            if !names.is_empty() {
                return Err(diagnostic(
                    line,
                    column,
                    "expected `name : type` for parameter",
                ));
            }
        }
        Ok(parameters)
    }

    fn routine_body(
        &mut self,
        line: usize,
        parameters: &[Parameter],
    ) -> Result<RoutineBody, Diagnostic> {
        let mut local_scope: HashSet<String> = parameters
            .iter()
            .map(|parameter| parameter.name.clone())
            .collect();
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
                let mut available_constants = self.scope_constants.clone();
                if let Some((name, _)) = declaration.split_once('=') {
                    values.remove(name.trim());
                    available_constants.remove(name.trim());
                }
                let (constant, value, type_spec) = parse_constant_declaration(
                    &declaration,
                    decl_line,
                    &values,
                    &available_constants,
                    &self.type_aliases,
                )
                .map_err(|error| self.remap_diagnostic(&declaration, decl_line, 0, error))?;
                if !local_scope.insert(constant.clone()) {
                    return Err(diagnostic(
                        decl_line,
                        1,
                        format!("duplicate local constant `{constant}`"),
                    ));
                }
                self.reserve_type(&type_spec, 1, decl_line)?;
                self.record_symbol(decl_line, &declaration, &constant, &type_spec, true);
                self.constant_values.insert(constant.clone(), value.clone());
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
                let expression = self.expression_at(expression, decl_line, &declaration)?;
                check_initializer_names(
                    &expression,
                    local,
                    &self.scope_variables,
                    &self.scope_constants,
                    decl_line,
                )?;
                self.reserve_type(&TypeSpec::Number, 1, decl_line)?;
                self.record_symbol(decl_line, &declaration, local, &TypeSpec::Number, false);
                locals.insert(local.to_owned(), Value::Number(0.0));
                self.scope_variables.insert(local.to_owned());
                self.scope_constants.remove(local);
                self.variable_types
                    .insert(local.to_owned(), TypeSpec::Number);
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
                &self.constant_values,
                &self.scope_constants,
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
            let local_names: Vec<_> = names.split(',').map(str::trim).collect();
            self.reserve_type(&type_spec, local_names.len(), decl_line)?;
            let value = initial_value_from_spec(&type_spec, decl_line)?;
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
                self.record_symbol(decl_line, &declaration, local, &type_spec, false);
                locals.insert((*local).to_owned(), value.clone());
                self.scope_variables.insert((*local).to_owned());
                self.scope_constants.remove(*local);
                self.variable_types
                    .insert((*local).to_owned(), type_spec.clone());
                if let TypeSpec::Array(shape, element_type) = &type_spec {
                    let default = initial_value_from_spec(element_type, decl_line)?;
                    self.array_shapes.insert((*local).to_owned(), shape.clone());
                    self.array_defaults.insert((*local).to_owned(), default);
                }
            }
            if let Some(initializer) = initializer {
                let expression = self.expression_at(initializer, decl_line, &declaration)?;
                check_initializer_names(
                    &expression,
                    local_names[0],
                    &self.scope_variables,
                    &self.scope_constants,
                    decl_line,
                )?;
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
