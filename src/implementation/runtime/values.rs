use super::*;

pub(super) fn compare_simple_values(
    left: &Value,
    right: &Value,
) -> Result<std::cmp::Ordering, RuntimeError> {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => left
            .partial_cmp(right)
            .ok_or_else(|| runtime_error("cannot compare NaN values")),
        (Value::String(left), Value::String(right)) => Ok(left.cmp(right)),
        (Value::Boolean(left), Value::Boolean(right)) => Ok(left.cmp(right)),
        _ => Err(runtime_error(
            "`max` and `min` require two values of the same simple type",
        )),
    }
}

pub(super) fn format_number(values: &[Value]) -> Result<String, RuntimeError> {
    let number = match values.first() {
        Some(Value::Number(number)) => *number,
        _ => return Err(runtime_error("`str` expects a numeric first argument")),
    };
    let width = if let Some(value) = values.get(1) {
        usize::try_from(checked_integer(number_value(value)?, "`str` width")?)
            .ok()
            .filter(|width| *width <= 100_000)
            .ok_or_else(|| runtime_error("`str` width must be between 0 and 100000"))?
    } else {
        0
    };
    let decimals = if let Some(value) = values.get(2) {
        usize::try_from(checked_integer(number_value(value)?, "`str` decimals")?)
            .ok()
            .filter(|decimals| *decimals <= 100)
            .ok_or_else(|| runtime_error("`str` decimals must be between 0 and 100"))?
    } else {
        2
    };
    let fill = if let Some(value) = values.get(3) {
        let text = string_value(value, "`str` fill character")?;
        let mut chars = text.chars();
        let character = chars
            .next()
            .ok_or_else(|| runtime_error("`str` fill character cannot be empty"))?;
        if chars.next().is_some() {
            return Err(runtime_error(
                "`str` fill character must contain one character",
            ));
        }
        character
    } else {
        ' '
    };
    if !number.is_finite() {
        return Err(runtime_error("`str` cannot format a non-finite number"));
    }
    let rendered = format!("{number:.decimals$}");
    if width == 0 || rendered.chars().count() >= width {
        return Ok(rendered);
    }
    Ok(std::iter::repeat_n(fill, width - rendered.chars().count()).collect::<String>() + &rendered)
}

pub(super) fn number_value(value: &Value) -> Result<f64, RuntimeError> {
    match value {
        Value::Number(number) => Ok(*number),
        _ => Err(runtime_error("expected a numeric value")),
    }
}

pub(super) fn make_array(dimensions: &[usize], base: &Value) -> Value {
    if dimensions.len() == 1 {
        Value::Array(vec![base.clone(); dimensions[0]])
    } else {
        Value::Array(
            (0..dimensions[0])
                .map(|_| make_array(&dimensions[1..], base))
                .collect(),
        )
    }
}

pub(super) fn same_kind(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(_), Value::Number(_))
        | (Value::String(_), Value::String(_))
        | (Value::Boolean(_), Value::Boolean(_)) => true,
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(a, b)| same_kind(a, b))
        }
        (Value::Record(left), Value::Record(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|((_, a), (_, b))| same_kind(a, b))
        }
        _ => false,
    }
}

pub(super) fn value_matches_type(value: &Value, type_spec: &TypeSpec) -> bool {
    match (value, type_spec) {
        (Value::Number(_), TypeSpec::Number)
        | (Value::String(_), TypeSpec::String)
        | (Value::Boolean(_), TypeSpec::Boolean) => true,
        (Value::Array(values), TypeSpec::Array(shape, element_type)) => {
            array_matches_type_spec(values, shape, element_type)
        }
        (Value::ArrayLiteral { values, fill }, TypeSpec::Array(shape, element_type)) => {
            array_literal_matches(values, *fill, shape, element_type)
        }
        (Value::Record(values), TypeSpec::Record(fields)) => {
            values.len() == fields.len()
                && values
                    .iter()
                    .zip(fields)
                    .all(|((_, value), (_, expected))| value_matches_type(value, expected))
        }
        (
            Value::ArrayLiteral {
                values,
                fill: false,
            },
            TypeSpec::Record(fields),
        ) => {
            values.len() == fields.len()
                && values
                    .iter()
                    .zip(fields)
                    .all(|(value, (_, expected))| value_matches_type(value, expected))
        }
        _ => false,
    }
}

pub(super) fn array_matches_type_spec(
    values: &[Value],
    shape: &[Option<usize>],
    element_type: &TypeSpec,
) -> bool {
    if shape.is_empty() || shape[0].is_some_and(|expected| values.len() != expected) {
        return false;
    }
    if shape.len() == 1 {
        values
            .iter()
            .all(|item| value_matches_type(item, element_type))
    } else {
        let nested_type = TypeSpec::Array(shape[1..].to_vec(), Box::new(element_type.clone()));
        values
            .iter()
            .all(|item| value_matches_type(item, &nested_type))
    }
}

pub(super) fn array_literal_matches(
    values: &[Value],
    fill: bool,
    shape: &[Option<usize>],
    element_type: &TypeSpec,
) -> bool {
    let Some(expected_length) = shape.first().copied() else {
        return false;
    };
    match expected_length {
        Some(length) if fill && values.len() <= length => {}
        Some(length) if !fill && values.len() == length => {}
        None if !fill => {}
        _ => return false,
    }
    let item_type = if shape.len() == 1 {
        element_type.clone()
    } else {
        TypeSpec::Array(shape[1..].to_vec(), Box::new(element_type.clone()))
    };
    values
        .iter()
        .all(|value| value_matches_type(value, &item_type))
}

pub(super) fn coerce_like(expected: &Value, replacement: Value) -> Result<Value, RuntimeError> {
    match (expected, replacement) {
        (
            Value::Record(fields),
            Value::ArrayLiteral {
                values,
                fill: false,
            },
        ) => {
            if fields.len() != values.len() {
                return Err(runtime_error(
                    "record literal has the wrong number of fields",
                ));
            }
            let mut result = Vec::with_capacity(fields.len());
            for ((name, expected), value) in fields.iter().zip(values) {
                result.push((name.clone(), coerce_like(expected, value)?));
            }
            Ok(Value::Record(result))
        }
        (Value::Record(fields), Value::Record(values)) => {
            if fields.len() != values.len() {
                return Err(runtime_error("record value has the wrong number of fields"));
            }
            let mut result = Vec::with_capacity(fields.len());
            for ((name, expected), (_, value)) in fields.iter().zip(values) {
                result.push((name.clone(), coerce_like(expected, value)?));
            }
            Ok(Value::Record(result))
        }
        (Value::Array(items), Value::ArrayLiteral { values, fill }) => {
            if items.is_empty() {
                if fill {
                    return Err(runtime_error(
                        "array fill marker requires an allocated array size",
                    ));
                }
                return Ok(Value::Array(values));
            }
            if values.len() > items.len() || !fill && items.len() != values.len() {
                return Err(runtime_error(
                    "array literal does not match the declared array",
                ));
            }
            let mut result = Vec::with_capacity(items.len());
            for index in 0..items.len() {
                if let Some(value) = values.get(index) {
                    result.push(coerce_like(&items[index], value.clone())?);
                } else {
                    result.push(default_like(&items[index]));
                }
            }
            Ok(Value::Array(result))
        }
        (Value::Array(items), Value::Array(values)) => {
            if items.is_empty() {
                return Ok(Value::Array(values));
            }
            if items.len() != values.len() {
                return Err(runtime_error(
                    "array value does not match the declared array",
                ));
            }
            items
                .iter()
                .zip(values)
                .map(|(expected, replacement)| coerce_like(expected, replacement))
                .collect::<Result<Vec<_>, _>>()
                .map(Value::Array)
        }
        (expected, replacement) if same_kind(expected, &replacement) => Ok(replacement),
        _ => Err(runtime_error("value does not match the declared type")),
    }
}

pub(super) fn default_like(value: &Value) -> Value {
    match value {
        Value::Number(_) => Value::Number(0.0),
        Value::String(_) => Value::String(String::new()),
        Value::Boolean(_) => Value::Boolean(false),
        Value::Array(values) => Value::Array(values.iter().map(default_like).collect()),
        Value::Record(fields) => Value::Record(
            fields
                .iter()
                .map(|(name, value)| (name.clone(), default_like(value)))
                .collect(),
        ),
        Value::ArrayLiteral { values, fill } => Value::ArrayLiteral {
            values: values.iter().map(default_like).collect(),
            fill: *fill,
        },
    }
}

pub(super) fn record_field<'a>(value: &'a Value, field: &str) -> Option<&'a Value> {
    let Value::Record(fields) = value else {
        return None;
    };
    fields
        .iter()
        .find(|(name, _)| name == field)
        .map(|(_, value)| value)
}

pub(super) fn indexed_value(value: Value, index: usize) -> Result<Value, RuntimeError> {
    match value {
        Value::Array(items) => items
            .get(index - 1)
            .cloned()
            .ok_or_else(|| runtime_error(format!("array index {index} out of bounds"))),
        Value::String(text) => text
            .chars()
            .nth(index - 1)
            .map(|character| Value::String(character.to_string()))
            .ok_or_else(|| runtime_error(format!("string index {index} out of bounds"))),
        _ => Err(runtime_error("value cannot be indexed")),
    }
}

pub(super) fn split_input_fields(source: &str, separator: &str) -> Vec<String> {
    if separator.is_empty() {
        return source
            .chars()
            .map(|character| character.to_string())
            .collect();
    }
    let separator = separator.chars().next().unwrap_or(',');
    let mut fields = Vec::new();
    let (mut start, mut quote) = (0, false);
    for (index, character) in source.char_indices() {
        if character == '"' {
            quote = !quote;
        } else if character == separator && !quote {
            fields.push(source[start..index].trim().to_owned());
            start = index + 1;
        }
    }
    fields.push(source[start..].trim().to_owned());
    fields
}

pub(super) fn format_value(value: &Value, separator: &str, undimensioned_marker: &str) -> String {
    match value {
        Value::Array(values) if values.is_empty() => undimensioned_marker.to_owned(),
        Value::Array(values) => values
            .iter()
            .map(|value| format_value(value, separator, undimensioned_marker))
            .collect::<Vec<_>>()
            .join(separator),
        Value::ArrayLiteral { values, .. } => values
            .iter()
            .map(|value| format_value(value, separator, undimensioned_marker))
            .collect::<Vec<_>>()
            .join(separator),
        Value::Record(fields) => fields
            .iter()
            .map(|(_, value)| format_value(value, separator, undimensioned_marker))
            .collect::<Vec<_>>()
            .join(separator),
        value => value.to_string(),
    }
}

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

pub(super) fn parse_input_value(
    expected: &Value,
    fields: &[String],
    field_at: &mut usize,
) -> Result<Value, RuntimeError> {
    match expected {
        Value::Array(values) => Ok(Value::Array(
            values
                .iter()
                .map(|expected| parse_input_value(expected, fields, field_at))
                .collect::<Result<Vec<_>, _>>()?,
        )),
        Value::Record(record_fields) => Ok(Value::Record(
            record_fields
                .iter()
                .map(|(name, expected)| {
                    parse_input_value(expected, fields, field_at).map(|value| (name.clone(), value))
                })
                .collect::<Result<Vec<_>, _>>()?,
        )),
        scalar => {
            let field = fields
                .get(*field_at)
                .ok_or_else(|| runtime_error("not enough input fields for `leer`"))?;
            *field_at += 1;
            match scalar {
                Value::Number(_) => field
                    .parse()
                    .map(Value::Number)
                    .map_err(|_| runtime_error("numeric input expected")),
                Value::String(_) => {
                    let text = field
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                        .unwrap_or(field);
                    Ok(Value::String(text.to_owned()))
                }
                Value::Boolean(_) => match field.as_str() {
                    "true" | "verdadero" => Ok(Value::Boolean(true)),
                    "false" | "falso" => Ok(Value::Boolean(false)),
                    _ => Err(runtime_error("boolean input expected")),
                },
                Value::Array(_) | Value::Record(_) | Value::ArrayLiteral { .. } => unreachable!(),
            }
        }
    }
}

pub(super) fn set_nested(
    value: &mut Value,
    indices: &[usize],
    replacement: Value,
) -> Result<(), RuntimeError> {
    if indices.is_empty() {
        return Err(runtime_error("array index expected"));
    }
    if let Value::String(text) = value {
        if indices.len() != 1 {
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
        *text = replace_string_character(text, indices[0], character)
            .ok_or_else(|| runtime_error("string index out of bounds"))?;
        return Ok(());
    }
    let Value::Array(items) = value else {
        return Err(runtime_error("too many array indices"));
    };
    let position = indices[0];
    let slot = items
        .get_mut(position - 1)
        .ok_or_else(|| runtime_error(format!("array index {position} out of bounds")))?;
    if indices.len() == 1 {
        *slot = coerce_like(slot, replacement)?;
        Ok(())
    } else {
        set_nested(slot, &indices[1..], replacement)
    }
}

pub(super) fn set_nested_unchecked(
    value: &mut Value,
    indices: &[usize],
    replacement: Value,
) -> Result<(), RuntimeError> {
    if indices.is_empty() {
        return Err(runtime_error("array index expected"));
    }
    let Value::Array(items) = value else {
        return Err(runtime_error("too many array indices"));
    };
    let position = indices[0];
    let slot = items
        .get_mut(position - 1)
        .ok_or_else(|| runtime_error(format!("array index {position} out of bounds")))?;
    if indices.len() == 1 {
        *slot = replacement;
        Ok(())
    } else {
        set_nested_unchecked(slot, &indices[1..], replacement)
    }
}
