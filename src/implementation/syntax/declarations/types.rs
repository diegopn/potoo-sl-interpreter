use super::*;

pub(in crate::implementation::syntax) fn initial_value_from_spec(
    type_spec: &TypeSpec,
    line: usize,
) -> Result<Value, Diagnostic> {
    initial_value(type_spec).map_err(|message| diagnostic(line, 1, message))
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
    )
}

fn parse_shape(
    source: &str,
    line: usize,
    values: &HashMap<String, Value>,
    constants: &HashSet<String>,
) -> Result<Vec<Option<usize>>, Diagnostic> {
    let mut shape = Vec::new();
    let mut fixed = false;
    for part in split_top_level(source, ',') {
        let part = part.trim();
        if part == "*" {
            if fixed {
                return Err(diagnostic(
                    line,
                    1,
                    "an open dimension cannot follow a fixed dimension",
                ));
            }
            shape.push(None);
        } else {
            let offset = source
                .find(part)
                .map_or(0, |offset| source[..offset].chars().count());
            let expression = ExprParser::parse(part, line).map_err(|mut error| {
                error.span.column += offset;
                error
            })?;
            let value = evaluate_constant(&expression, values, constants)
                .map_err(|message| diagnostic(line, 1, message))?;
            let Value::Number(number) = value else {
                return Err(diagnostic(line, 1, "array dimension must be numeric"));
            };
            if !number.is_finite()
                || number.fract() != 0.0
                || number < 1.0
                || number >= usize::MAX as f64
            {
                return Err(diagnostic(
                    line,
                    1,
                    "array dimension must be a positive integer",
                ));
            }
            shape.push(Some(number as usize));
            fixed = true;
        }
    }
    if shape.is_empty() {
        return Err(diagnostic(line, 1, "array dimensions cannot be empty"));
    }
    Ok(shape)
}

pub(in crate::implementation::syntax) fn parse_type_spec(
    lines: &[(usize, String)],
    cursor: &mut usize,
    source: &str,
    aliases: &HashMap<String, TypeSpec>,
    values: &HashMap<String, Value>,
    constants: &HashSet<String>,
) -> Result<TypeSpec, Diagnostic> {
    parse_type_spec_inner(lines, cursor, source, aliases, values, constants, 0)
}

fn type_depth(spec: &TypeSpec) -> usize {
    match spec {
        TypeSpec::Array(_, element) => 1 + type_depth(element),
        TypeSpec::Record(fields) => {
            1 + fields
                .iter()
                .map(|(_, field)| type_depth(field))
                .max()
                .unwrap_or(0)
        }
        _ => 1,
    }
}

fn parse_type_spec_inner(
    lines: &[(usize, String)],
    cursor: &mut usize,
    source: &str,
    aliases: &HashMap<String, TypeSpec>,
    values: &HashMap<String, Value>,
    constants: &HashSet<String>,
    depth: usize,
) -> Result<TypeSpec, Diagnostic> {
    if depth >= 32 {
        let line = lines.get(cursor.saturating_sub(1)).map_or(1, |line| line.0);
        return Err(diagnostic(
            line,
            1,
            "type nesting exceeds the 32-level limit",
        ));
    }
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
        let dimensions = &rest[open + 1..close];
        let offset = lines
            .get(cursor.saturating_sub(1))
            .and_then(|(_, line)| line.find(dimensions).map(|at| line[..at].chars().count()))
            .unwrap_or(0);
        let shape =
            parse_shape(dimensions, type_line, values, constants).map_err(|mut error| {
                error.span.column += offset;
                error
            })?;
        if text.starts_with("vector ") && shape.len() != 1 {
            return Err(diagnostic(
                type_line,
                1,
                "a vector has exactly one dimension",
            ));
        }
        let element = parse_type_spec_inner(
            lines,
            cursor,
            rest[close + 1..].trim(),
            aliases,
            values,
            constants,
            depth + 1,
        )?;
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
            let field_spec =
                parse_type_spec(lines, cursor, field_type.trim(), aliases, values, constants)?;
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
    if aliases
        .get(text)
        .is_some_and(|spec| type_depth(spec) + depth > 32)
    {
        let line = lines.get(cursor.saturating_sub(1)).map_or(1, |line| line.0);
        return Err(diagnostic(
            line,
            1,
            "type nesting exceeds the 32-level limit",
        ));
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
