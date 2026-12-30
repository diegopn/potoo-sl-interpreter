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

fn rounded_decimal(number: f64, decimals: usize) -> String {
    let text = number.abs().to_string();
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut digits: Vec<u8> = whole
        .bytes()
        .chain(fraction.bytes().take(decimals))
        .collect();
    digits.resize(whole.len() + decimals, b'0');
    if fraction
        .as_bytes()
        .get(decimals)
        .is_some_and(|digit| *digit >= b'5')
    {
        let mut carry = true;
        for digit in digits.iter_mut().rev() {
            if *digit == b'9' {
                *digit = b'0';
            } else {
                *digit += 1;
                carry = false;
                break;
            }
        }
        if carry {
            digits.insert(0, b'1');
        }
    }
    let mut result = String::new();
    if number.is_sign_negative() {
        result.push('-');
    }
    let split = digits.len() - decimals;
    for (index, digit) in digits.into_iter().enumerate() {
        if decimals > 0 && index == split {
            result.push('.');
        }
        result.push(char::from(digit));
    }
    result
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
    let rendered = rounded_decimal(number, decimals);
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
                } else if fill && let Some(last) = values.last() {
                    result.push(coerce_like(&items[index], last.clone())?);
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
        let mut fields = Vec::new();
        let mut characters = source.chars().peekable();
        while let Some(character) = characters.next() {
            if character == '\r' && characters.peek() == Some(&'\n') {
                characters.next();
                fields.push("\n".to_owned());
            } else {
                fields.push(character.to_string());
            }
        }
        return fields;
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
                Value::Boolean(_) => {
                    if field.eq_ignore_ascii_case("TRUE") || field.eq_ignore_ascii_case("SI") {
                        Ok(Value::Boolean(true))
                    } else if field.eq_ignore_ascii_case("FALSE")
                        || field.eq_ignore_ascii_case("NO")
                    {
                        Ok(Value::Boolean(false))
                    } else {
                        Err(runtime_error(
                            "boolean input expected (TRUE, SI, FALSE, or NO)",
                        ))
                    }
                }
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

pub(super) fn coerce_to_spec(spec: &TypeSpec, value: Value) -> Result<Value, RuntimeError> {
    match (spec, value) {
        (TypeSpec::Number, value @ Value::Number(_))
        | (TypeSpec::String, value @ Value::String(_))
        | (TypeSpec::Boolean, value @ Value::Boolean(_)) => Ok(value),
        (
            TypeSpec::Record(fields),
            Value::ArrayLiteral {
                values,
                fill: false,
            },
        ) if fields.len() == values.len() => {
            let fields = fields
                .iter()
                .zip(values)
                .map(|((name, spec), value)| {
                    coerce_to_spec(spec, value).map(|value| (name.clone(), value))
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Value::Record(fields))
        }
        (TypeSpec::Record(fields), Value::Record(values)) if fields.len() == values.len() => {
            let fields = fields
                .iter()
                .zip(values)
                .map(|((name, spec), (_, value))| {
                    coerce_to_spec(spec, value).map(|value| (name.clone(), value))
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Value::Record(fields))
        }
        (TypeSpec::Array(shape, element), value) if !shape.is_empty() => {
            let (mut values, fill) = match value {
                Value::Array(values) => (values, false),
                Value::ArrayLiteral { values, fill } => (values, fill),
                _ => {
                    return Err(runtime_error(
                        "value does not match the declared array type",
                    ));
                }
            };
            let length = match shape[0] {
                Some(length) if fill && !values.is_empty() && values.len() <= length => length,
                Some(length) if !fill && values.len() == length => length,
                None if !fill => values.len(),
                _ => {
                    return Err(runtime_error(
                        "array value does not match the declared shape",
                    ));
                }
            };
            let item = if shape.len() == 1 {
                (**element).clone()
            } else {
                TypeSpec::Array(shape[1..].to_vec(), element.clone())
            };
            if fill {
                let last = values.last().unwrap().clone();
                values
                    .try_reserve(length - values.len())
                    .map_err(|_| runtime_error("cannot allocate array"))?;
                values.resize(length, last);
            }
            let values = values
                .into_iter()
                .map(|value| coerce_to_spec(&item, value))
                .collect::<Result<Vec<_>, _>>()?;
            let result = Value::Array(values);
            value_bytes(&result).map_err(runtime_error)?;
            Ok(result)
        }
        _ => Err(runtime_error("value does not match the declared type")),
    }
}
