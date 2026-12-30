use super::*;

pub(super) fn is_environment_builtin(name: &str) -> bool {
    matches!(
        name,
        "beep"
            | "cls"
            | "eof"
            | "get_color"
            | "get_curpos"
            | "get_scrsize"
            | "readkey"
            | "set_color"
            | "set_curpos"
            | "set_stdin"
            | "set_stdout"
            | "runcmd"
            | "terminar"
            | "pcount"
            | "paramval"
            | "sec"
    )
}

pub(super) fn validate_environment_argument_types(
    name: &str,
    values: &[Value],
) -> Result<(), RuntimeError> {
    let numeric = |value: &Value| matches!(value, Value::Number(_));
    let string = |value: &Value| matches!(value, Value::String(_));
    let valid = match name {
        "beep" => values.iter().all(numeric),
        "readkey" => values.first().is_none_or(numeric),
        "get_color" | "get_curpos" | "get_scrsize" | "set_color" | "set_curpos" => {
            values.iter().all(numeric)
        }
        "set_stdin" | "runcmd" | "terminar" => values.iter().all(string),
        "set_stdout" => values.iter().all(string)
            && values.get(1).is_none_or(
                |mode| matches!(mode, Value::String(mode) if matches!(mode.as_str(), "wt" | "at")),
            ),
        _ => true,
    };
    if valid {
        Ok(())
    } else {
        Err(runtime_error(format!(
            "`{name}` received an argument with the wrong type"
        )))
    }
}

pub(super) fn validate_environment_result_type(
    name: &str,
    value: &Value,
) -> Result<(), RuntimeError> {
    let valid = match name {
        "eof" | "set_stdin" | "set_stdout" => matches!(value, Value::Boolean(_)),
        "readkey" | "runcmd" => matches!(value, Value::Number(_)),
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err(runtime_error(format!(
            "host `{name}` returned a value with the wrong type"
        )))
    }
}

impl<H: Host> Runtime<'_, '_, H> {
    pub(super) fn call_runtime_environment_builtin(
        &mut self,
        vars: &mut HashMap<String, Value>,
        name: &str,
        args: &[Expr],
    ) -> Result<Option<BuiltinCall>, RuntimeError> {
        let call = match name {
            "get_ifs" if args.is_empty() => {
                BuiltinCall::Function(Value::String(self.input_separator.clone()))
            }
            "set_ifs" if args.len() == 1 => {
                let value = self.evaluate(vars, &args[0])?;
                let Value::String(text) = value else {
                    return Err(runtime_error("`set_ifs` expects a string"));
                };
                self.input_separator = text
                    .chars()
                    .next()
                    .map_or_else(String::new, |character| character.to_string());
                BuiltinCall::Procedure
            }
            "get_ofs" if args.is_empty() => BuiltinCall::Function(Value::String(format!(
                "{}{}",
                self.output_separator, self.undimensioned_marker
            ))),
            "set_ofs" if args.len() == 1 => {
                let value = self.evaluate(vars, &args[0])?;
                let Value::String(text) = value else {
                    return Err(runtime_error("`set_ofs` expects a string"));
                };
                let mut characters = text.chars();
                self.output_separator = characters
                    .next()
                    .map_or_else(String::new, |character| character.to_string());
                self.undimensioned_marker = characters.collect();
                BuiltinCall::Procedure
            }
            _ => return Ok(None),
        };
        Ok(Some(call))
    }

    pub(super) fn call_environment_builtin(
        &mut self,
        vars: &mut HashMap<String, Value>,
        name: &str,
        args: &[Expr],
    ) -> Result<BuiltinCall, RuntimeError> {
        match name {
            "pcount" => {
                if !args.is_empty() {
                    return Err(runtime_error("`pcount` expects no arguments"));
                }
                Ok(BuiltinCall::Function(Value::Number(
                    self.host.parameters().len() as f64,
                )))
            }
            "eof" => {
                if !args.is_empty() {
                    return Err(runtime_error("`eof` expects no arguments"));
                }
                let eof = self.input_fields.is_empty()
                    && (self.input_eof || self.host.input_eof().map_err(runtime_error)?);
                Ok(BuiltinCall::Function(Value::Boolean(eof)))
            }
            "sec" => {
                if !args.is_empty() {
                    return Err(runtime_error("`sec` expects no arguments"));
                }
                let seconds = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|error| runtime_error(error.to_string()))?
                    .as_secs_f64();
                Ok(BuiltinCall::Function(Value::Number(seconds)))
            }
            "paramval" => self.call_parameter_value_builtin(vars, name, args),
            _ => self.call_host_environment_builtin(vars, name, args),
        }
    }

    fn call_parameter_value_builtin(
        &mut self,
        vars: &mut HashMap<String, Value>,
        name: &str,
        args: &[Expr],
    ) -> Result<BuiltinCall, RuntimeError> {
        let values = args
            .iter()
            .map(|expr| self.evaluate(vars, expr))
            .collect::<Result<Vec<_>, _>>()?;
        if values.len() != 1 {
            return Err(runtime_error(format!(
                "function `{name}` has the wrong number of arguments"
            )));
        }
        let position = checked_integer(number(values[0].clone())?, "parameter position")?;
        let parameters = self.host.parameters();
        let value = usize::try_from(position)
            .ok()
            .and_then(|position| position.checked_sub(1))
            .and_then(|index| parameters.get(index).cloned())
            .unwrap_or_default();
        Ok(BuiltinCall::Function(Value::String(value)))
    }

    fn call_host_environment_builtin(
        &mut self,
        vars: &mut HashMap<String, Value>,
        name: &str,
        args: &[Expr],
    ) -> Result<BuiltinCall, RuntimeError> {
        let valid_arity = match name {
            "beep" => (0..=2).contains(&args.len()),
            "readkey" | "terminar" => args.len() <= 1,
            "get_color" | "get_curpos" | "get_scrsize" | "set_color" | "set_curpos" => {
                args.len() == 2
            }
            "set_stdin" | "runcmd" => args.len() == 1,
            "set_stdout" => (1..=2).contains(&args.len()),
            _ => args.is_empty(),
        };
        if !valid_arity {
            return Err(runtime_error(format!(
                "`{name}` received the wrong number of arguments"
            )));
        }
        let output_positions = match name {
            "get_color" | "get_curpos" | "get_scrsize" => &[0, 1][..],
            _ => &[][..],
        };
        let mut values = Vec::with_capacity(args.len());
        let mut output_targets = HashMap::new();
        for (position, expression) in args.iter().enumerate() {
            if output_positions.contains(&position) {
                let target = expression_target(expression)?;
                self.reject_constant_write(&target)?;
                let target = self.resolve_target(vars, &target)?;
                let value = self.read_target(vars, &target)?;
                number(value.clone()).map_err(|_| {
                    runtime_error(format!("`{name}` output parameters must be numeric"))
                })?;
                output_targets.insert(position, target);
                values.push(value);
            } else {
                values.push(self.evaluate(vars, expression)?);
            }
        }
        validate_environment_argument_types(name, &values)?;
        let response = match self.host.environment(name, &values) {
            Ok(response) => response,
            Err(reason) if name == "runcmd" => {
                self.host.on_warning(&format!(
                    "runcmd could not execute the command; returning 127: {reason}"
                ));
                return Ok(BuiltinCall::Function(Value::Number(127.0)));
            }
            Err(reason) => return Err(runtime_error(reason)),
        };
        if name == "set_stdin" && matches!(&response.value, Some(Value::Boolean(true))) {
            self.input_separator = ",".to_owned();
            self.input_fields.clear();
            self.input_eof = false;
        }
        for (position, value) in response.out_parameters {
            let target = output_targets.get(&position).ok_or_else(|| {
                runtime_error(format!(
                    "host `{name}` wrote to an invalid output parameter"
                ))
            })?;
            self.write_resolved(vars, target, value)?;
        }
        if name == "terminar" {
            self.terminated = true;
            return Ok(BuiltinCall::Procedure);
        }
        if matches!(
            name,
            "beep"
                | "cls"
                | "get_color"
                | "get_curpos"
                | "get_scrsize"
                | "set_color"
                | "set_curpos"
        ) {
            if response.value.is_some() {
                return Err(runtime_error(format!(
                    "host `{name}` returned a value for a procedure"
                )));
            }
            return Ok(BuiltinCall::Procedure);
        }
        let value = response
            .value
            .ok_or_else(|| runtime_error(format!("host `{name}` did not return a value")))?;
        validate_environment_result_type(name, &value)?;
        Ok(BuiltinCall::Function(value))
    }
}
