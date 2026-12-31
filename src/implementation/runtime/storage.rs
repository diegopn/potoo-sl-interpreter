use super::*;

impl<H: Host> Runtime<'_, '_, H> {
    pub(super) fn resolve_target(
        &mut self,
        vars: &mut HashMap<String, Value>,
        target: &Target,
    ) -> Result<Target, RuntimeError> {
        let indices = |runtime: &mut Self, vars: &mut HashMap<String, Value>, indices: &[Expr]| {
            indices
                .iter()
                .map(|index| {
                    runtime
                        .evaluate(vars, index)
                        .and_then(number)
                        .and_then(|index| checked_integer(index, "index"))
                        .map(|index| Expr::Number(index as f64))
                })
                .collect::<Result<Vec<_>, _>>()
        };
        match target {
            Target::Variable(name) => Ok(self
                .bindings
                .last()
                .and_then(|scope| scope.get(name))
                .map_or_else(|| target.clone(), |binding| binding.target.clone())),
            Target::Index(name, subscripts) => {
                let base = self.resolve_target(vars, &Target::Variable(name.clone()))?;
                let subscripts = indices(self, vars, subscripts)?;
                Ok(match base {
                    Target::Variable(name) => Target::Index(name, subscripts),
                    base => Target::NestedIndex(Box::new(base), subscripts),
                })
            }
            Target::Field(base, name) => Ok(Target::Field(
                Box::new(self.resolve_target(vars, base)?),
                name.clone(),
            )),
            Target::NestedIndex(base, subscripts) => {
                let base = self.resolve_target(vars, base)?;
                let subscripts = indices(self, vars, subscripts)?;
                Ok(Target::NestedIndex(Box::new(base), subscripts))
            }
        }
    }

    pub(super) fn target_value(
        &mut self,
        vars: &mut HashMap<String, Value>,
        target: &Target,
    ) -> Result<Value, RuntimeError> {
        let target = self.resolve_target(vars, target)?;
        self.read_target(vars, &target)
    }

    pub(super) fn read_target(
        &mut self,
        vars: &mut HashMap<String, Value>,
        target: &Target,
    ) -> Result<Value, RuntimeError> {
        match target {
            Target::Variable(name) => vars
                .get(name)
                .cloned()
                .ok_or_else(|| runtime_error(format!("undefined variable `{name}`"))),
            Target::Index(name, indices) => {
                // Resolved indices have no side effects. Read array elements by reference.
                if let Some(value @ Value::Array(_)) = vars.get(name) {
                    let mut element = value;
                    let mut resolved = true;
                    for index in indices {
                        let Expr::Number(number) = index else {
                            resolved = false;
                            break;
                        };
                        let position = to_index(*number)?;
                        let Value::Array(items) = element else {
                            resolved = false;
                            break;
                        };
                        element = items.get(position - 1).ok_or_else(|| {
                            runtime_error(format!("array index {position} out of bounds"))
                        })?;
                    }
                    if resolved {
                        return Ok(element.clone());
                    }
                }
                let value = vars
                    .get(name)
                    .cloned()
                    .ok_or_else(|| runtime_error(format!("undefined variable `{name}`")))?;
                if let Value::String(text) = value {
                    if indices.len() != 1 {
                        return Err(runtime_error("a string index takes one position"));
                    }
                    let index = number(self.evaluate(vars, &indices[0])?)?;
                    return Ok(Value::String(string_at(&text, index)?));
                }
                let mut value = value;
                for expr in indices {
                    let index = to_index(number(self.evaluate(vars, expr)?)?)?;
                    let Value::Array(items) = value else {
                        return Err(runtime_error("too many array indices"));
                    };
                    value = items.get(index - 1).cloned().ok_or_else(|| {
                        runtime_error(format!("array index {index} out of bounds"))
                    })?;
                }
                Ok(value)
            }
            Target::Field(base, field) => {
                let value = self.read_target(vars, base)?;
                record_field(&value, field)
                    .cloned()
                    .ok_or_else(|| runtime_error(format!("unknown record field '{field}'")))
            }
            Target::NestedIndex(base, indices) => {
                let mut value = self.read_target(vars, base)?;
                for expression in indices {
                    let index = number(self.evaluate(vars, expression)?)?;
                    value = match value {
                        Value::String(text) => Value::String(string_at(&text, index)?),
                        value => indexed_value(value, to_index(index)?)?,
                    };
                }
                Ok(value)
            }
        }
    }

    pub(super) fn assign(
        &mut self,
        vars: &mut HashMap<String, Value>,
        target: &Target,
        replacement: Value,
    ) -> Result<(), RuntimeError> {
        self.reject_constant_write(target)?;
        let name =
            target_root_name(target).ok_or_else(|| runtime_error("invalid assignment target"))?;
        let spec = self
            .type_scopes
            .last()
            .and_then(|scope| scope.get(name))
            .or_else(|| self.global_types.get(name))
            .ok_or_else(|| runtime_error(format!("undefined variable `{name}`")))?;
        let replacement = if matches!(target, Target::Variable(_)) {
            coerce_to_spec(spec, replacement)?
        } else {
            let types = HashMap::from([(name.to_owned(), spec.clone())]);
            let spec = type_of_target(target, &types)
                .ok_or_else(|| runtime_error("invalid assignment target"))?;
            coerce_to_spec(&spec, replacement)?
        };
        let target = self.resolve_target(vars, target)?;
        self.write_resolved(vars, &target, replacement)
    }

    pub(super) fn write_resolved(
        &mut self,
        vars: &mut HashMap<String, Value>,
        target: &Target,
        value: Value,
    ) -> Result<(), RuntimeError> {
        self.check_write_budget(vars, target, &value)?;
        if matches!(
            value,
            Value::Array(_) | Value::Record(_) | Value::ArrayLiteral { .. }
        ) {
            self.write_dimensioned(vars, target, value)
        } else {
            self.assign_scalar(vars, target, value)
        }
    }

    pub(super) fn check_write_budget(
        &mut self,
        vars: &mut HashMap<String, Value>,
        target: &Target,
        value: &Value,
    ) -> Result<(), RuntimeError> {
        if matches!(
            value,
            Value::String(_) | Value::Array(_) | Value::Record(_) | Value::ArrayLiteral { .. }
        ) {
            let previous = self.read_target(vars, target)?;
            let occupied = vars
                .values()
                .try_fold(0usize, |total, value| {
                    total
                        .checked_add(value_bytes(value)?)
                        .ok_or_else(|| "memory accounting overflow".to_owned())
                })
                .map_err(runtime_error)?;
            let previous = value_bytes(&previous).map_err(runtime_error)?;
            let replacement = value_bytes(&value).map_err(runtime_error)?;
            if occupied
                .saturating_sub(previous)
                .checked_add(replacement)
                .is_none_or(|total| total > crate::implementation::memory::MAX_VALUE_BYTES)
            {
                return Err(runtime_error(
                    "program values exceed the 32 MiB allocation limit",
                ));
            }
        }
        Ok(())
    }

    pub(super) fn assign_scalar(
        &mut self,
        vars: &mut HashMap<String, Value>,
        target: &Target,
        replacement: Value,
    ) -> Result<(), RuntimeError> {
        match target {
            Target::Variable(name) => {
                let current = vars
                    .get_mut(name)
                    .ok_or_else(|| runtime_error(format!("undefined variable `{name}`")))?;
                *current = coerce_like(current, replacement)?;
                Ok(())
            }
            Target::Index(name, indices) => {
                if let Some(Value::String(text)) = vars.get(name) {
                    let text = text.clone();
                    if indices.len() != 1 {
                        return Err(runtime_error("a string index takes one position"));
                    }
                    let index = number(self.evaluate(vars, &indices[0])?)?;
                    let Value::String(replacement) = replacement else {
                        return Err(runtime_error("a string index accepts a character string"));
                    };
                    let mut chars = replacement.chars();
                    let Some(character) = chars.next() else {
                        return Err(runtime_error("a string index needs one character"));
                    };
                    if chars.next().is_some() {
                        return Err(runtime_error("a string index needs one character"));
                    }
                    if let Some(position) = string_position(index)? {
                        if let Some(updated) = replace_string_character(&text, position, character)
                        {
                            vars.insert(name.clone(), Value::String(updated));
                        }
                    }
                    return Ok(());
                }
                let index_values = indices
                    .iter()
                    .map(|expr| {
                        self.evaluate(vars, expr)
                            .and_then(number)
                            .and_then(to_index)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let array = vars
                    .get_mut(name)
                    .ok_or_else(|| runtime_error(format!("undefined array `{name}`")))?;
                set_nested(array, &index_values, replacement)
            }
            Target::Field(base, field) => {
                let mut parent = self.read_target(vars, base)?;
                let Value::Record(fields) = &mut parent else {
                    return Err(runtime_error("field access requires a record"));
                };
                let position = fields
                    .iter()
                    .position(|(name, _)| name == field)
                    .ok_or_else(|| runtime_error(format!("unknown record field '{field}'")))?;
                let current = fields[position].1.clone();
                fields[position].1 = coerce_like(&current, replacement)?;
                self.assign_scalar(vars, base, parent)
            }
            Target::NestedIndex(base, indices) => {
                let mut parent = self.read_target(vars, base)?;
                if let Value::String(text) = &mut parent {
                    if indices.len() != 1 {
                        return Err(runtime_error("a string index takes one position"));
                    }
                    let index = number(self.evaluate(vars, &indices[0])?)?;
                    replace_string_at(text, index, replacement)?;
                    return self.assign_scalar(vars, base, parent);
                }
                let positions = indices
                    .iter()
                    .map(|expression| {
                        self.evaluate(vars, expression)
                            .and_then(number)
                            .and_then(to_index)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                set_nested(&mut parent, &positions, replacement)?;
                self.assign_scalar(vars, base, parent)
            }
        }
    }

    pub(super) fn write_dimensioned(
        &mut self,
        vars: &mut HashMap<String, Value>,
        target: &Target,
        replacement: Value,
    ) -> Result<(), RuntimeError> {
        match target {
            Target::Variable(name) => {
                if !vars.contains_key(name) {
                    return Err(runtime_error(format!("undefined variable '{name}'")));
                }
                vars.insert(name.clone(), replacement);
                Ok(())
            }
            Target::Field(base, field) => {
                let mut parent = self.read_target(vars, base)?;
                let Value::Record(fields) = &mut parent else {
                    return Err(runtime_error("field access requires a record"));
                };
                let position = fields
                    .iter()
                    .position(|(name, _)| name == field)
                    .ok_or_else(|| runtime_error(format!("unknown record field '{field}'")))?;
                fields[position].1 = replacement;
                self.write_dimensioned(vars, base, parent)
            }
            Target::Index(name, indices) => {
                let positions = indices
                    .iter()
                    .map(|expression| {
                        self.evaluate(vars, expression)
                            .and_then(number)
                            .and_then(to_index)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let root = vars
                    .get_mut(name)
                    .ok_or_else(|| runtime_error(format!("undefined variable '{name}'")))?;
                set_nested_unchecked(root, &positions, replacement)
            }
            Target::NestedIndex(base, indices) => {
                let positions = indices
                    .iter()
                    .map(|expression| {
                        self.evaluate(vars, expression)
                            .and_then(number)
                            .and_then(to_index)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let mut parent = self.read_target(vars, base)?;
                set_nested_unchecked(&mut parent, &positions, replacement)?;
                self.write_dimensioned(vars, base, parent)
            }
        }
    }
}
