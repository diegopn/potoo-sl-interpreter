use super::*;

impl<H: Host> Runtime<'_, '_, H> {
    pub(super) fn call_routine(
        &mut self,
        caller: &mut HashMap<String, Value>,
        name: &str,
        args: &[Expr],
        wants_value: bool,
    ) -> Result<Option<Value>, RuntimeError> {
        let program = self.program;
        let routine = program
            .routines
            .get(name)
            .ok_or_else(|| runtime_error(format!("undefined subroutine `{name}`")))?;
        if wants_value && routine.returns_type.is_none() {
            return Err(runtime_error(format!(
                "subroutine `{name}` used in the wrong context"
            )));
        }
        if args.len() != routine.parameters.len() {
            return Err(runtime_error(format!(
                "`{name}` expects {} argument(s), received {}",
                routine.parameters.len(),
                args.len()
            )));
        }
        if self.depth >= 64 {
            return Err(runtime_error("subroutine recursion limit exceeded"));
        }

        let mut arguments = Vec::with_capacity(args.len());
        for (parameter, expression) in routine.parameters.iter().zip(args) {
            let (target, value) = if parameter.by_reference {
                let target = expression_target(expression)?;
                self.reject_constant_write(&target)?;
                let target = self.resolve_target(caller, &target)?;
                let value = self.read_target(caller, &target)?;
                (Some(target), value)
            } else {
                (None, self.evaluate(caller, expression)?)
            };
            let value = coerce_to_spec(&parameter.type_spec, value).map_err(|_| {
                runtime_error(format!(
                    "argument '{}' does not match {:?}",
                    parameter.name, parameter.type_spec
                ))
            })?;
            arguments.push((target, value));
        }

        let occupied = caller
            .values()
            .try_fold(0usize, |total, value| {
                total
                    .checked_add(value_bytes(value)?)
                    .ok_or_else(|| "memory accounting overflow".to_owned())
            })
            .map_err(runtime_error)?;
        routine
            .locals
            .values()
            .chain(
                arguments
                    .iter()
                    .filter_map(|(target, value)| target.is_none().then_some(value)),
            )
            .try_fold(occupied, |total, value| {
                total
                    .checked_add(value_bytes(value)?)
                    .filter(|total| *total <= crate::implementation::memory::MAX_VALUE_BYTES)
                    .ok_or_else(|| "program values exceed the 32 MiB allocation limit".to_owned())
            })
            .map_err(runtime_error)?;

        let mut bindings = HashMap::new();
        let mut storage = Vec::new();
        for (name, value) in &routine.locals {
            let key = format!("\0{}:{name}", self.depth + 1);
            caller.insert(key.clone(), value.clone());
            bindings.insert(
                name.clone(),
                Binding {
                    target: Target::Variable(key.clone()),
                    constant: routine.constants.contains(name),
                },
            );
            storage.push(key);
        }
        let mut types = routine.local_types.clone();
        for ((parameter, (target, value)), _) in routine.parameters.iter().zip(arguments).zip(args)
        {
            let target = if let Some(target) = target {
                target
            } else {
                let key = format!("\0{}:{}", self.depth + 1, parameter.name);
                caller.insert(key.clone(), value);
                storage.push(key.clone());
                Target::Variable(key)
            };
            bindings.insert(
                parameter.name.clone(),
                Binding {
                    target,
                    constant: false,
                },
            );
            types.insert(parameter.name.clone(), parameter.type_spec.clone());
        }
        self.bindings.push(bindings);
        self.type_scopes.push(types);
        self.depth += 1;
        let outcome = self
            .execute_initializers(caller, &routine.initializers)
            .and_then(|()| self.execute_block(caller, &routine.body));
        self.depth -= 1;
        self.type_scopes.pop();
        self.bindings.pop();
        for key in storage {
            caller.remove(&key);
        }

        let outcome = outcome?;
        if matches!(outcome, Flow::Break) {
            return Err(runtime_error("`salir` used outside a loop"));
        }
        if matches!(outcome, Flow::Terminate) {
            return Ok(None);
        }
        match (&routine.returns_type, outcome) {
            (Some(type_spec), Flow::Return(Some(value))) => {
                let value = coerce_to_spec(type_spec, value).map_err(|_| {
                    runtime_error(format!(
                        "return value from '{name}' does not match {type_spec:?}"
                    ))
                })?;
                Ok(Some(value))
            }
            (Some(_), _) => Err(runtime_error(format!(
                "function `{name}` did not return a value"
            ))),
            (None, Flow::Return(Some(_))) => Err(runtime_error(format!(
                "procedure `{name}` cannot return a value"
            ))),
            (None, _) => Ok(None),
        }
    }
}
