use super::*;
use crate::implementation::runtime::targets::{
    indexed_type, target_from_expression, type_of_target_with,
};

#[derive(Clone)]
enum Type {
    Value(TypeSpec),
    Literal(Vec<Type>, bool),
    Void,
}

fn same(expected: &TypeSpec, actual: &Type) -> bool {
    match actual {
        Type::Value(actual) => compatible(expected, actual),
        Type::Literal(values, fill) => match expected {
            TypeSpec::Array(shape, element) if !shape.is_empty() => {
                let length_ok = match shape[0] {
                    Some(length) => {
                        if *fill {
                            !values.is_empty() && values.len() <= length
                        } else {
                            values.len() == length
                        }
                    }
                    None => !fill,
                };
                let item = if shape.len() == 1 {
                    (**element).clone()
                } else {
                    TypeSpec::Array(shape[1..].to_vec(), element.clone())
                };
                length_ok && values.iter().all(|value| same(&item, value))
            }
            TypeSpec::Record(fields) if !fill && fields.len() == values.len() => fields
                .iter()
                .zip(values)
                .all(|((_, spec), value)| same(spec, value)),
            _ => false,
        },
        Type::Void => false,
    }
}

fn compatible(expected: &TypeSpec, actual: &TypeSpec) -> bool {
    match (expected, actual) {
        (TypeSpec::Array(a, at), TypeSpec::Array(b, bt)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(a, b)| a.is_none() || b.is_none() || a == b)
                && compatible(at, bt)
        }
        (TypeSpec::Record(a), TypeSpec::Record(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|((an, at), (bn, bt))| an == bn && compatible(at, bt))
        }
        _ => expected == actual,
    }
}

fn scalar(ty: &Type) -> Option<TypeSpec> {
    match ty {
        Type::Value(spec @ (TypeSpec::Number | TypeSpec::String | TypeSpec::Boolean)) => {
            Some(spec.clone())
        }
        _ => None,
    }
}

pub(super) fn validate(program: &Program) -> Result<(), Diagnostic> {
    let mut checker = Checker {
        program,
        variables: program.variable_types.clone(),
        global: None,
        line: 1,
        column: 1,
        result: None,
        in_routine: false,
        loop_depth: 0,
    };
    checker.initializers(&program.initializers)?;
    checker.block(&program.body)?;
    let global = std::mem::take(&mut checker.variables);
    checker.global = Some(&global);
    let mut routines: Vec<_> = program.routines.values().collect();
    routines.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    for routine in routines {
        checker.variables.clone_from(&routine.local_types);
        for parameter in &routine.parameters {
            checker
                .variables
                .insert(parameter.name.clone(), parameter.type_spec.clone());
        }
        checker.result = routine.returns_type.clone();
        checker.in_routine = true;
        checker.loop_depth = 0;
        checker.initializers(&routine.initializers)?;
        checker.block(&routine.body)?;
    }
    Ok(())
}

struct Checker<'a> {
    program: &'a Program,
    variables: HashMap<String, TypeSpec>,
    global: Option<&'a HashMap<String, TypeSpec>>,
    line: usize,
    column: usize,
    result: Option<TypeSpec>,
    in_routine: bool,
    loop_depth: usize,
}

impl Checker<'_> {
    fn variable(&self, name: &str) -> Option<&TypeSpec> {
        self.variables
            .get(name)
            .or_else(|| self.global.and_then(|global| global.get(name)))
    }
    fn error(&self, message: impl Into<String>) -> Diagnostic {
        diagnostic(self.line, self.column, message)
    }
    fn require(&self, actual: &Type, expected: &TypeSpec) -> Result<(), Diagnostic> {
        if same(expected, actual) {
            Ok(())
        } else {
            Err(self.error(format!("expected {expected:?}")))
        }
    }
    fn initializers(&mut self, initializers: &[(String, Expr, bool)]) -> Result<(), Diagnostic> {
        for (name, expression, infer) in initializers {
            let ty = self.expression(expression)?;
            if *infer {
                let spec =
                    scalar(&ty).ok_or_else(|| self.error("inferred initializer must be scalar"))?;
                self.variables.insert(name.clone(), spec);
            } else {
                let spec = self
                    .variable(name)
                    .ok_or_else(|| self.error(format!("undefined variable `{name}`")))?;
                self.require(&ty, spec)?;
            }
        }
        Ok(())
    }
    fn target(&self, target: &Target) -> Result<TypeSpec, Diagnostic> {
        match target {
            Target::Index(_, indices) | Target::NestedIndex(_, indices) => {
                for index in indices {
                    self.require(&self.expression(index)?, &TypeSpec::Number)?;
                }
                if let Target::NestedIndex(base, _) = target {
                    self.target(base)?;
                }
            }
            Target::Field(base, _) => {
                self.target(base)?;
            }
            _ => {}
        }
        type_of_target_with(target, &|name| self.variable(name).cloned())
            .ok_or_else(|| self.error("undefined or invalid assignment target"))
    }
    fn expression(&self, expression: &Expr) -> Result<Type, Diagnostic> {
        use TypeSpec::{Boolean, Number, String as Text};
        let value = match expression {
            Expr::Number(_) => Number,
            Expr::String(_) => Text,
            Expr::Boolean(_) => Boolean,
            Expr::Variable(name) => self
                .variable(name)
                .cloned()
                .ok_or_else(|| self.error(format!("undefined variable `{name}`")))?,
            Expr::Index(name, indices) => {
                self.target(&Target::Index(name.clone(), indices.clone()))?
            }
            Expr::Field(base, field) => match self.expression(base)? {
                Type::Value(TypeSpec::Record(fields)) => fields
                    .into_iter()
                    .find(|(name, _)| name == field)
                    .map(|(_, spec)| spec)
                    .ok_or_else(|| self.error(format!("unknown record field `{field}`")))?,
                _ => return Err(self.error("field access requires a record")),
            },
            Expr::NestedIndex(base, indices) => {
                for index in indices {
                    self.require(&self.expression(index)?, &Number)?;
                }
                match self.expression(base)? {
                    Type::Value(spec) => indexed_type(spec, indices.len())
                        .ok_or_else(|| self.error("invalid index"))?,
                    _ => return Err(self.error("invalid index")),
                }
            }
            Expr::ArrayLiteral(items) => {
                let values = items
                    .iter()
                    .flatten()
                    .map(|item| self.expression(item))
                    .collect::<Result<Vec<_>, _>>()?;
                return Ok(Type::Literal(values, items.iter().any(Option::is_none)));
            }
            Expr::Unary(operator, operand) => {
                let ty = self.expression(operand)?;
                let expected = if matches!(operator, Unary::Not) {
                    Boolean
                } else {
                    Number
                };
                self.require(&ty, &expected)?;
                expected
            }
            Expr::Binary(left, operator, right) => {
                let left = self.expression(left)?;
                let right = self.expression(right)?;
                match operator {
                    Op::And | Op::Or | Op::ShortAnd | Op::ShortOr => {
                        self.require(&left, &Boolean)?;
                        self.require(&right, &Boolean)?;
                        Boolean
                    }
                    Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge => {
                        let a = scalar(&left)
                            .ok_or_else(|| self.error("comparison requires scalar values"))?;
                        let b = scalar(&right)
                            .ok_or_else(|| self.error("comparison requires scalar values"))?;
                        if a != b {
                            return Err(self.error("comparison operands must have the same type"));
                        }
                        Boolean
                    }
                    Op::Add if scalar(&left) == Some(Text) && scalar(&right) == Some(Text) => Text,
                    _ => {
                        self.require(&left, &Number)?;
                        self.require(&right, &Number)?;
                        Number
                    }
                }
            }
            Expr::Call(name, args, _) => return self.call(name, args),
        };
        Ok(Type::Value(value))
    }
    fn call(&self, name: &str, args: &[Expr]) -> Result<Type, Diagnostic> {
        use TypeSpec::{Boolean as B, Number as N, String as S};
        let arity = |min: usize, max: usize| {
            if (min..=max).contains(&args.len()) {
                Ok(())
            } else {
                Err(self.error(format!("wrong number of arguments for `{name}`")))
            }
        };
        let argument =
            |index: usize, spec: &TypeSpec| self.require(&self.expression(&args[index])?, spec);
        let target = |index: usize| {
            let target = target_from_expression(&args[index])
                .ok_or_else(|| self.error("a writable argument is required"))?;
            self.target(&target)
        };
        let result = match name {
            "abs" | "sqrt" | "sin" | "cos" | "tan" | "arctan" | "exp" | "log" | "int" | "ascii" => {
                arity(1, 1)?;
                argument(0, &N)?;
                if name == "ascii" { S } else { N }
            }
            "strlen" | "ord" | "val" | "lower" | "upper" => {
                arity(1, 1)?;
                argument(0, &S)?;
                if matches!(name, "lower" | "upper") {
                    S
                } else {
                    N
                }
            }
            "alen" => {
                arity(1, 1)?;
                if !matches!(
                    self.expression(&args[0])?,
                    Type::Value(TypeSpec::Array(..)) | Type::Literal(..)
                ) {
                    return Err(self.error("alen expects an array"));
                }
                N
            }
            "str" => {
                arity(1, 4)?;
                for index in 0..args.len().min(3) {
                    argument(index, &N)?;
                }
                if args.len() == 4 {
                    argument(3, &S)?;
                }
                S
            }
            "pos" | "substr" => {
                arity(2, 3)?;
                argument(0, &S)?;
                if name == "pos" {
                    argument(1, &S)?;
                } else {
                    argument(1, &N)?;
                }
                if args.len() == 3 {
                    argument(2, &N)?;
                }
                if name == "pos" { N } else { S }
            }
            "strdup" => {
                arity(2, 2)?;
                argument(0, &S)?;
                argument(1, &N)?;
                S
            }
            "max" | "min" => {
                arity(2, 2)?;
                let left = scalar(&self.expression(&args[0])?)
                    .ok_or_else(|| self.error("scalar argument expected"))?;
                argument(1, &left)?;
                left
            }
            "ifval" => {
                arity(3, 3)?;
                argument(0, &B)?;
                let branch = scalar(&self.expression(&args[1])?)
                    .ok_or_else(|| self.error("ifval requires scalar branches"))?;
                argument(2, &branch)?;
                branch
            }
            "inc" | "dec" => {
                arity(1, 2)?;
                if target(0)? != N {
                    return Err(self.error("inc and dec require a numeric target"));
                }
                if args.len() == 2 {
                    argument(1, &N)?;
                }
                N
            }
            "swap" | "intercambiar" => {
                arity(2, 2)?;
                if !compatible(&target(0)?, &target(1)?) {
                    return Err(self.error("swap targets must have compatible types"));
                }
                return Ok(Type::Void);
            }
            "random" => {
                arity(1, 2)?;
                for i in 0..args.len() {
                    argument(i, &N)?;
                }
                N
            }
            "pcount" | "sec" => {
                arity(0, 0)?;
                N
            }
            "paramval" => {
                arity(1, 1)?;
                argument(0, &N)?;
                S
            }
            "get_ifs" | "get_ofs" => {
                arity(0, 0)?;
                S
            }
            "set_ifs" | "set_ofs" => {
                arity(1, 1)?;
                argument(0, &S)?;
                return Ok(Type::Void);
            }
            "eof" => {
                arity(0, 0)?;
                B
            }
            "set_stdin" | "runcmd" => {
                arity(1, 1)?;
                argument(0, &S)?;
                if name == "runcmd" { N } else { B }
            }
            "set_stdout" => {
                arity(1, 2)?;
                for i in 0..args.len() {
                    argument(i, &S)?;
                }
                B
            }
            "readkey" => {
                arity(0, 1)?;
                if !args.is_empty() {
                    argument(0, &N)?;
                }
                N
            }
            "beep" => {
                arity(0, 2)?;
                for i in 0..args.len() {
                    argument(i, &N)?;
                }
                return Ok(Type::Void);
            }
            "cls" => {
                arity(0, 0)?;
                return Ok(Type::Void);
            }
            "terminar" => {
                arity(0, 1)?;
                if !args.is_empty() {
                    argument(0, &S)?;
                }
                return Ok(Type::Void);
            }
            "get_color" | "get_curpos" | "get_scrsize" => {
                arity(2, 2)?;
                for i in 0..2 {
                    if target(i)? != N {
                        return Err(self.error("numeric output target expected"));
                    }
                }
                return Ok(Type::Void);
            }
            "set_color" | "set_curpos" => {
                arity(2, 2)?;
                argument(0, &N)?;
                argument(1, &N)?;
                return Ok(Type::Void);
            }
            _ => {
                let routine = self
                    .program
                    .routines
                    .get(name)
                    .ok_or_else(|| self.error(format!("undefined subroutine `{name}`")))?;
                arity(routine.parameters.len(), routine.parameters.len())?;
                for (index, parameter) in routine.parameters.iter().enumerate() {
                    if parameter.by_reference {
                        if !compatible(&parameter.type_spec, &target(index)?) {
                            return Err(self.error("reference argument has the wrong type"));
                        }
                    } else {
                        argument(index, &parameter.type_spec)?;
                    }
                }
                return Ok(routine.returns_type.clone().map_or(Type::Void, Type::Value));
            }
        };
        Ok(Type::Value(result))
    }
    fn block(&mut self, statements: &[Stmt]) -> Result<(), Diagnostic> {
        for statement in statements {
            self.statement(statement)?;
        }
        Ok(())
    }
    fn loop_body(&mut self, body: &[Stmt]) -> Result<(), Diagnostic> {
        self.loop_depth += 1;
        let result = self.block(body);
        self.loop_depth -= 1;
        result
    }

    fn statement(&mut self, statement: &Stmt) -> Result<(), Diagnostic> {
        use TypeSpec::{Boolean, Number};
        match statement {
            Stmt::Located(span, statement) => {
                self.line = span.line;
                self.column = span.column;
                self.statement(statement)?;
            }
            Stmt::Assign(target, expression) => {
                self.require(&self.expression(expression)?, &self.target(target)?)?
            }
            Stmt::Read(targets) => {
                for target in targets {
                    self.target(target)?;
                }
            }
            Stmt::Print(expressions) => {
                for expression in expressions {
                    if matches!(self.expression(expression)?, Type::Void) {
                        return Err(self.error("cannot print a procedure"));
                    }
                }
            }
            Stmt::If(condition, yes, no) => {
                self.require(&self.expression(condition)?, &Boolean)?;
                self.block(yes)?;
                self.block(no)?;
            }
            Stmt::Eval(cases, otherwise) => {
                for (condition, body) in cases {
                    self.require(&self.expression(condition)?, &Boolean)?;
                    self.block(body)?;
                }
                self.block(otherwise)?;
            }
            Stmt::While(condition, body) | Stmt::Repeat(body, condition) => {
                self.require(&self.expression(condition)?, &Boolean)?;
                self.loop_body(body)?;
            }
            Stmt::For(target, start, end, step, body) => {
                if self.target(target)? != Number {
                    return Err(self.error("numeric loop target expected"));
                }
                for value in [start, end, step] {
                    self.require(&self.expression(value)?, &Number)?;
                }
                self.loop_body(body)?;
            }
            Stmt::Dim(target, _, _, dimensions) => {
                if !matches!(self.target(target)?, TypeSpec::Array(..)) {
                    return Err(self.error("dim requires an array"));
                }
                for dimension in dimensions {
                    self.require(&self.expression(dimension)?, &Number)?;
                }
            }
            Stmt::Call(name, args, _) => {
                self.call(name, args)?;
            }
            Stmt::ExitLoop if self.loop_depth == 0 => {
                return Err(self.error("`salir` is only valid inside a loop"));
            }
            Stmt::ExitLoop => {}
            Stmt::Return(_) if !self.in_routine => {
                return Err(self.error("retorna is only valid inside a subroutine"));
            }
            Stmt::Return(value) => match (&self.result, value) {
                (Some(spec), Some(value)) => self.require(&self.expression(value)?, spec)?,
                (None, None) => {}
                _ => return Err(self.error("return does not match subroutine")),
            },
        }
        Ok(())
    }
}
