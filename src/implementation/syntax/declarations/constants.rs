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
            if matches!(operator, Op::And)
                && !boolean(left.clone()).map_err(|error| error.message)?
            {
                return Ok(Value::Boolean(false));
            }
            if matches!(operator, Op::Or) && boolean(left.clone()).map_err(|error| error.message)? {
                return Ok(Value::Boolean(true));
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
