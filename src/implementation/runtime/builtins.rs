use super::environment::is_environment_builtin;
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

        if matches!(key.as_str(), "get_ifs" | "set_ifs" | "get_ofs" | "set_ofs") {
            if let Some(call) = self.call_runtime_environment_builtin(vars, &key, args)? {
                return Ok(call);
            }
        }

        if is_environment_builtin(&key) {
            return self.call_environment_builtin(vars, &key, args);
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
                let size = text
                    .len()
                    .checked_mul(count)
                    .filter(|size| *size <= MAX_STRING_BYTES)
                    .ok_or_else(|| runtime_error("`strdup` result exceeds the 16 MiB limit"))?;
                let mut result = String::new();
                result
                    .try_reserve_exact(size)
                    .map_err(|_| runtime_error("cannot allocate string"))?;
                for _ in 0..count {
                    result.push_str(text);
                }
                Value::String(result)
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
            _ => {
                return Err(runtime_error(format!(
                    "function `{name}` has the wrong number of arguments"
                )));
            }
        };
        if matches!(&value, Value::Number(number) if !number.is_finite()) {
            return Err(runtime_error("numeric result is not finite"));
        }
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
        self.reject_constant_write(&first_target)?;
        let first_target = self.resolve_target(vars, &first_target)?;
        let first = self.read_target(vars, &first_target)?;
        if is_swap {
            let second_target = expression_target(&args[1])?;
            self.reject_constant_write(&second_target)?;
            let second_target = self.resolve_target(vars, &second_target)?;
            let second = self.read_target(vars, &second_target)?;
            if !same_kind(&first, &second) {
                return Err(runtime_error(
                    "`swap` arguments must have the same type and shape",
                ));
            }
            self.write_resolved(vars, &first_target, second)?;
            self.write_resolved(vars, &second_target, first)?;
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
        if !updated.is_finite() {
            return Err(runtime_error("numeric result is not finite"));
        }
        self.write_resolved(vars, &first_target, Value::Number(updated))?;
        Ok(BuiltinCall::Function(Value::Number(updated)))
    }
}
