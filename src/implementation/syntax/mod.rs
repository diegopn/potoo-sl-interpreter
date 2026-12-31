use super::runtime::checks::validate_constant_reference_arguments;
use super::runtime::targets::{target_from_expression, target_root_name, type_of_target};
use super::*;

mod call_argument_text;
mod constant_conditions;
pub use constant_conditions::{ConstantCondition, constant_conditions};
mod declarations;
mod editor_tokens;
pub use editor_tokens::{EditorToken, EditorTokenKind, editor_tokens};
mod editor_expression;
mod expressions;
pub use editor_expression::{EditorExpression, editor_expression};
mod lexer;
mod statements;
mod validation;

pub use call_argument_text::call_arguments as source_call_arguments;
use declarations::*;
use expressions::{ExprParser, is_word};
use lexer::trim_source_line;

fn routine_header(source: &str) -> Option<&str> {
    let (word, rest) = source.split_once(char::is_whitespace)?;
    matches!(word, "sub" | "subrutina").then(|| rest.trim_start())
}

struct Parser<'a> {
    lines: &'a [(usize, String)],
    source_columns: HashMap<(usize, String), usize>,
    source_positions: HashMap<(usize, String), Vec<Span>>,
    at: usize,
    depth: usize,
    allocated_bytes: usize,
    variables: HashMap<String, Value>,
    constants: HashSet<String>,
    constant_values: HashMap<String, Value>,
    initializers: Vec<(String, Expr, bool)>,
    array_shapes: HashMap<String, Vec<Option<usize>>>,
    array_defaults: HashMap<String, Value>,
    variable_types: HashMap<String, TypeSpec>,
    type_aliases: HashMap<String, TypeSpec>,
    routines: HashMap<String, Routine>,
    scope_variables: HashSet<String>,
    scope_constants: HashSet<String>,
    declarations: Option<Vec<(usize, SourceInfo)>>,
}

pub fn parse(source: &str) -> Result<Program, Vec<Diagnostic>> {
    parse_internal(source, false)
}

/// Parses source and retains declaration information for source inspection.
pub fn parse_with_inspection(source: &str) -> Result<Program, Vec<Diagnostic>> {
    parse_internal(source, true)
}

/// Returns names from declarations that can be parsed in an incomplete source.
/// Each declaration is validated by the same parser used for complete programs.
pub fn declared_names_in_partial_source(source: &str) -> Vec<String> {
    if let Ok(program) = parse_with_inspection(source) {
        return program.declared_names();
    }
    let Ok(source) = strip_block_comments(source) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    let mut main_started = false;
    for raw in source.lines() {
        let line = strip_line_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if is_word(line, "inicio") {
            main_started = true;
        }
        let fragment = if routine_header(line).is_some() {
            format!("inicio\nfin\n{line}\ninicio\nfin")
        } else if !main_started {
            format!("var\n{line}\ninicio\nfin")
        } else {
            continue;
        };
        if let Ok(program) = parse_with_inspection(&fragment) {
            for name in program.declared_names() {
                if seen.insert(name.clone()) {
                    names.push(name);
                }
            }
        }
    }
    names
}

fn parse_internal(source: &str, inspect: bool) -> Result<Program, Vec<Diagnostic>> {
    let mut lines = Vec::new();
    let mut source_columns = HashMap::new();
    let mut source_positions = HashMap::new();
    let source = strip_block_comments(source)?;
    let mut pending: Option<(usize, String, Vec<Span>)> = None;
    for (index, raw) in source.lines().enumerate() {
        let code = strip_line_comment(raw);
        let line_number = index + 1;
        let (combined, positions) = if let Some((_, mut text, mut positions)) = pending.take() {
            text.push(' ');
            positions.push(Span {
                line: line_number,
                column: 1,
            });
            let leading = code.chars().take_while(|c| c.is_whitespace()).count();
            text.push_str(code.trim());
            positions.extend(code.trim().chars().enumerate().map(|(column, _)| Span {
                line: line_number,
                column: leading + column + 1,
            }));
            (std::borrow::Cow::Owned(text), Some(positions))
        } else {
            (std::borrow::Cow::Borrowed(code), None)
        };
        let parts = statement_parts(&combined);
        let count = parts.len();
        let (mut previous_offset, mut previous_column) = (0, 0);
        for (part_index, (offset, part)) in parts.into_iter().enumerate() {
            let text = trim_source_line(part);
            if text.is_empty() {
                continue;
            }
            previous_column += combined[previous_offset..offset].chars().count();
            previous_offset = offset;
            let start = previous_column + part[..part.find(text).unwrap_or(0)].chars().count();
            let end = start + text.chars().count();
            let first = positions.as_ref().map_or(
                Span {
                    line: line_number,
                    column: start + 1,
                },
                |positions| positions[start],
            );
            let spans = || {
                positions.as_ref().map_or_else(
                    || {
                        (start..end)
                            .map(|column| Span {
                                line: line_number,
                                column: column + 1,
                            })
                            .collect()
                    },
                    |positions| positions[start..end].to_vec(),
                )
            };
            if part_index + 1 == count && needs_continuation(text) {
                pending = Some((first.line, text.to_owned(), spans()));
                continue;
            }
            let key = (first.line, text.to_owned());
            source_columns.insert(key.clone(), first.column);
            if positions
                .as_ref()
                .is_some_and(|positions| positions[end - 1].line != first.line)
            {
                source_positions.insert(key, spans());
            }
            lines.push((first.line, text.to_owned()));
        }
    }
    if let Some((line, _, positions)) = pending {
        return Err(vec![diagnostic(
            line,
            positions.first().map_or(1, |span| span.column),
            "incomplete expression at end of source",
        )]);
    }
    let start = lines.iter().position(|(_, line)| is_word(line, "inicio"));
    let Some(start) = start else {
        return Err(vec![diagnostic(1, 1, "program is missing `inicio`")]);
    };
    let mut parser = Parser {
        lines: &lines,
        source_columns,
        source_positions,
        at: start + 1,
        depth: 0,
        allocated_bytes: 4 * std::mem::size_of::<Value>(),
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
        constant_values: HashMap::from([
            ("TRUE".to_owned(), Value::Boolean(true)),
            ("FALSE".to_owned(), Value::Boolean(false)),
            ("SI".to_owned(), Value::Boolean(true)),
            ("NO".to_owned(), Value::Boolean(false)),
        ]),
        initializers: Vec::new(),
        array_shapes: HashMap::new(),
        array_defaults: HashMap::new(),
        variable_types: HashMap::new(),
        type_aliases: HashMap::new(),
        routines: HashMap::new(),
        scope_variables: HashSet::new(),
        declarations: inspect.then(Vec::new),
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
        if let Some(name) = line.strip_prefix("programa ") {
            let column = parser
                .source_columns
                .get(&(line_number, line.clone()))
                .copied()
                .unwrap_or(1);
            if let Some(declarations) = &mut parser.declarations {
                let mut info =
                    SourceInfo::new(SourceConstruct::Program, Some(name.trim().to_owned()));
                info.column = column;
                declarations.push((line_number, info));
            }
            cursor += 1;
            continue;
        }
        if in_constants {
            parser
                .declare_constant(&line, line_number)
                .map_err(|error| vec![parser.remap_diagnostic(&line, line_number, 0, error)])?;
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
            let expression = parser
                .expression_at(expression, line_number, &line)
                .map_err(|error| vec![error])?;
            check_initializer_names(
                &expression,
                name,
                &parser.scope_variables,
                &parser.scope_constants,
                line_number,
            )
            .map_err(|error| vec![error])?;
            parser
                .reserve_type(&TypeSpec::Number, 1, line_number)
                .map_err(|error| vec![error])?;
            parser.record_symbol(line_number, &line, name, &TypeSpec::Number, false);
            parser.variables.insert(name.to_owned(), Value::Number(0.0));
            parser.scope_variables.insert(name.to_owned());
            parser
                .variable_types
                .insert(name.to_owned(), TypeSpec::Number);
            parser
                .initializers
                .push((name.to_owned(), expression, true));
            cursor += 1;
            continue;
        };
        let mut next = cursor + 1;
        let type_spec = parse_type_spec(
            &lines,
            &mut next,
            type_text.trim(),
            &parser.type_aliases,
            &parser.constant_values,
            &parser.scope_constants,
        )
        .map_err(|error| vec![parser.remap_diagnostic(&line, line_number, 0, error)])?;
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
        } else if let Err(error) = parser.declare(names.trim(), type_spec, line_number, &line) {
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
                let expression = parser
                    .expression_at(initializer, line_number, &line)
                    .map_err(|error| vec![error])?;
                check_initializer_names(
                    &expression,
                    names[0],
                    &parser.scope_variables,
                    &parser.scope_constants,
                    line_number,
                )
                .map_err(|error| vec![error])?;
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
        if routine_header(&header).is_none() {
            return Err(vec![diagnostic(
                line,
                1,
                format!("unsupported declaration after main program: `{header}`"),
            )]);
        }
        let routine = parser.routine(line, &header).map_err(|error| vec![error])?;
        let key = routine.name.to_owned();
        let column = parser
            .source_columns
            .get(&(line, header.clone()))
            .copied()
            .unwrap_or(1);
        if let Some(declarations) = &mut parser.declarations {
            let mut info = SourceInfo::new(
                if routine.returns_type.is_some() {
                    SourceConstruct::Function
                } else {
                    SourceConstruct::Procedure
                },
                Some(key.clone()),
            );
            info.column = column;
            info.parameters = routine
                .parameters
                .iter()
                .map(|parameter| {
                    inspection::symbol(
                        &parameter.name,
                        &parameter.type_spec,
                        false,
                        parameter.by_reference,
                    )
                })
                .collect();
            info.return_type = routine
                .returns_type
                .as_ref()
                .map(|spec| inspection::symbol("", spec, false, false).type_name);
            declarations.push((line, info));
        }
        if parser.routines.insert(key.clone(), routine).is_some() {
            return Err(vec![diagnostic(
                line,
                1,
                format!("subroutine `{key}` is declared twice"),
            )]);
        }
    }
    let mut declarations = parser.declarations.unwrap_or_default();
    declarations.sort_by_key(|(line, _)| *line);
    let program = Program {
        declarations,
        variables: parser.variables,
        variable_types: parser.variable_types,
        constants: parser.constants,
        initializers: parser.initializers,
        body,
        routines: parser.routines,
    };
    validate_constant_reference_arguments(&program)?;
    validation::validate(&program).map_err(|error| vec![error])?;
    Ok(program)
}

fn check_initializer_names(
    expression: &Expr,
    name: &str,
    variables: &HashSet<String>,
    constants: &HashSet<String>,
    line: usize,
) -> Result<(), Diagnostic> {
    fn visit(
        expression: &Expr,
        name: &str,
        variables: &HashSet<String>,
        constants: &HashSet<String>,
    ) -> Result<(), String> {
        match expression {
            Expr::Variable(reference) | Expr::Index(reference, _) => {
                if reference == name
                    || !(variables.contains(reference) || constants.contains(reference))
                {
                    return Err(format!(
                        "initializer for `{name}` cannot read undeclared `{reference}`"
                    ));
                }
                if let Expr::Index(_, indices) = expression {
                    for index in indices {
                        visit(index, name, variables, constants)?;
                    }
                }
            }
            Expr::Field(base, _) | Expr::Unary(_, base) => visit(base, name, variables, constants)?,
            Expr::NestedIndex(base, indices) => {
                visit(base, name, variables, constants)?;
                for index in indices {
                    visit(index, name, variables, constants)?;
                }
            }
            Expr::Binary(left, _, right) => {
                visit(left, name, variables, constants)?;
                visit(right, name, variables, constants)?;
            }
            Expr::ArrayLiteral(items) => {
                for item in items.iter().flatten() {
                    visit(item, name, variables, constants)?;
                }
            }
            Expr::Call(_, args, _) => {
                for arg in args {
                    visit(arg, name, variables, constants)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
    visit(expression, name, variables, constants).map_err(|message| diagnostic(line, 1, message))
}

impl Parser<'_> {
    fn reserve_type(
        &mut self,
        spec: &TypeSpec,
        count: usize,
        line: usize,
    ) -> Result<(), Diagnostic> {
        let bytes = type_bytes(spec).map_err(|message| diagnostic(line, 1, message))?;
        let total = bytes
            .checked_mul(count)
            .and_then(|bytes| self.allocated_bytes.checked_add(bytes))
            .filter(|total| *total <= crate::implementation::memory::MAX_VALUE_BYTES)
            .ok_or_else(|| {
                diagnostic(line, 1, "program values exceed the 32 MiB allocation limit")
            })?;
        self.allocated_bytes = total;
        Ok(())
    }

    fn arguments_at(&self, source: &str, line: usize) -> Result<Vec<String>, Vec<Diagnostic>> {
        call_arguments(source, line).map_err(|errors| {
            errors
                .into_iter()
                .map(|error| self.remap_diagnostic(source, line, 0, error))
                .collect()
        })
    }

    fn target_at(&self, expression: &str, line: usize, source: &str) -> Result<Target, Diagnostic> {
        let parsed = self.expression_at(expression, line, source)?;
        target_from_expression(&parsed)
            .ok_or_else(|| diagnostic(line, 1, "invalid assignment target"))
    }

    fn remap_diagnostic(
        &self,
        source: &str,
        line: usize,
        offset: usize,
        mut error: Diagnostic,
    ) -> Diagnostic {
        if error.span.line != line {
            return error;
        }
        let column = self
            .source_columns
            .get(&(line, source.to_owned()))
            .copied()
            .unwrap_or(1);
        if let Some(positions) = self.source_positions.get(&(line, source.to_owned())) {
            let index = offset + error.span.column.saturating_sub(1);
            error.span = positions.get(index).copied().unwrap_or_else(|| {
                let last = positions.last().copied().unwrap_or_default();
                Span {
                    line: last.line,
                    column: last.column + 1,
                }
            });
        } else {
            error.span.column += column + offset - 1;
        }
        error
    }

    fn expression_at(
        &self,
        expression: &str,
        line: usize,
        source: &str,
    ) -> Result<Expr, Diagnostic> {
        let offset = source
            .find(expression)
            .map_or(0, |offset| source[..offset].chars().count());
        ExprParser::parse(expression, line)
            .map_err(|error| self.remap_diagnostic(source, line, offset, error))
    }
}

fn needs_continuation(source: &str) -> bool {
    let (mut parens, mut brackets, mut literals) = (0_i32, 0_i32, 0_i32);
    let (mut quote, mut escape, mut previous) = (None, false, ' ');
    for c in source.chars() {
        if let Some(delimiter) = quote {
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == delimiter {
                quote = None;
            }
        } else {
            match c {
                '"' | '\'' => quote = Some(c),
                '(' => parens += 1,
                ')' => parens -= 1,
                '[' => brackets += 1,
                ']' => brackets -= 1,
                '{' if literals > 0 || parens > 0 || matches!(previous, '=' | ',' | '[') => {
                    literals += 1
                }
                '}' if literals > 0 => literals -= 1,
                _ => {}
            }
            if !c.is_whitespace() {
                previous = c;
            }
        }
    }
    quote.is_some()
        || parens > 0
        || brackets > 0
        || literals > 0
        || source.ends_with(['+', '-', '*', '/', '^', '=', '<', '>', ',', '&', '|', '!'])
        || source
            .split_whitespace()
            .last()
            .is_some_and(|word| matches!(word, "and" | "or" | "not"))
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

fn strip_block_comments(source: &str) -> Result<String, Vec<Diagnostic>> {
    scan_source_regions(source, |_, _, _| {}, &|| false).expect("uncancelled scan")
}

// The same scanner supplies parser preprocessing and editor regions.
pub(super) fn scan_source_regions(
    source: &str,
    mut region: impl FnMut(std::ops::Range<usize>, bool, bool),
    cancelled: &dyn Fn() -> bool,
) -> Option<Result<String, Vec<Diagnostic>>> {
    let mut result = String::with_capacity(source.len());
    let mut chars = source.chars().enumerate().peekable();
    let (mut line, mut column) = (1, 1);
    let (mut block, mut quote, mut escaped, mut line_comment) = (None, None, false, false);
    let (mut block_start, mut quote_start, mut comment_start) = (0, 0, 0);
    while let Some((offset, c)) = chars.next() {
        if offset % 4096 == 0 && cancelled() {
            return None;
        }
        if let Some(start) = block {
            if c == '*' && chars.peek().is_some_and(|(_, next)| *next == '/') {
                chars.next();
                result.push_str("  ");
                column += 2;
                block = None;
                region(block_start..offset + 2, false, true);
                continue;
            }
            result.push(if c == '\n' { '\n' } else { ' ' });
            if c == '\n' {
                line += 1;
                column = 1;
            } else {
                column += 1;
            }
            block = Some(start);
            continue;
        }
        if !line_comment && quote.is_none() && c == '/' {
            match chars.peek().map(|(_, next)| *next) {
                Some('*') => {
                    chars.next();
                    block = Some((line, column));
                    block_start = offset;
                    result.push_str("  ");
                    column += 2;
                    continue;
                }
                Some('/') => {
                    line_comment = true;
                    comment_start = offset;
                }
                _ => {}
            }
        }
        if let Some(delimiter) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == delimiter {
                quote = None;
                region(quote_start..offset + 1, true, true);
            }
        } else if !line_comment && (c == '"' || c as u32 == 39) {
            quote = Some(c);
            quote_start = offset;
        }
        result.push(c);
        if c == '\n' {
            if line_comment {
                region(comment_start..offset, false, false);
            }
            if quote.is_some() {
                region(quote_start..offset, true, false);
            }
            line += 1;
            column = 1;
            line_comment = false;
            quote = None;
            escaped = false;
        } else {
            column += 1;
        }
    }
    let end = source.chars().count();
    if let Some((line, column)) = block {
        region(block_start..end, false, false);
        return Some(Err(vec![diagnostic(
            line,
            column,
            "unterminated block comment",
        )]));
    }
    if line_comment {
        region(comment_start..end, false, false);
    }
    if quote.is_some() {
        region(quote_start..end, true, false);
    }
    Some(Ok(result))
}

fn statement_parts(line: &str) -> Vec<(usize, &str)> {
    let mut parts = Vec::new();
    let (mut start, mut depth, mut quote, mut escaped) = (0, 0_u32, None, false);
    for (index, c) in line.char_indices() {
        if let Some(delimiter) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == delimiter {
                quote = None;
            }
        } else {
            match c {
                '"' => quote = Some(c),
                c if c as u32 == 39 => quote = Some(c),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth = depth.saturating_sub(1),
                ';' if depth == 0 => {
                    parts.push((start, &line[start..index]));
                    start = index + 1;
                }
                _ => {}
            }
        }
    }
    parts.push((start, &line[start..]));
    parts
}
