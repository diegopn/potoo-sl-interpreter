use super::{TypeSpec, Value};

pub(super) const MAX_VALUE_BYTES: usize = 32 * 1024 * 1024;
pub(super) const MAX_STRING_BYTES: usize = 16 * 1024 * 1024;

fn add(left: usize, right: usize) -> Result<usize, String> {
    left.checked_add(right)
        .filter(|size| *size <= MAX_VALUE_BYTES)
        .ok_or_else(|| "value allocation exceeds the 32 MiB limit".to_owned())
}

fn multiply(left: usize, right: usize) -> Result<usize, String> {
    left.checked_mul(right)
        .filter(|size| *size <= MAX_VALUE_BYTES)
        .ok_or_else(|| "value allocation exceeds the 32 MiB limit".to_owned())
}

pub(super) fn type_bytes(spec: &TypeSpec) -> Result<usize, String> {
    let base = std::mem::size_of::<Value>();
    match spec {
        TypeSpec::Array(shape, element) => {
            let mut size = type_bytes(element)?;
            for dimension in shape.iter().rev() {
                size = match dimension {
                    Some(dimension) => add(base, multiply(size, *dimension)?)?,
                    None => base,
                };
            }
            Ok(size)
        }
        TypeSpec::Record(fields) => fields.iter().try_fold(base, |total, (name, field)| {
            add(add(total, name.len())?, type_bytes(field)?)
        }),
        _ => Ok(base),
    }
}

pub(super) fn value_bytes(value: &Value) -> Result<usize, String> {
    let base = std::mem::size_of::<Value>();
    match value {
        Value::String(text) if text.len() > MAX_STRING_BYTES => {
            Err("string exceeds the 16 MiB limit".into())
        }
        Value::String(text) => add(base, text.len()),
        Value::Array(values) | Value::ArrayLiteral { values, .. } => values
            .iter()
            .try_fold(base, |total, value| add(total, value_bytes(value)?)),
        Value::Record(fields) => fields.iter().try_fold(base, |total, (name, value)| {
            add(add(total, name.len())?, value_bytes(value)?)
        }),
        _ => Ok(base),
    }
}

pub(super) fn array_bytes(dimensions: &[usize], base: &Value) -> Result<usize, String> {
    let mut size = value_bytes(base)?;
    for dimension in dimensions.iter().rev() {
        size = add(std::mem::size_of::<Value>(), multiply(size, *dimension)?)?;
    }
    Ok(size)
}

fn copy_value(value: &Value) -> Result<Value, String> {
    let copy_string = |text: &str| -> Result<String, String> {
        let mut copy = String::new();
        copy.try_reserve_exact(text.len())
            .map_err(|_| "cannot allocate string")?;
        copy.push_str(text);
        Ok(copy)
    };
    match value {
        Value::String(text) => Ok(Value::String(copy_string(text)?)),
        Value::Array(values) | Value::ArrayLiteral { values, .. } => {
            let mut copy = Vec::new();
            copy.try_reserve_exact(values.len())
                .map_err(|_| "cannot allocate array")?;
            for value in values {
                copy.push(copy_value(value)?);
            }
            Ok(if let Value::ArrayLiteral { fill, .. } = value {
                Value::ArrayLiteral {
                    values: copy,
                    fill: *fill,
                }
            } else {
                Value::Array(copy)
            })
        }
        Value::Record(fields) => {
            let mut copy = Vec::new();
            copy.try_reserve_exact(fields.len())
                .map_err(|_| "cannot allocate record")?;
            for (name, value) in fields {
                copy.push((copy_string(name)?, copy_value(value)?));
            }
            Ok(Value::Record(copy))
        }
        _ => Ok(value.clone()),
    }
}

pub(super) fn make_array(dimensions: &[usize], base: &Value) -> Result<Value, String> {
    fn allocate(dimensions: &[usize], base: &Value) -> Result<Value, String> {
        let Some((&size, rest)) = dimensions.split_first() else {
            return copy_value(base);
        };
        let mut values = Vec::new();
        values
            .try_reserve_exact(size)
            .map_err(|_| "cannot allocate array")?;
        for _ in 0..size {
            values.push(allocate(rest, base)?);
        }
        Ok(Value::Array(values))
    }
    if dimensions.is_empty() || dimensions.contains(&0) {
        return Err("array dimensions must be positive".into());
    }
    array_bytes(dimensions, base)?;
    allocate(dimensions, base)
}

pub(super) fn initial_value(spec: &TypeSpec) -> Result<Value, String> {
    match spec {
        TypeSpec::Number => Ok(Value::Number(0.0)),
        TypeSpec::String => Ok(Value::String(String::new())),
        TypeSpec::Boolean => Ok(Value::Boolean(false)),
        TypeSpec::Array(shape, element) => {
            let Some(dimensions) = shape.iter().copied().collect::<Option<Vec<_>>>() else {
                return Ok(Value::Array(Vec::new()));
            };
            make_array(&dimensions, &initial_value(element)?)
        }
        TypeSpec::Record(fields) => {
            let mut values = Vec::new();
            values
                .try_reserve_exact(fields.len())
                .map_err(|_| "cannot allocate record")?;
            for (name, spec) in fields {
                values.push((name.clone(), initial_value(spec)?));
            }
            let value = Value::Record(values);
            value_bytes(&value)?;
            Ok(value)
        }
    }
}
