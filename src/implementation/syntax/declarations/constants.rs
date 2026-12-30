use super::*;

pub(in crate::implementation::syntax) fn evaluate_constant(
    expression: &Expr,
    values: &HashMap<String, Value>,
    constants: &HashSet<String>,
) -> Result<Value, String> {
    match expression {
        Expr::Number(value) => Ok(Value::Number(*value)),
        Expr::String(value) => Ok(Value::String(value.clone())),
        Expr::Boolean(value) => Ok(Value::Boolean(*value)),
        Expr::Variable(name) if constants.contains(name) => values
            .get(name)
            .cloned()
            .ok_or_else(|| format!("constant `{name}` has no value")),
        Expr::Variable(name) => Err(format!(
            "constant expression cannot read non-constant `{name}`"
        )),
        Expr::Unary(operator, inner) => {
            let value = evaluate_constant(inner, values, constants)?;
            match operator {
                Unary::Negate => number(value)
                    .map(|number| Value::Number(-number))
                    .map_err(|error| error.message),
                Unary::Positive => number(value)
                    .map(Value::Number)
                    .map_err(|error| error.message),
                Unary::Not => boolean(value)
                    .map(|value| Value::Boolean(!value))
                    .map_err(|error| error.message),
            }
        }
        Expr::Binary(left, operator, right) => {
            let left = evaluate_constant(left, values, constants)?;
            if matches!(operator, Op::ShortAnd | Op::ShortOr) {
                let left_value = boolean(left.clone()).map_err(|error| error.message)?;
                if (matches!(operator, Op::ShortAnd) && !left_value)
                    || (matches!(operator, Op::ShortOr) && left_value)
                {
                    if constant_type(right, values, constants)? != TypeSpec::Boolean {
                        return Err("logical operands must be boolean".into());
                    }
                    return Ok(Value::Boolean(left_value));
                }
            }
            let right = evaluate_constant(right, values, constants)?;
            binary(left, *operator, right).map_err(|error| error.message)
        }
        Expr::Index(..)
        | Expr::Field(..)
        | Expr::NestedIndex(..)
        | Expr::ArrayLiteral(..)
        | Expr::Call(..) => Err("constant expression must be a scalar constant expression".into()),
    }
}

// Check skipped operands without evaluating them, including nested expressions.
fn constant_type(
    expression: &Expr,
    values: &HashMap<String, Value>,
    constants: &HashSet<String>,
) -> Result<TypeSpec, String> {
    use TypeSpec::{Boolean, Number, String as Text};
    match expression {
        Expr::Number(_) => Ok(Number),
        Expr::String(_) => Ok(Text),
        Expr::Boolean(_) => Ok(Boolean),
        Expr::Variable(name) if constants.contains(name) => match values.get(name) {
            Some(Value::Number(_)) => Ok(Number),
            Some(Value::String(_)) => Ok(Text),
            Some(Value::Boolean(_)) => Ok(Boolean),
            _ => Err(format!("constant `{name}` has no scalar value")),
        },
        Expr::Variable(name) => Err(format!(
            "constant expression cannot read non-constant `{name}`"
        )),
        Expr::Unary(operator, inner) => {
            let actual = constant_type(inner, values, constants)?;
            let expected = if matches!(operator, Unary::Not) {
                Boolean
            } else {
                Number
            };
            if actual == expected {
                Ok(expected)
            } else {
                Err("invalid unary operand type".into())
            }
        }
        Expr::Binary(left, operator, right) => {
            let left = constant_type(left, values, constants)?;
            let right = constant_type(right, values, constants)?;
            match operator {
                Op::And | Op::Or | Op::ShortAnd | Op::ShortOr
                    if left == Boolean && right == Boolean =>
                {
                    Ok(Boolean)
                }
                Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge if left == right => Ok(Boolean),
                Op::Add if left == Text && right == Text => Ok(Text),
                Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Mod | Op::Pow
                    if left == Number && right == Number =>
                {
                    Ok(Number)
                }
                _ => Err("invalid constant operand types".into()),
            }
        }
        _ => Err("constant expression must be a scalar constant expression".into()),
    }
}

pub(in crate::implementation::syntax) fn parse_constant_declaration(
    source: &str,
    line: usize,
    values: &HashMap<String, Value>,
    constants: &HashSet<String>,
    aliases: &HashMap<String, TypeSpec>,
) -> Result<(String, Value, TypeSpec), Diagnostic> {
    let Some((name, expression_source)) = source.split_once('=') else {
        return Err(diagnostic(
            line,
            1,
            "a constant declaration must use `name = value`",
        ));
    };
    let name = name.trim();
    if !valid_identifier(name) || values.contains_key(name) || aliases.contains_key(name) {
        return Err(diagnostic(
            line,
            1,
            format!("invalid or duplicate constant `{name}`"),
        ));
    }
    let expression_source = expression_source.trim();
    let offset = source
        .find(expression_source)
        .map_or(0, |offset| source[..offset].chars().count());
    let expression = ExprParser::parse(expression_source, line).map_err(|mut error| {
        error.span.column += offset;
        error
    })?;
    let value = evaluate_constant(&expression, values, constants)
        .map_err(|message| diagnostic(line, 1, message))?;
    let type_spec = match &value {
        Value::Number(_) => TypeSpec::Number,
        Value::String(_) => TypeSpec::String,
        Value::Boolean(_) => TypeSpec::Boolean,
        _ => {
            return Err(diagnostic(
                line,
                1,
                "SL constants must have a scalar literal value",
            ));
        }
    };
    Ok((name.to_owned(), value, type_spec))
}

pub(in crate::implementation::syntax) fn split_declaration_initializer(
    source: &str,
) -> (&str, Option<&str>) {
    let mut quote = None;
    let mut escaped = false;
    let mut nesting = 0usize;
    for (index, character) in source.char_indices() {
        if let Some(delimiter) = quote {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == delimiter {
                quote = None;
            }
            continue;
        }
        match character {
            '"' | '\'' => quote = Some(character),
            '[' | '{' | '(' => nesting += 1,
            ']' | '}' | ')' => nesting = nesting.saturating_sub(1),
            '=' if nesting == 0 => {
                return (source[..index].trim(), Some(source[index + 1..].trim()));
            }
            _ => {}
        }
    }
    (source.trim(), None)
}
