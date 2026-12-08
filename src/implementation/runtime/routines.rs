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
        if routine.returns_type.is_some() != wants_value {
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
        if self.depth >= 512 {
            return Err(runtime_error("subroutine recursion limit exceeded"));
        }
        let mut evaluated = Vec::new();
        let mut reference_bindings = Vec::new();
        for (parameter, expression) in routine.parameters.iter().zip(args) {
            let reference = if parameter.by_reference {
                let target = expression_target(expression)?;
                Some(self.aliased_target(&target).unwrap_or(target))
            } else {
                None
            };
            let value = self.evaluate(caller, expression)?;
            if !value_matches_type(&value, &parameter.type_spec) {
                return Err(runtime_error(format!(
                    "argument '{}' does not match {:?}",
                    parameter.name, parameter.type_spec
                )));
            }
            evaluated.push(value);
            if let Some(target) = reference {
                reference_bindings.push((parameter.name.as_str(), target));
            }
        }

        let mut shadowed_variables = Vec::new();
        for (name, value) in &routine.locals {
            shadowed_variables.push((name.as_str(), caller.remove(name)));
            caller.insert(name.clone(), value.clone());
        }
        for (parameter, value) in routine.parameters.iter().zip(evaluated) {
            shadowed_variables.push((parameter.name.as_str(), caller.remove(&parameter.name)));
            caller.insert(parameter.name.clone(), value);
        }

        let mut previous_references = Vec::new();
        for parameter in &routine.parameters {
            previous_references.push((
                parameter.name.as_str(),
                self.references.remove(&parameter.name),
            ));
        }
        for local in routine.locals.keys() {
            previous_references.push((local.as_str(), self.references.remove(local)));
        }
        for (parameter, target) in reference_bindings {
            self.references.insert(parameter.to_owned(), target);
        }

        self.constant_scopes.push(&routine.constants);
        self.depth += 1;
        let outcome = self
            .execute_initializers(caller, &routine.initializers)
            .and_then(|()| self.execute_block(caller, &routine.body));
        self.depth -= 1;
        self.constant_scopes.pop();

        for (name, previous) in previous_references.into_iter().rev() {
            self.references.remove(name);
            if let Some(previous) = previous {
                self.references.insert(name.to_owned(), previous);
            }
        }
        for (name, previous) in shadowed_variables.into_iter().rev() {
            caller.remove(name);
            if let Some(previous) = previous {
                caller.insert(name.to_owned(), previous);
            }
        }

        let outcome = outcome?;
        let outcome = match outcome {
            Flow::Terminate => return Ok(None),
            outcome => outcome,
        };
        match (&routine.returns_type, outcome) {
            (Some(type_spec), Flow::Return(Some(value))) => {
                if !value_matches_type(&value, &type_spec) {
                    return Err(runtime_error(format!(
                        "return value from '{name}' does not match {type_spec:?}"
                    )));
                }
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
