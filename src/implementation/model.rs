use std::collections::{HashMap, HashSet};
use std::fmt;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum TypeSpec {
    Number,
    String,
    Boolean,
    Array(Vec<Option<usize>>, Box<TypeSpec>),
    Record(Vec<(String, TypeSpec)>),
}

#[derive(Clone, Debug)]
pub struct Program {
    pub(super) declarations: Vec<(usize, super::SourceInfo)>,
    pub(super) variables: HashMap<String, Value>,
    pub(super) variable_types: HashMap<String, TypeSpec>,
    pub(super) constants: HashSet<String>,
    pub(super) initializers: Vec<(String, Expr, bool)>,
    pub(super) body: Vec<Stmt>,
    pub(super) routines: HashMap<String, Routine>,
}

#[derive(Clone, Debug)]
pub(super) struct Routine {
    pub(super) name: String,
    pub(super) parameters: Vec<Parameter>,
    pub(super) locals: HashMap<String, Value>,
    pub(super) local_types: HashMap<String, TypeSpec>,
    pub(super) constants: HashSet<String>,
    pub(super) initializers: Vec<(String, Expr, bool)>,
    pub(super) body: Vec<Stmt>,
    pub(super) returns_type: Option<TypeSpec>,
}

#[derive(Clone, Debug)]
pub(super) struct Parameter {
    pub(super) name: String,
    pub(super) by_reference: bool,
    pub(super) type_spec: TypeSpec,
}

#[derive(Clone, Debug)]
pub(super) enum Stmt {
    Located(Span, Box<Stmt>),
    Assign(Target, Expr),
    Read(Vec<Target>),
    Print(Vec<Expr>),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    Eval(Vec<(Expr, Vec<Stmt>)>, Vec<Stmt>),
    While(Expr, Vec<Stmt>),
    Repeat(Vec<Stmt>, Expr),
    For(Target, Expr, Expr, Expr, Vec<Stmt>),
    Dim(Target, Value, Vec<Option<usize>>, Vec<Expr>),
    Call(String, Vec<Expr>, usize),
    Return(Option<Expr>),
    ExitLoop,
}

#[derive(Clone, Debug)]
pub(super) enum Target {
    Variable(String),
    Index(String, Vec<Expr>),
    Field(Box<Target>, String),
    NestedIndex(Box<Target>, Vec<Expr>),
}

#[derive(Clone, Debug)]
pub(super) enum Expr {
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
pub(super) enum Unary {
    Negate,
    Positive,
    Not,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Op {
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
    ShortAnd,
    ShortOr,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum TokenKind {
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
    Assign,
    Eq,
    ShortAnd,
    ShortOr,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Eof,
}

#[derive(Clone, Debug)]
pub(super) struct Token {
    pub(super) kind: TokenKind,
    pub(super) column: usize,
    pub(super) end_column: usize,
}
