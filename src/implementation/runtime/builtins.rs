use super::*;

impl<H: Host> Runtime<'_, '_, H> {
    pub(super) fn call_builtin(
        &mut self,
        vars: &mut HashMap<String, Value>,
        name: &str,
        args: &[Expr],
    ) -> Result<BuiltinCall, RuntimeError> {
        let key = name.to_owned();
        if !matches!(
            key.as_str(),
            "abs"
                | "sqrt"
                | "sin"
                | "cos"
                | "tan"
                | "arctan"
                | "exp"
                | "log"
                | "int"
                | "strlen"
                | "alen"
                | "str"
                | "val"
                | "ascii"
                | "ord"
                | "lower"
                | "upper"
                | "pos"
                | "strdup"
                | "substr"
                | "max"
                | "min"
                | "random"
                | "pcount"
                | "paramval"
                | "sec"
                | "inc"
                | "dec"
                | "swap"
                | "intercambiar"
                | "ifval"
                | "get_ifs"
                | "set_ifs"
                | "get_ofs"
                | "set_ofs"
                | "beep"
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
        ) {
            return Ok(BuiltinCall::NotBuiltin);
        }

        if matches!(key.as_str(), "inc" | "dec" | "swap" | "intercambiar") {
            return self.call_mutating_builtin(vars, &key, args);
        }

        if key == "ifval" {
            if args.len() != 3 {
                return Err(runtime_error("`ifval` expects three arguments"));
            }
            let condition = boolean(self.evaluate(vars, &args[0])?)?;
            let value = self.evaluate(vars, if condition { &args[1] } else { &args[2] })?;
            return Ok(BuiltinCall::Function(value));
        }

        match key.as_str() {
            "get_ifs" if args.is_empty() => {
                return Ok(BuiltinCall::Function(Value::String(
                    self.input_separator.clone(),
                )));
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
                return Ok(BuiltinCall::Procedure);
            }
            "get_ofs" if args.is_empty() => {
                return Ok(BuiltinCall::Function(Value::String(format!(
                    "{}{}",
                    self.output_separator, self.undimensioned_marker
                ))));
            }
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
                return Ok(BuiltinCall::Procedure);
            }
            _ => {}
        }

        if is_environment_builtin(&key) {
            let valid_arity = match key.as_str() {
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
                    "`{key}` received the wrong number of arguments"
                )));
            }
            let values = args
                .iter()
                .map(|expression| self.evaluate(vars, expression))
                .collect::<Result<Vec<_>, _>>()?;
            validate_environment_argument_types(&key, &values)?;
            let output_positions = match key.as_str() {
                "get_color" | "get_curpos" | "get_scrsize" => &[0, 1][..],
                _ => &[][..],
            };
            let mut output_targets = HashMap::new();
            for position in output_positions {
                let target = expression_target(&args[*position])?;
                let current = self.target_value(vars, &target)?;
                number(current).map_err(|_| {
                    runtime_error(format!("`{key}` output parameters must be numeric"))
                })?;
                output_targets.insert(*position, target);
            }
            let response = self
                .host
                .environment(&key, &values)
                .map_err(runtime_error)?;
            if key == "set_stdin" && matches!(response.value.as_ref(), Some(Value::Boolean(true))) {
                self.input_separator = ",".to_owned();
            }
            for (position, value) in response.out_parameters {
                let target = output_targets.get(&position).ok_or_else(|| {
                    runtime_error(format!("host `{key}` wrote to an invalid output parameter"))
                })?;
                self.assign(vars, &target, value)?;
            }
            if key == "terminar" {
                self.terminated = true;
                return Ok(BuiltinCall::Procedure);
            }
            if matches!(
                key.as_str(),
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
                        "host `{key}` returned a value for a procedure"
                    )));
                }
                return Ok(BuiltinCall::Procedure);
            }
            let value = response
                .value
                .ok_or_else(|| runtime_error(format!("host `{key}` did not return a value")))?;
            validate_environment_result_type(&key, &value)?;
            return Ok(BuiltinCall::Function(value));
        }

        if key == "pcount" {
            if !args.is_empty() {
                return Err(runtime_error("`pcount` expects no arguments"));
            }
            return Ok(BuiltinCall::Function(Value::Number(
                self.host.parameters().len() as f64,
            )));
        }
        if key == "sec" {
            if !args.is_empty() {
                return Err(runtime_error("`sec` expects no arguments"));
            }
            let seconds = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|error| runtime_error(error.to_string()))?
                .as_secs_f64();
            return Ok(BuiltinCall::Function(Value::Number(seconds)));
        }

        let values = args
            .iter()
            .map(|expr| self.evaluate(vars, expr))
            .collect::<Result<Vec<_>, _>>()?;
        let value = match key.as_str() {
            "abs" if values.len() == 1 => Value::Number(number(values[0].clone())?.abs()),
            "sqrt" if values.len() == 1 => {
                let n = number(values[0].clone())?;
                if n < 0.0 {
                    return Err(runtime_error("`sqrt` expects a nonnegative number"));
                }
                Value::Number(n.sqrt())
            }
            "sin" if values.len() == 1 => Value::Number(number(values[0].clone())?.sin()),
            "cos" if values.len() == 1 => Value::Number(number(values[0].clone())?.cos()),
            "tan" if values.len() == 1 => Value::Number(number(values[0].clone())?.tan()),
            "arctan" if values.len() == 1 => Value::Number(number(values[0].clone())?.atan()),
            "exp" if values.len() == 1 => Value::Number(number(values[0].clone())?.exp()),
            "log" if values.len() == 1 => {
                let n = number(values[0].clone())?;
                if n <= 0.0 {
                    return Err(runtime_error("`log` expects a positive number"));
                }
                Value::Number(n.log10())
            }
            "int" if values.len() == 1 => Value::Number(number(values[0].clone())?.trunc()),
            "strlen" if values.len() == 1 => match &values[0] {
                Value::String(text) => Value::Number(text.chars().count() as f64),
                _ => return Err(runtime_error("strlen expects a string")),
            },
            "alen" if values.len() == 1 => match &values[0] {
                Value::Array(array) | Value::ArrayLiteral { values: array, .. } => {
                    Value::Number(array.len() as f64)
                }
                _ => return Err(runtime_error("alen expects an array")),
            },
            "str" if (1..=4).contains(&values.len()) => Value::String(format_number(&values)?),
            "val" if values.len() == 1 => match &values[0] {
                Value::String(text) => Value::Number(text.trim().parse().unwrap_or(0.0)),
                _ => return Err(runtime_error("val expects a string")),
            },
            "ascii" if values.len() == 1 => {
                let code = checked_integer(number(values[0].clone())?, "ASCII code")?;
                let character = u8::try_from(code)
                    .ok()
                    .and_then(|byte| char::from_u32(u32::from(byte)))
                    .ok_or_else(|| runtime_error("`ascii` code must be between 0 and 255"))?;
                Value::String(character.to_string())
            }
            "ord" if values.len() == 1 => match &values[0] {
                Value::String(text) => {
                    let character = text
                        .chars()
                        .next()
                        .ok_or_else(|| runtime_error("`ord` expects a nonempty string"))?;
                    if character as u32 > u8::MAX as u32 {
                        return Err(runtime_error(
                            "`ord` expects a character in the ASCII table",
                        ));
                    }
                    Value::Number(character as u32 as f64)
                }
                _ => return Err(runtime_error("`ord` expects a string")),
            },
            "lower" if values.len() == 1 => match &values[0] {
                Value::String(text) => Value::String(text.to_lowercase()),
                _ => return Err(runtime_error("`lower` expects a string")),
            },
            "upper" if values.len() == 1 => match &values[0] {
                Value::String(text) => Value::String(text.to_uppercase()),
                _ => return Err(runtime_error("`upper` expects a string")),
            },
            "pos" if (2..=3).contains(&values.len()) => {
                let haystack = string_value(&values[0], "`pos` first argument")?;
                let needle = string_value(&values[1], "`pos` second argument")?;
                let start = if values.len() == 3 {
                    to_index(number(values[2].clone())?)?
                } else {
                    1
                };
                Value::Number(find_string_position(haystack, needle, start) as f64)
            }
            "strdup" if values.len() == 2 => {
                let text = string_value(&values[0], "`strdup` first argument")?;
                let count = checked_integer(number(values[1].clone())?, "copy count")?;
                let count = usize::try_from(count)
                    .ok()
                    .filter(|count| *count <= 1_000_000)
                    .ok_or_else(|| runtime_error("`strdup` count must be between 0 and 1000000"))?;
                Value::String(text.repeat(count))
            }
            "substr" if (2..=3).contains(&values.len()) => {
                let text = string_value(&values[0], "`substr` first argument")?;
                let start = to_index(number(values[1].clone())?)?;
                let length = if values.len() == 3 {
                    Some(
                        usize::try_from(checked_integer(
                            number(values[2].clone())?,
                            "substring length",
                        )?)
                        .ok()
                        .filter(|n| *n <= 1_000_000)
                        .ok_or_else(|| {
                            runtime_error("`substr` length must be between 0 and 1000000")
                        })?,
                    )
                } else {
                    None
                };
                Value::String(string_slice(text, start, length))
            }
            "max" | "min" if values.len() == 2 => {
                let ordering = compare_simple_values(&values[0], &values[1])?;
                let choose_left = if key == "max" {
                    ordering.is_ge()
                } else {
                    ordering.is_le()
                };
                if choose_left {
                    values[0].clone()
                } else {
                    values[1].clone()
                }
            }
            "random" if (1..=2).contains(&values.len()) => {
                let upper = checked_integer(number(values[0].clone())?, "random upper bound")?;
                if upper <= 0 {
                    return Err(runtime_error("`random` upper bound must be positive"));
                }
                if values.len() == 2 {
                    self.random_state =
                        checked_integer(number(values[1].clone())?, "random seed")? as u64;
                    self.random_state = self.random_state.max(1);
                }
                let upper = upper as u64;
                let rejection_threshold = upper.wrapping_neg() % upper;
                let sample = loop {
                    self.random_state ^= self.random_state << 13;
                    self.random_state ^= self.random_state >> 7;
                    self.random_state ^= self.random_state << 17;
                    if self.random_state >= rejection_threshold {
                        break self.random_state % upper;
                    }
                };
                Value::Number(sample as f64)
            }
            "paramval" if values.len() == 1 => {
                let position = checked_integer(number(values[0].clone())?, "parameter position")?;
                let parameters = self.host.parameters();
                let value = usize::try_from(position)
                    .ok()
                    .and_then(|position| position.checked_sub(1))
                    .and_then(|index| parameters.get(index).cloned())
                    .unwrap_or_default();
                Value::String(value)
            }
            _ => {
                return Err(runtime_error(format!(
                    "function `{name}` has the wrong number of arguments"
                )));
            }
        };
        Ok(BuiltinCall::Function(value))
    }

    pub(super) fn call_mutating_builtin(
        &mut self,
        vars: &mut HashMap<String, Value>,
        name: &str,
        args: &[Expr],
    ) -> Result<BuiltinCall, RuntimeError> {
        let is_swap = matches!(name, "swap" | "intercambiar");
        let valid_count = if is_swap {
            args.len() == 2
        } else {
            (1..=2).contains(&args.len())
        };
        if !valid_count {
            return Err(runtime_error(format!(
                "`{name}` received the wrong number of arguments"
            )));
        }
        let first_target = expression_target(&args[0])?;
        let first = self.target_value(vars, &first_target)?;
        if is_swap {
            let second_target = expression_target(&args[1])?;
            let second = self.target_value(vars, &second_target)?;
            if !same_kind(&first, &second) {
                return Err(runtime_error(
                    "`swap` arguments must have the same type and shape",
                ));
            }
            self.assign(vars, &first_target, second)?;
            self.assign(vars, &second_target, first)?;
            return Ok(BuiltinCall::Procedure);
        }
        let amount = if args.len() == 2 {
            number(self.evaluate(vars, &args[1])?)?
        } else {
            1.0
        };
        let current = number(first)?;
        let updated = if name == "inc" {
            current + amount
        } else {
            current - amount
        };
        self.assign(vars, &first_target, Value::Number(updated))?;
        Ok(BuiltinCall::Function(Value::Number(updated)))
    }
}
