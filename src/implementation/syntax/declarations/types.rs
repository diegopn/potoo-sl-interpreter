use super::*;

pub(in crate::implementation::syntax) fn build_array(
    dims: &[Option<usize>],
    base: &Value,
) -> Value {
    let Some(size) = dims[0] else {
        return Value::Array(Vec::new());
    };
    if dims.len() == 1 {
        Value::Array(vec![base.clone(); size])
    } else {
        Value::Array((0..size).map(|_| build_array(&dims[1..], base)).collect())
    }
}

pub(in crate::implementation::syntax) fn initial_value_from_spec(type_spec: &TypeSpec) -> Value {
    match type_spec {
        TypeSpec::Number => Value::Number(0.0),
        TypeSpec::String => Value::String(String::new()),
        TypeSpec::Boolean => Value::Boolean(false),
        TypeSpec::Array(shape, element) => build_array(shape, &initial_value_from_spec(element)),
        TypeSpec::Record(fields) => Value::Record(
            fields
                .iter()
                .map(|(name, field_type)| (name.clone(), initial_value_from_spec(field_type)))
                .collect(),
        ),
    }
}

pub(in crate::implementation::syntax) fn is_identifier_continue(character: char) -> bool {
    is_identifier_start(character) || character.is_ascii_digit()
}

pub(in crate::implementation::syntax) fn is_identifier_start(character: char) -> bool {
    character.is_ascii_alphabetic() || character == '_' || character == 'ñ' || character == 'Ñ'
}

pub(in crate::implementation::syntax) fn is_reserved_word(name: &str) -> bool {
    matches!(
        name,
        "and"
            | "archivo"
            | "caso"
            | "const"
            | "constantes"
            | "desde"
            | "eval"
            | "falso"
            | "false"
            | "fin"
            | "hasta"
            | "inicio"
            | "lib"
            | "libext"
            | "matriz"
            | "mientras"
            | "not"
            | "no"
            | "or"
            | "o"
            | "paso"
            | "subrutina"
            | "programa"
            | "ref"
            | "registro"
            | "repetir"
            | "retorna"
            | "si"
            | "sino"
            | "TRUE"
            | "FALSE"
            | "SI"
            | "NO"
            | "tipos"
            | "true"
            | "var"
            | "variables"
            | "verdadero"
            | "vector"
            | "y"
    )
}

pub(in crate::implementation::syntax) fn parse_shape(source: &str) -> Option<Vec<Option<usize>>> {
    let shape: Vec<Option<usize>> = source
        .split(',')
        .map(|part| {
            let value = part.trim();
            if value == "*" {
                Some(None)
            } else {
                value.parse().ok().map(Some)
            }
        })
        .collect::<Option<Vec<_>>>()?;
    if shape.is_empty() || shape.iter().any(|n| *n == Some(0)) {
        None
    } else {
        Some(shape)
    }
}

pub(in crate::implementation::syntax) fn parse_type_spec(
    lines: &[(usize, String)],
    cursor: &mut usize,
    source: &str,
    aliases: &HashMap<String, TypeSpec>,
) -> Result<TypeSpec, Diagnostic> {
    let text = source.trim();
    if text == "numerico" || text == "numeric" {
        return Ok(TypeSpec::Number);
    }
    if text == "cadena" || text == "string" {
        return Ok(TypeSpec::String);
    }
    if text == "logico" || text == "booleano" || text == "boolean" {
        return Ok(TypeSpec::Boolean);
    }
    if text.starts_with("vector ") || text.starts_with("matriz ") {
        let rest = &text[7..];
        let type_line = lines.get(cursor.saturating_sub(1)).map_or(1, |line| line.0);
        let open = rest
            .find('[')
            .ok_or_else(|| diagnostic(type_line, 1, "array type needs dimensions"))?;
        let close = rest[open + 1..]
            .find(']')
            .map(|index| index + open + 1)
            .ok_or_else(|| diagnostic(type_line, 1, "array type is missing a closing bracket"))?;
        let shape = parse_shape(&rest[open + 1..close])
            .ok_or_else(|| diagnostic(type_line, 1, "invalid array dimensions"))?;
        if text.starts_with("vector ") && shape.len() != 1 {
            return Err(diagnostic(
                type_line,
                1,
                "a vector has exactly one dimension",
            ));
        }
        let element = parse_type_spec(lines, cursor, rest[close + 1..].trim(), aliases)?;
        return Ok(TypeSpec::Array(shape, Box::new(element)));
    }
    if text == "registro" || text.starts_with("registro ") {
        if !text.contains('{') {
            let Some((line, opening)) = lines.get(*cursor) else {
                return Err(diagnostic(1, 1, "record type is missing an opening brace"));
            };
            if opening != "{" {
                return Err(diagnostic(
                    *line,
                    1,
                    "record type is missing an opening brace",
                ));
            }
            *cursor += 1;
        }
        let mut fields = Vec::new();
        let mut names = HashSet::new();
        loop {
            let Some((line, declaration)) = lines.get(*cursor) else {
                return Err(diagnostic(1, 1, "record type is missing a closing brace"));
            };
            if declaration == "}" {
                *cursor += 1;
                break;
            }
            let Some((field_names, field_type)) = declaration.split_once(':') else {
                return Err(diagnostic(
                    *line,
                    1,
                    "expected field name and type in record",
                ));
            };
            let field_names: Vec<_> = field_names.split(',').map(str::trim).collect();
            let field_line = *line;
            *cursor += 1;
            let field_spec = parse_type_spec(lines, cursor, field_type.trim(), aliases)?;
            for name in field_names {
                if !valid_identifier(name) {
                    return Err(diagnostic(
                        field_line,
                        1,
                        format!("invalid record field '{name}'"),
                    ));
                }
                if !names.insert(name.to_owned()) {
                    return Err(diagnostic(
                        field_line,
                        1,
                        format!("duplicate record field '{name}'"),
                    ));
                }
                fields.push((name.to_owned(), field_spec.clone()));
            }
        }
        if fields.is_empty() {
            return Err(diagnostic(
                lines.get(cursor.saturating_sub(1)).map_or(1, |line| line.0),
                1,
                "a record must contain at least one field",
            ));
        }
        return Ok(TypeSpec::Record(fields));
    }
    aliases.get(text).cloned().ok_or_else(|| {
        let line = lines.get(cursor.saturating_sub(1)).map_or(1, |item| item.0);
        diagnostic(line, 1, format!("unknown or unsupported SL type '{text}'"))
    })
}

pub(in crate::implementation::syntax) fn valid_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(is_identifier_start)
        && name.chars().count() <= 32
        && chars.all(is_identifier_continue)
        && !is_reserved_word(name)
}
