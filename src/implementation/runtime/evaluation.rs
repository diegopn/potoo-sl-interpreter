use super::*;

impl<H: Host> Runtime<'_, '_, H> {
    pub(super) fn evaluate(
        &mut self,
        vars: &mut HashMap<String, Value>,
        expr: &Expr,
    ) -> Result<Value, RuntimeError> {
        match expr {
            Expr::Number(n) => Ok(Value::Number(*n)),
            Expr::String(s) => Ok(Value::String(s.clone())),
            Expr::Boolean(b) => Ok(Value::Boolean(*b)),
            Expr::Variable(name) => {
                if self
                    .bindings
                    .last()
                    .is_some_and(|scope| scope.contains_key(name))
                {
                    self.target_value(vars, &Target::Variable(name.clone()))
                } else {
                    vars.get(name)
                        .cloned()
                        .ok_or_else(|| runtime_error(format!("undefined variable `{name}`")))
                }
            }
            Expr::Index(name, indices) => {
                self.target_value(vars, &Target::Index(name.clone(), indices.clone()))
            }
            Expr::Field(base, field) => {
                let value = self.evaluate(vars, base)?;
                record_field(&value, field)
                    .cloned()
                    .ok_or_else(|| runtime_error(format!("unknown record field '{field}'")))
            }
            Expr::NestedIndex(base, indices) => {
                let mut value = self.evaluate(vars, base)?;
                for expression in indices {
                    let index = number(self.evaluate(vars, expression)?)?;
                    value = match value {
                        Value::String(text) => Value::String(string_at(&text, index)?),
                        value => indexed_value(value, to_index(index)?)?,
                    };
                }
                Ok(value)
            }
            Expr::ArrayLiteral(expressions) => {
                let fill = expressions.iter().any(Option::is_none);
                let values = expressions
                    .iter()
                    .flatten()
                    .map(|expression| self.evaluate(vars, expression))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Value::ArrayLiteral { values, fill })
            }
            Expr::Unary(op, expression) => {
                let value = self.evaluate(vars, expression)?;
                match op {
                    Unary::Negate => Ok(Value::Number(-number(value)?)),
                    Unary::Positive => Ok(Value::Number(number(value)?)),
                    Unary::Not => Ok(Value::Boolean(!boolean(value)?)),
                }
            }
            Expr::Binary(left, op, right) => {
                let left = self.evaluate(vars, left)?;
                if matches!(op, Op::ShortAnd) && !boolean(left.clone())? {
                    return Ok(Value::Boolean(false));
                }
                if matches!(op, Op::ShortOr) && boolean(left.clone())? {
                    return Ok(Value::Boolean(true));
                }
                let right = self.evaluate(vars, right)?;
                binary(left, *op, right)
            }
            Expr::Call(name, args, _) => {
                let result = match self.call_builtin(vars, name, args)? {
                    BuiltinCall::Function(value) => Ok(value),
                    BuiltinCall::Procedure => Err(runtime_error(format!(
                        "procedure `{name}` cannot be used as an expression"
                    ))),
                    BuiltinCall::NotBuiltin => {
                        self.call_routine(vars, name, args, true)?.ok_or_else(|| {
                            runtime_error(format!("function `{name}` returned no value"))
                        })
                    }
                };
                if self.terminated {
                    Err(runtime_error("program terminated"))
                } else {
                    result
                }
            }
        }
    }
}
