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
        self.parse_routine(line, header)
    }
}

mod constants;
mod routines;
mod types;

pub(super) use constants::*;
pub(super) use types::*;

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
