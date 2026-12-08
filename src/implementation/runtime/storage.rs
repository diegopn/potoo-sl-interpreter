use super::*;

impl<H: Host> Runtime<'_, '_, H> {
    pub(super) fn target_value(
        &mut self,
        vars: &mut HashMap<String, Value>,
        target: &Target,
    ) -> Result<Value, RuntimeError> {
        if let Some(aliased) = self.aliased_target(target) {
            return self.target_value(vars, &aliased);
        }
        match target {
            Target::Variable(name) => vars
                .get(name)
                .cloned()
                .ok_or_else(|| runtime_error(format!("undefined variable `{name}`"))),
            Target::Index(name, indices) => {
                let value = vars
                    .get(name)
                    .cloned()
                    .ok_or_else(|| runtime_error(format!("undefined variable `{name}`")))?;
                if let Value::String(text) = value {
                    if indices.len() != 1 {
                        return Err(runtime_error("a string index takes one position"));
                    }
                    let index = to_index(number(self.evaluate(vars, &indices[0])?)?)?;
                    let character = text.chars().nth(index - 1).ok_or_else(|| {
                        runtime_error(format!("string index {index} out of bounds"))
                    })?;
                    return Ok(Value::String(character.to_string()));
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
                let value = self.target_value(vars, base)?;
                record_field(&value, field)
                    .cloned()
                    .ok_or_else(|| runtime_error(format!("unknown record field '{field}'")))
            }
            Target::NestedIndex(base, indices) => {
                let mut value = self.target_value(vars, base)?;
                for expression in indices {
                    let index = to_index(number(self.evaluate(vars, expression)?)?)?;
                    value = indexed_value(value, index)?;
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
        if let Some(aliased) = self.aliased_target(target) {
            return self.assign(vars, &aliased, replacement);
        }
        self.reject_constant_write(target)?;
        match target {
            Target::Variable(name) => {
                let current = vars
                    .get(name)
                    .cloned()
                    .ok_or_else(|| runtime_error(format!("undefined variable `{name}`")))?;
                vars.insert(name.clone(), coerce_like(&current, replacement)?);
                Ok(())
            }
            Target::Index(name, indices) => {
                let index_values = indices
                    .iter()
                    .map(|expr| {
                        self.evaluate(vars, expr)
                            .and_then(number)
                            .and_then(to_index)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if let Some(Value::String(text)) = vars.get(name).cloned() {
                    if index_values.len() != 1 {
                        return Err(runtime_error("a string index takes one position"));
                    }
                    let Value::String(replacement) = replacement else {
                        return Err(runtime_error("a string index accepts a character string"));
                    };
                    let mut replacement_chars = replacement.chars();
                    let Some(character) = replacement_chars.next() else {
                        return Err(runtime_error("a string index needs one character"));
                    };
                    if replacement_chars.next().is_some() {
                        return Err(runtime_error("a string index needs one character"));
                    }
                    let position = index_values[0];
                    let updated =
                        replace_string_character(&text, position, character).ok_or_else(|| {
                            runtime_error(format!("string index {position} out of bounds"))
                        })?;
                    vars.insert(name.clone(), Value::String(updated));
                    return Ok(());
                }
                let array = vars
                    .get_mut(name)
                    .ok_or_else(|| runtime_error(format!("undefined array `{name}`")))?;
                set_nested(array, &index_values, replacement)
            }
            Target::Field(base, field) => {
                let mut parent = self.target_value(vars, base)?;
                let Value::Record(fields) = &mut parent else {
                    return Err(runtime_error("field access requires a record"));
                };
                let position = fields
                    .iter()
                    .position(|(name, _)| name == field)
                    .ok_or_else(|| runtime_error(format!("unknown record field '{field}'")))?;
                let current = fields[position].1.clone();
                fields[position].1 = coerce_like(&current, replacement)?;
                self.assign(vars, base, parent)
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
                let mut parent = self.target_value(vars, base)?;
                set_nested(&mut parent, &positions, replacement)?;
                self.assign(vars, base, parent)
            }
        }
    }

    pub(super) fn assign_dimensioned(
        &mut self,
        vars: &mut HashMap<String, Value>,
        target: &Target,
        replacement: Value,
    ) -> Result<(), RuntimeError> {
        if let Some(aliased) = self.aliased_target(target) {
            return self.assign_dimensioned(vars, &aliased, replacement);
        }
        self.reject_constant_write(target)?;
        match target {
            Target::Variable(name) => {
                if !vars.contains_key(name) {
                    return Err(runtime_error(format!("undefined variable '{name}'")));
                }
                vars.insert(name.clone(), replacement);
                Ok(())
            }
            Target::Field(base, field) => {
                let mut parent = self.target_value(vars, base)?;
                let Value::Record(fields) = &mut parent else {
                    return Err(runtime_error("field access requires a record"));
                };
                let position = fields
                    .iter()
                    .position(|(name, _)| name == field)
                    .ok_or_else(|| runtime_error(format!("unknown record field '{field}'")))?;
                fields[position].1 = replacement;
                self.assign_dimensioned(vars, base, parent)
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
                let mut parent = self.target_value(vars, base)?;
                set_nested_unchecked(&mut parent, &positions, replacement)?;
                self.assign_dimensioned(vars, base, parent)
            }
        }
    }
}
