use super::expressions::{ExprParser, is_word};
use super::runtime::targets::target_from_expression;
use super::runtime::{binary, boolean, number};
use super::*;

impl Parser<'_> {
    pub(super) fn declare_constant(&mut self, source: &str, line: usize) -> Result<(), Diagnostic> {
        let (name, value, type_spec) = parse_constant_declaration(
            source,
            line,
            &self.variables,
            &self.constants,
            &self.type_aliases,
        )?;
        self.variables.insert(name.clone(), value);
        self.variable_types.insert(name.clone(), type_spec);
        self.constants.insert(name.clone());
        self.scope_constants.insert(name);
        Ok(())
    }

    pub(super) fn declare(
        &mut self,
        names: &str,
        type_spec: TypeSpec,
        line: usize,
    ) -> Result<(), Diagnostic> {
        let value = initial_value_from_spec(&type_spec);
        for name in names.split(',').map(str::trim) {
            if name.is_empty() || !valid_identifier(name) {
                return Err(diagnostic(line, 1, format!("invalid identifier `{name}`")));
            }
            if self
                .variables
                .insert(name.to_owned(), value.clone())
                .is_some()
            {
                return Err(diagnostic(
                    line,
                    1,
                    format!("duplicate declaration `{name}`"),
                ));
            }
            self.scope_variables.insert(name.to_owned());
            self.variable_types
                .insert(name.to_owned(), type_spec.clone());
            if let TypeSpec::Array(shape, element_type) = &type_spec {
                let element = initial_value_from_spec(element_type);
                self.array_shapes.insert(name.to_owned(), shape.clone());
                self.array_defaults.insert(name.to_owned(), element);
            }
        }
        Ok(())
    }

    pub(super) fn routine(&mut self, line: usize, header: &str) -> Result<Routine, Diagnostic> {
        let rest = header["subrutina ".len()..].trim();
        let open = rest
            .find('(')
            .ok_or_else(|| diagnostic(line, 1, "subroutine parameters must use parentheses"))?;
        let close = rest[open + 1..]
            .find(')')
            .map(|n| n + open + 1)
            .ok_or_else(|| diagnostic(line, open + 1, "expected `)` in subroutine header"))?;
        let name = rest[..open].trim().to_owned();
        if !valid_identifier(&name) {
            return Err(diagnostic(line, 1, "invalid subroutine name"));
        }
        let suffix = rest[close + 1..].trim();
        let returns_type = if suffix.is_empty() {
            None
        } else {
            let Some(position) = suffix.find("retorna ") else {
                return Err(diagnostic(line, close + 1, "expected retorna tipo"));
            };
            let mut type_cursor = self.at + 1;
            Some(parse_type_spec(
                &self.lines,
                &mut type_cursor,
                suffix[position + "retorna ".len()..].trim(),
                &self.type_aliases,
            )?)
        };
        let mut parameters = Vec::new();
        let saved_scope = self.scope_variables.clone();
        let saved_constants = self.scope_constants.clone();
        let previous_shapes = self.array_shapes.clone();
        let previous_defaults = self.array_defaults.clone();
        let previous_variable_types = self.variable_types.clone();
        let previous_types = self.type_aliases.clone();
        let mut local_scope = saved_scope.clone();
        for param in split_parameter_list(&rest[open + 1..close]) {
            if param.trim().is_empty() {
                continue;
            }
            let Some((name_part, type_text)) = param.split_once(':') else {
                return Err(diagnostic(
                    line,
                    open + 1,
                    "expected `name : type` for parameter",
                ));
            };
            let mut name_part = name_part.trim();
            let by_reference = name_part.starts_with("ref ");
            if by_reference {
                name_part = name_part[4..].trim();
            }
            if !valid_identifier(name_part) {
                return Err(diagnostic(line, open + 1, "invalid parameter name"));
            }
            let mut type_cursor = self.at + 1;
            let type_spec = parse_type_spec(
                &self.lines,
                &mut type_cursor,
                type_text.trim(),
                &self.type_aliases,
            )?;
            let param_name = name_part.to_owned();
            if !local_scope.insert(param_name.clone()) {
                return Err(diagnostic(
                    line,
                    open + 1,
                    format!("duplicate parameter `{param_name}`"),
                ));
            }
            self.scope_variables.insert(param_name.clone());
            self.variable_types
                .insert(param_name.clone(), type_spec.clone());
            if let TypeSpec::Array(shape, element_type) = &type_spec {
                let default = initial_value_from_spec(element_type);
                self.array_shapes.insert(param_name.clone(), shape.clone());
                self.array_defaults.insert(param_name.clone(), default);
            }
            parameters.push(Parameter {
                name: param_name,
                by_reference,
                type_spec,
            });
        }
        self.at += 1;
        let mut locals = HashMap::new();
        let mut local_initializers = Vec::new();
        let mut in_local_types = false;
        let mut in_local_constants = false;
        let mut local_constants = HashSet::new();
        while self.at < self.lines.len() && !is_word(&self.lines[self.at].1, "inicio") {
            let (decl_line, declaration) = self.lines[self.at].clone();
            self.at += 1;
            if is_word(&declaration, "tipos") {
                in_local_types = true;
                in_local_constants = false;
                continue;
            }
            if is_word(&declaration, "const") {
                in_local_types = false;
                in_local_constants = true;
                continue;
            }
            if is_word(&declaration, "var") {
                in_local_types = false;
                in_local_constants = false;
                continue;
            }
            if in_local_constants {
                let mut values = self.variables.clone();
                values.extend(locals.clone());
                let mut available_constants = self.constants.clone();
                available_constants.extend(local_constants.iter().cloned());
                let (constant, value, type_spec) = parse_constant_declaration(
                    &declaration,
                    decl_line,
                    &values,
                    &available_constants,
                    &self.type_aliases,
                )?;
                if !local_scope.insert(constant.clone()) {
                    return Err(diagnostic(
                        decl_line,
                        1,
                        format!("duplicate local constant `{constant}`"),
                    ));
                }
                locals.insert(constant.clone(), value);
                self.scope_variables.insert(constant.clone());
                self.scope_constants.insert(constant.clone());
                self.variable_types.insert(constant.clone(), type_spec);
                local_constants.insert(constant);
                continue;
            }
            let (local_declaration, initializer) = split_declaration_initializer(&declaration);
            let Some((names, type_text)) = local_declaration.split_once(':') else {
                let Some(expression) = initializer else {
                    return Err(diagnostic(
                        decl_line,
                        1,
                        "unsupported subroutine declaration",
                    ));
                };
                let local = local_declaration.trim();
                if !valid_identifier(local) || !local_scope.insert(local.to_owned()) {
                    return Err(diagnostic(
                        decl_line,
                        1,
                        format!("invalid or duplicate local `{local}`"),
                    ));
                }
                let expression = ExprParser::parse(expression, decl_line)?;
                locals.insert(local.to_owned(), Value::Number(0.0));
                self.scope_variables.insert(local.to_owned());
                local_initializers.push((local.to_owned(), expression, true));
                continue;
            };
            if in_local_types && initializer.is_some() {
                return Err(diagnostic(
                    decl_line,
                    1,
                    "local type declarations cannot have initializers",
                ));
            }
            let type_spec = parse_type_spec(
                &self.lines,
                &mut self.at,
                type_text.trim(),
                &self.type_aliases,
            )?;
            if in_local_types {
                for alias in names.split(',').map(str::trim) {
                    if !valid_identifier(alias) {
                        return Err(diagnostic(decl_line, 1, "invalid local type name"));
                    }
                    let key = alias.to_owned();
                    if self.type_aliases.insert(key, type_spec.clone()).is_some() {
                        return Err(diagnostic(decl_line, 1, "duplicate local type definition"));
                    }
                }
                continue;
            }
            let value = initial_value_from_spec(&type_spec);
            let local_names: Vec<_> = names.split(',').map(str::trim).collect();
            if initializer.is_some() && local_names.len() != 1 {
                return Err(diagnostic(
                    decl_line,
                    1,
                    "an initialized declaration must name one variable",
                ));
            }
            for local in &local_names {
                if !valid_identifier(local) || !local_scope.insert((*local).to_owned()) {
                    return Err(diagnostic(
                        decl_line,
                        1,
                        format!("invalid or duplicate local `{local}`"),
                    ));
                }
                locals.insert((*local).to_owned(), value.clone());
                self.scope_variables.insert((*local).to_owned());
                self.variable_types
                    .insert((*local).to_owned(), type_spec.clone());
                if let TypeSpec::Array(shape, element_type) = &type_spec {
                    let default = initial_value_from_spec(element_type);
                    self.array_shapes.insert((*local).to_owned(), shape.clone());
                    self.array_defaults.insert((*local).to_owned(), default);
                }
            }
            if let Some(initializer) = initializer {
                let expression = ExprParser::parse(initializer, decl_line)?;
                local_initializers.push((local_names[0].to_owned(), expression, false));
            }
        }
        if self.at >= self.lines.len() {
            return Err(diagnostic(line, 1, "subroutine is missing `inicio`"));
        }
        self.at += 1;
        let body = self.block("fin").map_err(|errors| {
            errors
                .first()
                .cloned()
                .unwrap_or_else(|| diagnostic(line, 1, "invalid subroutine body"))
        })?;
        if self.at >= self.lines.len() || !is_word(&self.lines[self.at].1, "fin") {
            return Err(diagnostic(line, 1, "subroutine is missing `fin`"));
        }
        self.at += 1;
        self.scope_variables = saved_scope;
        self.scope_constants = saved_constants;
        self.array_shapes = previous_shapes;
        self.array_defaults = previous_defaults;
        self.variable_types = previous_variable_types;
        self.type_aliases = previous_types;
        Ok(Routine {
            name,
            parameters,
            locals,
            constants: local_constants,
            initializers: local_initializers,
            body,
            returns_type,
        })
    }
}

pub(super) fn parse_type_spec(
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

pub(super) fn initial_value_from_spec(type_spec: &TypeSpec) -> Value {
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

pub(super) fn parse_constant_declaration(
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
    let expression = ExprParser::parse(expression_source.trim(), line)?;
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

pub(super) fn split_declaration_initializer(source: &str) -> (&str, Option<&str>) {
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

pub(super) fn evaluate_constant(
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

pub(super) fn parse_shape(source: &str) -> Option<Vec<Option<usize>>> {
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

pub(super) fn build_array(dims: &[Option<usize>], base: &Value) -> Value {
    let Some(size) = dims[0] else {
        return Value::Array(Vec::new());
    };
    if dims.len() == 1 {
        Value::Array(vec![base.clone(); size])
    } else {
        Value::Array((0..size).map(|_| build_array(&dims[1..], base)).collect())
    }
}

pub(super) fn valid_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(is_identifier_start)
        && name.chars().count() <= 32
        && chars.all(is_identifier_continue)
        && !is_reserved_word(name)
}

pub(super) fn is_identifier_start(character: char) -> bool {
    character.is_ascii_alphabetic() || character == '_' || character == 'ñ' || character == 'Ñ'
}

pub(super) fn is_identifier_continue(character: char) -> bool {
    is_identifier_start(character) || character.is_ascii_digit()
}

pub(super) fn is_reserved_word(name: &str) -> bool {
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

pub(super) fn call_arguments(source: &str, line: usize) -> Result<Vec<String>, Vec<Diagnostic>> {
    let open = source
        .find('(')
        .ok_or_else(|| vec![diagnostic(line, 1, "expected `(`")])?;
    if !source.trim_end().ends_with(')') {
        return Err(vec![diagnostic(line, source.len(), "expected `)`")]);
    }
    let body = &source[open + 1..source.trim_end().len() - 1];
    Ok(split_top_level(body, ',')
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>())
}

pub(super) fn split_top_level(source: &str, delimiter: char) -> Vec<&str> {
    let mut result = Vec::new();
    let (mut start, mut depth, mut quote) = (0, 0_i32, false);
    for (i, c) in source.char_indices() {
        if c == '"' {
            quote = !quote;
        } else if !quote {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ if c == delimiter && depth == 0 => {
                    result.push(&source[start..i]);
                    start = i + c.len_utf8();
                }
                _ => {}
            }
        }
    }
    result.push(&source[start..]);
    result
}

pub(super) fn split_parameter_list(source: &str) -> Vec<String> {
    let mut result = Vec::new();
    let (mut start, mut depth, mut quote) = (0, 0_i32, false);
    for (index, character) in source.char_indices() {
        if character == '"' || character == '\'' {
            quote = !quote;
        } else if !quote {
            match character {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                ',' | ';' if depth == 0 => {
                    result.push(source[start..index].trim().to_owned());
                    start = index + character.len_utf8();
                }
                _ => {}
            }
        }
    }
    result.push(source[start..].trim().to_owned());
    result
}

pub(super) fn assignment_position(source: &str) -> Option<usize> {
    let (mut depth, mut quote) = (0_i32, false);
    for (i, c) in source.char_indices() {
        if c == '"' {
            quote = !quote;
        } else if !quote {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                '=' if depth == 0 => {
                    if source.as_bytes().get(i + 1) == Some(&b'=')
                        || i > 0 && matches!(source.as_bytes()[i - 1], b'<' | b'>' | b'=')
                    {
                        continue;
                    }
                    return Some(i);
                }
                _ => {}
            }
        }
    }
    None
}

pub(super) fn parse_target(source: &str, line: usize) -> Result<Target, Diagnostic> {
    let expression = ExprParser::parse(source, line)?;
    target_from_expression(&expression)
        .ok_or_else(|| diagnostic(line, 1, "invalid assignment target"))
}

pub(super) fn strip_parentheses(source: &str) -> &str {
    let text = source.trim();
    if !text.starts_with('(') || !text.ends_with(')') {
        return text;
    }
    let mut depth = 0_i32;
    let mut quote = false;
    for (i, byte) in text.bytes().enumerate() {
        if byte == b'"' {
            quote = !quote;
        } else if !quote {
            match byte {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 && i + 1 != text.len() {
                        return text;
                    }
                }
                _ => {}
            }
        }
    }
    if depth == 0 {
        &text[1..text.len() - 1]
    } else {
        text
    }
}
