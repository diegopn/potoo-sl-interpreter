use super::runtime::checks::validate_constant_reference_arguments;
use super::runtime::targets::{target_root_name, type_of_target};
use super::*;

mod declarations;
mod expressions;
mod lexer;
mod statements;

use declarations::*;
use expressions::{ExprParser, is_word};
use lexer::{leading_whitespace_count, trim_source_line};

struct Parser<'a> {
    lines: &'a [(usize, String)],
    at: usize,
    variables: HashMap<String, Value>,
    constants: HashSet<String>,
    initializers: Vec<(String, Expr, bool)>,
    array_shapes: HashMap<String, Vec<Option<usize>>>,
    array_defaults: HashMap<String, Value>,
    variable_types: HashMap<String, TypeSpec>,
    type_aliases: HashMap<String, TypeSpec>,
    routines: HashMap<String, Routine>,
    scope_variables: HashSet<String>,
    scope_constants: HashSet<String>,
}

pub fn parse(source: &str) -> Result<Program, Vec<Diagnostic>> {
    let mut lines = Vec::new();
    let mut line_columns = HashMap::new();
    for (index, raw) in source.lines().enumerate() {
        let code = strip_line_comment(raw);
        let column = leading_whitespace_count(code) + 1;
        let line = trim_source_line(code).to_owned();
        if !line.is_empty() {
            line_columns.insert(index + 1, column);
            lines.push((index + 1, line));
        }
    }
    let start = lines.iter().position(|(_, line)| is_word(line, "inicio"));
    let Some(start) = start else {
        return Err(vec![diagnostic(1, 1, "program is missing `inicio`")]);
    };
    let mut parser = Parser {
        lines: &lines,
        at: start + 1,
        variables: HashMap::from([
            ("TRUE".to_owned(), Value::Boolean(true)),
            ("FALSE".to_owned(), Value::Boolean(false)),
            ("SI".to_owned(), Value::Boolean(true)),
            ("NO".to_owned(), Value::Boolean(false)),
        ]),
        constants: HashSet::from([
            "TRUE".to_owned(),
            "FALSE".to_owned(),
            "SI".to_owned(),
            "NO".to_owned(),
        ]),
        initializers: Vec::new(),
        array_shapes: HashMap::new(),
        array_defaults: HashMap::new(),
        variable_types: HashMap::new(),
        type_aliases: HashMap::new(),
        routines: HashMap::new(),
        scope_variables: HashSet::new(),
        scope_constants: HashSet::from([
            "TRUE".to_owned(),
            "FALSE".to_owned(),
            "SI".to_owned(),
            "NO".to_owned(),
        ]),
    };
    let mut cursor = 0;
    let mut in_types = false;
    let mut in_constants = false;
    while cursor < start {
        let (line_number, line) = lines[cursor].clone();
        if line == "tipos" {
            in_types = true;
            in_constants = false;
            cursor += 1;
            continue;
        }
        if line == "const" {
            in_types = false;
            in_constants = true;
            cursor += 1;
            continue;
        }
        if line == "var" {
            in_types = false;
            in_constants = false;
            cursor += 1;
            continue;
        }
        if line.starts_with("programa ") {
            cursor += 1;
            continue;
        }
        if in_constants {
            parser
                .declare_constant(&line, line_number)
                .map_err(|error| vec![error])?;
            cursor += 1;
            continue;
        }
        let (declaration, initializer) = split_declaration_initializer(&line);
        let Some((names, type_text)) = declaration.split_once(':') else {
            if in_types {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "type declarations must use `name : type`",
                )]);
            }
            let Some(expression) = initializer else {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "unsupported declaration syntax",
                )]);
            };
            let name = declaration.trim();
            if !valid_identifier(name)
                || parser.variables.contains_key(name)
                || parser.type_aliases.contains_key(name)
            {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    format!("invalid or duplicate variable `{name}`"),
                )]);
            }
            let expression =
                ExprParser::parse(expression, line_number).map_err(|error| vec![error])?;
            parser.variables.insert(name.to_owned(), Value::Number(0.0));
            parser.scope_variables.insert(name.to_owned());
            parser
                .initializers
                .push((name.to_owned(), expression, true));
            cursor += 1;
            continue;
        };
        let mut next = cursor + 1;
        let type_spec = parse_type_spec(&lines, &mut next, type_text.trim(), &parser.type_aliases)
            .map_err(|error| vec![error])?;
        if in_types {
            if initializer.is_some() {
                return Err(vec![diagnostic(
                    line_number,
                    1,
                    "type declarations cannot have initializers",
                )]);
            }
            for name in names.split(',').map(str::trim) {
                if !valid_identifier(name) {
                    return Err(vec![diagnostic(
                        line_number,
                        1,
                        format!("invalid type name '{name}'"),
                    )]);
                }
                let key = name.to_owned();
                if parser.type_aliases.insert(key, type_spec.clone()).is_some() {
                    return Err(vec![diagnostic(
                        line_number,
                        1,
                        format!("duplicate type definition '{name}'"),
                    )]);
                }
            }
        } else if let Err(error) = parser.declare(names.trim(), type_spec, line_number) {
            return Err(vec![error]);
        }
        if !in_types {
            if let Some(initializer) = initializer {
                let names: Vec<_> = names.split(',').map(str::trim).collect();
                if names.len() != 1 {
                    return Err(vec![diagnostic(
                        line_number,
                        1,
                        "an initialized declaration must name one variable",
                    )]);
                }
                let expression =
                    ExprParser::parse(initializer, line_number).map_err(|error| vec![error])?;
                parser
                    .initializers
                    .push((names[0].to_owned(), expression, false));
            }
        }
        cursor = next;
    }
    let body = parser.block("fin")?;
    if parser.at >= parser.lines.len() || !is_word(&parser.lines[parser.at].1, "fin") {
        let line = parser.lines.last().map_or(1, |(n, _)| *n);
        return Err(vec![diagnostic(line, 1, "program is missing `fin`")]);
    }
    parser.at += 1;
    while parser.at < parser.lines.len() {
        let (line, header) = parser.lines[parser.at].clone();
        if !header.starts_with("subrutina ") {
            return Err(vec![diagnostic(
                line,
                1,
                format!("unsupported declaration after main program: `{header}`"),
            )]);
        }
        let routine = parser.routine(line, &header).map_err(|error| vec![error])?;
        let key = routine.name.to_owned();
        if parser.routines.insert(key.clone(), routine).is_some() {
            return Err(vec![diagnostic(
                line,
                1,
                format!("subroutine `{key}` is declared twice"),
            )]);
        }
    }
    let program = Program {
        variables: parser.variables,
        constants: parser.constants,
        initializers: parser.initializers,
        body,
        routines: parser.routines,
        line_columns,
    };
    validate_constant_reference_arguments(&program)?;
    Ok(program)
}

fn strip_line_comment(line: &str) -> &str {
    if !line.contains("//") {
        return line;
    }

    let mut quote = None;
    let mut escaped = false;
    let mut chars = line.char_indices().peekable();
    while let Some((index, character)) = chars.next() {
        if let Some(delimiter) = quote {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == delimiter {
                quote = None;
            }
        } else if character == '"' || character == '\'' {
            quote = Some(character);
        } else if character == '/' && chars.peek().is_some_and(|(_, next)| *next == '/') {
            return &line[..index];
        }
    }
    line
}
