use super::*;

impl<H: Host> Runtime<'_, '_, H> {
    pub(super) fn execute_initializers(
        &mut self,
        vars: &mut HashMap<String, Value>,
        initializers: &[(String, Expr, bool)],
    ) -> Result<(), RuntimeError> {
        for (name, expression, infer_type) in initializers {
            self.tick()?;
            let value = self.evaluate(vars, expression)?;
            if *infer_type {
                if !matches!(
                    value,
                    Value::Number(_) | Value::String(_) | Value::Boolean(_)
                ) {
                    return Err(runtime_error(format!(
                        "initializer for `{name}` must produce a primitive value"
                    )));
                }
                let target = self.resolve_target(vars, &Target::Variable(name.clone()))?;
                self.check_write_budget(vars, &target, &value)?;
                self.write_dimensioned(vars, &target, value.clone())?;
                let spec = match value {
                    Value::Number(_) => TypeSpec::Number,
                    Value::String(_) => TypeSpec::String,
                    _ => TypeSpec::Boolean,
                };
                if let Some(types) = self.type_scopes.last_mut() {
                    types.insert(name.clone(), spec);
                } else {
                    self.global_types.insert(name.clone(), spec);
                }
            } else {
                self.assign(vars, &Target::Variable(name.clone()), value)?;
            }
        }
        Ok(())
    }

    pub(super) fn is_constant(&self, name: &str) -> bool {
        self.bindings
            .last()
            .and_then(|scope| scope.get(name))
            .map_or_else(
                || self.program.constants.contains(name),
                |binding| binding.constant,
            )
    }

    pub(super) fn reject_constant_write(&self, target: &Target) -> Result<(), RuntimeError> {
        if let Some(name) = target_root_name(target)
            && self.is_constant(name)
        {
            return Err(runtime_error(format!(
                "constant `{name}` cannot be modified"
            )));
        }
        Ok(())
    }

    pub(super) fn execute_block(
        &mut self,
        vars: &mut HashMap<String, Value>,
        body: &[Stmt],
    ) -> Result<Flow, RuntimeError> {
        for stmt in body {
            self.tick()?;
            let (stmt, line) = match stmt {
                Stmt::Located(line, stmt) => (stmt.as_ref(), Some(*line)),
                stmt => (stmt, None),
            };
            if let Some(Span { line, column }) = line {
                if let Some(bindings) = self.bindings.last().cloned() {
                    let mut visible: HashMap<_, _> = self
                        .program
                        .variables
                        .keys()
                        .filter_map(|name| {
                            vars.get(name).map(|value| (name.clone(), value.clone()))
                        })
                        .collect();
                    for (name, binding) in bindings {
                        visible.insert(name, self.read_target(vars, &binding.target)?);
                    }
                    self.host
                        .on_line(line, column, &visible)
                        .map_err(runtime_error)?;
                } else {
                    self.host
                        .on_line(line, column, vars)
                        .map_err(runtime_error)?;
                }
            }
            match stmt {
                Stmt::Located(_, _) => {
                    unreachable!("located statements are unwrapped before execution")
                }
                Stmt::Assign(target, expr) => {
                    let value = self.evaluate(vars, expr)?;
                    self.assign(vars, target, value)?;
                }
                Stmt::Read(targets) => {
                    fn fields_needed(value: &Value) -> usize {
                        match value {
                            Value::Array(values) | Value::ArrayLiteral { values, .. } => {
                                values.iter().map(fields_needed).sum()
                            }
                            Value::Record(fields) => {
                                fields.iter().map(|(_, value)| fields_needed(value)).sum()
                            }
                            _ => 1,
                        }
                    }
                    let mut resolved = Vec::with_capacity(targets.len());
                    let mut expected = Vec::with_capacity(targets.len());
                    for target in targets {
                        self.reject_constant_write(target)?;
                        let target = self.resolve_target(vars, target)?;
                        expected.push(self.read_target(vars, &target)?);
                        resolved.push(target);
                    }
                    let needed: usize = expected.iter().map(fields_needed).sum();
                    while self.input_fields.len() < needed && !self.input_eof {
                        let raw = self.host.input().map_err(runtime_error)?;
                        if raw.len() > MAX_STRING_BYTES {
                            return Err(runtime_error("input line exceeds the 16 MiB limit"));
                        }
                        if raw.is_empty() {
                            self.input_eof = true;
                            break;
                        }
                        let source = if self.input_separator.is_empty() {
                            raw.as_str()
                        } else {
                            raw.trim_end_matches(['\r', '\n'])
                        };
                        self.input_fields
                            .extend(split_input_fields(source, &self.input_separator));
                    }
                    if self.input_fields.len() < needed {
                        continue;
                    }
                    let fields: Vec<_> = self.input_fields.iter().take(needed).cloned().collect();
                    let mut at = 0;
                    let values = expected
                        .iter()
                        .map(|value| parse_input_value(value, &fields, &mut at))
                        .collect::<Result<Vec<_>, _>>()?;
                    for (target, value) in resolved.iter().zip(values) {
                        self.write_resolved(vars, target, value)?;
                    }
                    self.input_fields.drain(..at);
                }
                Stmt::Print(expressions) => {
                    for expression in expressions {
                        let value = self.evaluate(vars, expression)?;
                        self.host
                            .output(&format_value(
                                &value,
                                &self.output_separator,
                                &self.undimensioned_marker,
                            ))
                            .map_err(runtime_error)?;
                    }
                }
                Stmt::If(condition, yes, no) => {
                    let branch = if boolean(self.evaluate(vars, condition)?)? {
                        yes
                    } else {
                        no
                    };
                    match self.execute_block(vars, branch)? {
                        Flow::Next => {}
                        flow => return Ok(flow),
                    }
                }
                Stmt::Eval(cases, otherwise) => {
                    let mut branch = otherwise.as_slice();
                    for (condition, body) in cases {
                        if boolean(self.evaluate(vars, condition)?)? {
                            branch = body;
                            break;
                        }
                    }
                    match self.execute_block(vars, branch)? {
                        Flow::Next => {}
                        flow => return Ok(flow),
                    }
                }
                Stmt::While(condition, body) => {
                    while boolean(self.evaluate(vars, condition)?)? {
                        self.tick()?;
                        match self.execute_block(vars, body)? {
                            Flow::Next => {}
                            Flow::Break => break,
                            flow => return Ok(flow),
                        }
                    }
                }
                Stmt::Repeat(body, condition) => loop {
                    self.tick()?;
                    match self.execute_block(vars, body)? {
                        Flow::Next => {}
                        Flow::Break => break,
                        flow => return Ok(flow),
                    }
                    if boolean(self.evaluate(vars, condition)?)? {
                        break;
                    }
                },
                Stmt::For(target, start, end, step, body) => {
                    let start = number(self.evaluate(vars, start)?)?.trunc();
                    let end = number(self.evaluate(vars, end)?)?;
                    let increment = number(self.evaluate(vars, step)?)?.trunc();
                    if increment == 0.0 {
                        return Err(runtime_error("`desde` step cannot be zero"));
                    }
                    let target = self.resolve_target(vars, target)?;
                    self.write_resolved(vars, &target, Value::Number(start))?;
                    loop {
                        let current = number(self.read_target(vars, &target)?)?;
                        if if increment > 0.0 {
                            current > end
                        } else {
                            current < end
                        } {
                            break;
                        }
                        self.tick()?;
                        match self.execute_block(vars, body)? {
                            Flow::Next => {}
                            Flow::Break => break,
                            flow => return Ok(flow),
                        }
                        let current = number(self.read_target(vars, &target)?)? + increment;
                        if !current.is_finite() {
                            return Err(runtime_error("numeric result is not finite"));
                        }
                        self.write_resolved(vars, &target, Value::Number(current))?;
                    }
                }
                Stmt::Dim(target, default, declared_shape, dimensions) => {
                    let requested = dimensions
                        .iter()
                        .map(|e| number(self.evaluate(vars, e)?).map(|n| n.trunc() as usize))
                        .collect::<Result<Vec<_>, _>>()?;
                    let mut requested = requested.into_iter();
                    let mut shape = Vec::with_capacity(declared_shape.len());
                    for dimension in declared_shape {
                        match dimension {
                            Some(fixed) => shape.push(*fixed),
                            None => shape.push(requested.next().ok_or_else(|| {
                                runtime_error("missing open dimension for `dim`")
                            })?),
                        }
                    }
                    if requested.next().is_some() {
                        return Err(runtime_error("too many dimensions supplied to `dim`"));
                    }
                    if shape.iter().any(|d| *d == 0 || *d > 1_000_000) {
                        return Err(runtime_error(
                            "array dimensions must be between 1 and 1000000",
                        ));
                    }
                    self.reject_constant_write(target)?;
                    let target = self.resolve_target(vars, target)?;
                    let bytes = array_bytes(&shape, default).map_err(runtime_error)?;
                    let mut occupied = vars
                        .values()
                        .try_fold(0usize, |total, value| {
                            total
                                .checked_add(value_bytes(value)?)
                                .ok_or_else(|| "memory accounting overflow".to_owned())
                        })
                        .map_err(runtime_error)?;
                    if let Target::Variable(name) = &target
                        && let Some(previous) = vars.get(name)
                    {
                        occupied =
                            occupied.saturating_sub(value_bytes(previous).map_err(runtime_error)?);
                    }
                    if occupied
                        .checked_add(bytes)
                        .is_none_or(|total| total > crate::implementation::memory::MAX_VALUE_BYTES)
                    {
                        return Err(runtime_error(
                            "program values exceed the 32 MiB allocation limit",
                        ));
                    }
                    let value = make_array(&shape, default).map_err(runtime_error)?;
                    self.write_dimensioned(vars, &target, value)?;
                }
                Stmt::Call(name, args, _) => match self.call_builtin(vars, name, args)? {
                    BuiltinCall::NotBuiltin => {
                        self.call_routine(vars, name, args, false)?;
                    }
                    BuiltinCall::Function(_) | BuiltinCall::Procedure => {}
                },
                Stmt::ExitLoop => return Ok(Flow::Break),
                Stmt::Return(expression) => {
                    return Ok(Flow::Return(
                        expression
                            .as_ref()
                            .map(|expr| self.evaluate(vars, expr))
                            .transpose()?,
                    ));
                }
            }
            if self.terminated {
                return Ok(Flow::Terminate);
            }
        }
        Ok(Flow::Next)
    }

    pub(super) fn tick(&mut self) -> Result<(), RuntimeError> {
        self.host.check_stop().map_err(runtime_error)?;
        self.steps += 1;
        if self.steps > self.step_limit {
            Err(runtime_error("execution step limit exceeded"))
        } else {
            Ok(())
        }
    }
}
