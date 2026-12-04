#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub span: Span,
    pub message: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: {}",
            self.span.line, self.span.column, self.message
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    String(String),
    Boolean(bool),
    Array(Vec<Value>),
    Record(Vec<(String, Value)>),
    ArrayLiteral { values: Vec<Value>, fill: bool },
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(n) if n.fract() == 0.0 && n.abs() < i64::MAX as f64 => {
                write!(f, "{}", *n as i64)
            }
            Self::Number(n) => write!(f, "{n}"),
            Self::String(s) => f.write_str(s),
            Self::Boolean(b) => write!(f, "{}", if *b { "TRUE" } else { "FALSE" }),
            Self::Array(values) => {
                for (i, value) in values.iter().enumerate() {
                    if i > 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "{value}")?;
                }
                Ok(())
            }
            Self::ArrayLiteral { values, .. } => {
                for (i, value) in values.iter().enumerate() {
                    if i > 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "{value}")?;
                }
                Ok(())
            }
            Self::Record(fields) => {
                for (i, (_, value)) in fields.iter().enumerate() {
                    if i > 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "{value}")?;
                }
                Ok(())
            }
        }
    }
}

#[derive(Clone, Debug)]
enum TypeSpec {
    Number,
    String,
    Boolean,
    Array(Vec<Option<usize>>, Box<TypeSpec>),
    Record(Vec<(String, TypeSpec)>),
}

#[derive(Clone, Debug)]
pub struct Program {
    variables: HashMap<String, Value>,
    constants: HashSet<String>,
    initializers: Vec<(String, Expr, bool)>,
    body: Vec<Stmt>,
    routines: HashMap<String, Routine>,
    line_columns: HashMap<usize, usize>,
}

#[derive(Clone, Debug)]
struct Routine {
    name: String,
    parameters: Vec<Parameter>,
    locals: HashMap<String, Value>,
    constants: HashSet<String>,
    initializers: Vec<(String, Expr, bool)>,
    body: Vec<Stmt>,
    returns_type: Option<TypeSpec>,
}

#[derive(Clone, Debug)]
struct Parameter {
    name: String,
    by_reference: bool,
    type_spec: TypeSpec,
}

#[derive(Clone, Debug)]
enum Stmt {
    Located(usize, Box<Stmt>),
    Assign(Target, Expr),
    Read(Vec<Target>),
    Print(Vec<Expr>),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    Eval(Vec<(Expr, Vec<Stmt>)>, Vec<Stmt>),
    While(Expr, Vec<Stmt>),
    Repeat(Vec<Stmt>, Expr),
    For(String, Expr, Expr, Expr, Vec<Stmt>),
    Dim(Target, Value, Vec<Option<usize>>, Vec<Expr>),
    Call(String, Vec<Expr>, usize),
    Return(Option<Expr>),
}

#[derive(Clone, Debug)]
enum Target {
    Variable(String),
    Index(String, Vec<Expr>),
    Field(Box<Target>, String),
    NestedIndex(Box<Target>, Vec<Expr>),
}

#[derive(Clone, Debug)]
enum Expr {
    Number(f64),
    String(String),
    Boolean(bool),
    Variable(String),
    Index(String, Vec<Expr>),
    Field(Box<Expr>, String),
    NestedIndex(Box<Expr>, Vec<Expr>),
    ArrayLiteral(Vec<Option<Expr>>),
    Unary(Unary, Box<Expr>),
    Binary(Box<Expr>, Op, Box<Expr>),
    Call(String, Vec<Expr>, usize),
}

#[derive(Clone, Copy, Debug)]
enum Unary {
    Negate,
    Positive,
    Not,
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Clone, Debug, PartialEq)]
enum TokenKind {
    Number(f64),
    String(String),
    Name(String),
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Dot,
    Ellipsis,
    Comma,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Eof,
}

#[derive(Clone, Debug)]
struct Token {
    kind: TokenKind,
    column: usize,
}
