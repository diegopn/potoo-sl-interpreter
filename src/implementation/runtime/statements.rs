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
                vars.insert(name.clone(), value);
            } else {
                self.assign(vars, &Target::Variable(name.clone()), value)?;
            }
        }
        Ok(())
    }

    pub(super) fn is_constant(&self, name: &str) -> bool {
        self.constant_scopes
            .iter()
            .any(|scope| scope.contains(name))
    }

    pub(super) fn reject_constant_write(&self, target: &Target) -> Result<(), RuntimeError> {
        if let Some(name) = target_root_name(target) {
            if self.is_constant(name) {
                return Err(runtime_error(format!(
                    "constant `{name}` cannot be modified"
                )));
            }
        }
        Ok(())
    }

    pub(super) fn aliased_target(&self, target: &Target) -> Option<Target> {
        match target {
            Target::Variable(name) => self.references.get(name).cloned(),
            Target::Index(name, indices) => self
                .references
                .get(name)
                .map(|base| Target::NestedIndex(Box::new(base.clone()), indices.clone())),
            Target::Field(base, field) => self
                .aliased_target(base)
                .map(|base| Target::Field(Box::new(base), field.clone())),
            Target::NestedIndex(base, indices) => self
                .aliased_target(base)
                .map(|base| Target::NestedIndex(Box::new(base), indices.clone())),
        }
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
            if let Some(line) = line {
                let column = self.program.line_columns.get(&line).copied().unwrap_or(1);
                self.host
                    .on_line(line, column, vars)
                    .map_err(runtime_error)?;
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
                    let raw = self.host.input().map_err(runtime_error)?;
                    let fields = split_input_fields(
                        raw.trim_end_matches(['\r', '\n']),
                        &self.input_separator,
                    );
                    let mut field_at = 0;
                    let mut assignments = Vec::with_capacity(targets.len());
                    for target in targets {
                        let expected = self.target_value(vars, target)?;
                        let value = parse_input_value(&expected, &fields, &mut field_at)?;
                        assignments.push((target, value));
                    }
                    if field_at != fields.len() {
                        return Err(runtime_error("too many input fields for `leer`"));
                    }
                    for (target, value) in assignments {
                        self.assign(vars, target, value)?;
                    }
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
                        flow @ (Flow::Return(_) | Flow::Terminate) => return Ok(flow),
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
                        flow @ (Flow::Return(_) | Flow::Terminate) => return Ok(flow),
                    }
                }
                Stmt::While(condition, body) => {
                    while boolean(self.evaluate(vars, condition)?)? {
                        self.tick()?;
                        match self.execute_block(vars, body)? {
                            Flow::Next => {}
                            flow @ (Flow::Return(_) | Flow::Terminate) => return Ok(flow),
                        }
                    }
                }
                Stmt::Repeat(body, condition) => loop {
                    self.tick()?;
                    match self.execute_block(vars, body)? {
                        Flow::Next => {}
                        flow @ (Flow::Return(_) | Flow::Terminate) => return Ok(flow),
                    }
                    if boolean(self.evaluate(vars, condition)?)? {
                        break;
                    }
                },
                Stmt::For(name, start, end, step, body) => {
                    let start = number(self.evaluate(vars, start)?)?.trunc();
                    let end = number(self.evaluate(vars, end)?)?.trunc();
                    let increment = number(self.evaluate(vars, step)?)?.trunc();
                    if increment == 0.0 {
                        return Err(runtime_error("`desde` step cannot be zero"));
                    }
                    let mut current = start;
                    while if increment > 0.0 {
                        current <= end
                    } else {
                        current >= end
                    } {
                        self.tick()?;
                        self.assign(
                            vars,
                            &Target::Variable(name.clone()),
                            Value::Number(current),
                        )?;
                        match self.execute_block(vars, body)? {
                            Flow::Next => {}
                            flow @ (Flow::Return(_) | Flow::Terminate) => return Ok(flow),
                        }
                        current += increment;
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
                    self.assign_dimensioned(vars, target, make_array(&shape, default))?;
                }
                Stmt::Call(name, args, _) => match self.call_builtin(vars, name, args)? {
                    BuiltinCall::NotBuiltin => {
                        self.call_routine(vars, name, args, false)?;
                    }
                    BuiltinCall::Function(_) | BuiltinCall::Procedure => {}
                },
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
