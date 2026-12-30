use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceConstruct {
    Program,
    Function,
    Procedure,
    VariableDeclaration,
    Assignment,
    Call,
    Input,
    Output,
    Decision,
    Loop,
    LoopExit,
    Return,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceSymbol {
    pub name: String,
    pub type_name: String,
    pub dimensions: Vec<Option<usize>>,
    pub is_constant: bool,
    pub by_reference: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceInfo {
    pub column: usize,
    pub construct: SourceConstruct,
    pub name: Option<String>,
    pub return_type: Option<String>,
    pub parameters: Vec<SourceSymbol>,
    pub variables: Vec<SourceSymbol>,
}

impl SourceInfo {
    pub(super) fn new(construct: SourceConstruct, name: Option<String>) -> Self {
        Self {
            column: 1,
            construct,
            name,
            return_type: None,
            parameters: Vec::new(),
            variables: Vec::new(),
        }
    }
}

pub(super) fn symbol(
    name: &str,
    spec: &TypeSpec,
    is_constant: bool,
    by_reference: bool,
) -> SourceSymbol {
    let (type_name, dimensions) = describe(spec);
    SourceSymbol {
        name: name.to_owned(),
        type_name,
        dimensions,
        is_constant,
        by_reference,
    }
}

fn describe(spec: &TypeSpec) -> (String, Vec<Option<usize>>) {
    match spec {
        TypeSpec::Number => ("numerico".to_owned(), Vec::new()),
        TypeSpec::String => ("cadena".to_owned(), Vec::new()),
        TypeSpec::Boolean => ("logico".to_owned(), Vec::new()),
        TypeSpec::Record(_) => ("registro".to_owned(), Vec::new()),
        TypeSpec::Array(shape, element) => {
            let (element, _) = describe(element);
            let kind = if shape.len() == 1 { "vector" } else { "matriz" };
            let sizes = shape
                .iter()
                .map(|n| n.map_or_else(|| "*".to_owned(), |n| n.to_string()))
                .collect::<Vec<_>>()
                .join(", ");
            (format!("{kind} [{sizes}] {element}"), shape.clone())
        }
    }
}

impl Program {
    /// Returns information about a source line parsed with inspection enabled.
    pub fn source_info(&self, line: usize) -> Option<SourceInfo> {
        let mut declarations = self
            .declarations
            .iter()
            .filter(|(at, _)| *at == line)
            .map(|(_, info)| info);
        if let Some(first) = declarations.next() {
            let mut info = first.clone();
            for declaration in declarations {
                if declaration.construct == SourceConstruct::VariableDeclaration {
                    info.variables.extend(declaration.variables.clone());
                }
            }
            return Some(info);
        }
        find_statement(&self.body, line).or_else(|| {
            self.routines
                .values()
                .find_map(|routine| find_statement(&routine.body, line))
        })
    }

    /// Returns declared names in source order after parsing with inspection enabled.
    pub fn declared_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        let mut seen = HashSet::new();
        for (_, declaration) in &self.declarations {
            let name = (declaration.construct != SourceConstruct::Program)
                .then_some(declaration.name.as_ref())
                .flatten();
            for name in name
                .into_iter()
                .chain(declaration.parameters.iter().map(|symbol| &symbol.name))
                .chain(declaration.variables.iter().map(|symbol| &symbol.name))
            {
                if seen.insert(name) {
                    names.push(name.clone());
                }
            }
        }
        names
    }
}

fn find_statement(statements: &[Stmt], line: usize) -> Option<SourceInfo> {
    for statement in statements {
        let (at, statement) = match statement {
            Stmt::Located(at, statement) => (Some(*at), statement.as_ref()),
            statement => (None, statement),
        };
        if at.is_some_and(|at| at.line == line) {
            let (kind, name) = match statement {
                Stmt::Assign(Target::Variable(name), _) => {
                    (SourceConstruct::Assignment, Some(name.clone()))
                }
                Stmt::Assign(_, _) => (SourceConstruct::Assignment, None),
                Stmt::Read(_) => (SourceConstruct::Input, Some("leer".to_owned())),
                Stmt::Print(_) => (SourceConstruct::Output, Some("imprimir".to_owned())),
                Stmt::If(..) | Stmt::Eval(..) => (SourceConstruct::Decision, None),
                Stmt::While(..) => (SourceConstruct::Loop, Some("mientras".to_owned())),
                Stmt::Repeat(..) => (SourceConstruct::Loop, Some("repetir".to_owned())),
                Stmt::For(..) => (SourceConstruct::Loop, Some("desde".to_owned())),
                Stmt::ExitLoop => (SourceConstruct::LoopExit, Some("salir".to_owned())),
                Stmt::Return(_) => (SourceConstruct::Return, None),
                Stmt::Call(name, ..) => (SourceConstruct::Call, Some(name.clone())),
                Stmt::Dim(..) => (SourceConstruct::VariableDeclaration, None),
                Stmt::Located(..) => continue,
            };
            let mut info = SourceInfo::new(kind, name);
            info.column = at.map_or(1, |at| at.column);
            return Some(info);
        }
        let nested = match statement {
            Stmt::If(_, yes, no) => find_statement(yes, line).or_else(|| find_statement(no, line)),
            Stmt::Eval(cases, otherwise) => cases
                .iter()
                .find_map(|(_, body)| find_statement(body, line))
                .or_else(|| find_statement(otherwise, line)),
            Stmt::While(_, body) | Stmt::Repeat(body, _) | Stmt::For(_, _, _, _, body) => {
                find_statement(body, line)
            }
            _ => None,
        };
        if nested.is_some() {
            return nested;
        }
    }
    None
}
