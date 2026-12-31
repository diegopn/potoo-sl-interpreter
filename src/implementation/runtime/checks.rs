use super::*;

pub(in crate::implementation) fn validate_constant_reference_arguments(
    program: &Program,
) -> Result<(), Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    let globals = |name: &str| program.constants.contains(name);
    check_block_constant_reference_arguments(
        &program.body,
        &globals,
        &program.routines,
        &mut diagnostics,
    );
    for (_, expression, _) in &program.initializers {
        check_expr_constant_reference_arguments(
            expression,
            &globals,
            &program.routines,
            &mut diagnostics,
        );
    }
    for routine in program.routines.values() {
        let parameters: HashSet<&str> = routine
            .parameters
            .iter()
            .map(|parameter| parameter.name.as_str())
            .collect();
        let constants = |name: &str| {
            routine.constants.contains(name)
                || (program.constants.contains(name)
                    && !routine.locals.contains_key(name)
                    && !parameters.contains(name))
        };
        for (_, expression, _) in &routine.initializers {
            check_expr_constant_reference_arguments(
                expression,
                &constants,
                &program.routines,
                &mut diagnostics,
            );
        }
        check_block_constant_reference_arguments(
            &routine.body,
            &constants,
            &program.routines,
            &mut diagnostics,
        );
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

pub(super) fn check_block_constant_reference_arguments(
    statements: &[Stmt],
    constants: &dyn Fn(&str) -> bool,
    routines: &HashMap<String, Routine>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for statement in statements {
        let statement = match statement {
            Stmt::Located(_, statement) => statement.as_ref(),
            statement => statement,
        };
        match statement {
            Stmt::Located(_, _) => {
                unreachable!("located statements are unwrapped before checking")
            }
            Stmt::Assign(_, expression) | Stmt::Return(Some(expression)) => {
                check_expr_constant_reference_arguments(
                    expression,
                    constants,
                    routines,
                    diagnostics,
                );
            }
            Stmt::Read(_) | Stmt::Return(None) | Stmt::ExitLoop => {}
            Stmt::Print(expressions) => {
                for expression in expressions {
                    check_expr_constant_reference_arguments(
                        expression,
                        constants,
                        routines,
                        diagnostics,
                    );
                }
            }
            Stmt::If(condition, then_body, else_body) => {
                check_expr_constant_reference_arguments(
                    condition,
                    constants,
                    routines,
                    diagnostics,
                );
                check_block_constant_reference_arguments(
                    then_body,
                    constants,
                    routines,
                    diagnostics,
                );
                check_block_constant_reference_arguments(
                    else_body,
                    constants,
                    routines,
                    diagnostics,
                );
            }
            Stmt::Eval(cases, otherwise) => {
                for (condition, body) in cases {
                    check_expr_constant_reference_arguments(
                        condition,
                        constants,
                        routines,
                        diagnostics,
                    );
                    check_block_constant_reference_arguments(
                        body,
                        constants,
                        routines,
                        diagnostics,
                    );
                }
                check_block_constant_reference_arguments(
                    otherwise,
                    constants,
                    routines,
                    diagnostics,
                );
            }
            Stmt::While(condition, body) | Stmt::Repeat(body, condition) => {
                check_expr_constant_reference_arguments(
                    condition,
                    constants,
                    routines,
                    diagnostics,
                );
                check_block_constant_reference_arguments(body, constants, routines, diagnostics);
            }
            Stmt::For(_, start, end, step, body) => {
                for expression in [start, end, step] {
                    check_expr_constant_reference_arguments(
                        expression,
                        constants,
                        routines,
                        diagnostics,
                    );
                }
                check_block_constant_reference_arguments(body, constants, routines, diagnostics);
            }
            Stmt::Dim(_, _, _, dimensions) => {
                for expression in dimensions {
                    check_expr_constant_reference_arguments(
                        expression,
                        constants,
                        routines,
                        diagnostics,
                    );
                }
            }
            Stmt::Call(name, arguments, line) => {
                check_constant_reference_call(
                    name,
                    arguments,
                    *line,
                    constants,
                    routines,
                    diagnostics,
                );
                for argument in arguments {
                    check_expr_constant_reference_arguments(
                        argument,
                        constants,
                        routines,
                        diagnostics,
                    );
                }
            }
        }
    }
}

pub(super) fn check_expr_constant_reference_arguments(
    expression: &Expr,
    constants: &dyn Fn(&str) -> bool,
    routines: &HashMap<String, Routine>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    match expression {
        Expr::Index(_, indexes) => {
            for expression in indexes {
                check_expr_constant_reference_arguments(
                    expression,
                    constants,
                    routines,
                    diagnostics,
                );
            }
        }
        Expr::Field(base, _) => {
            check_expr_constant_reference_arguments(base, constants, routines, diagnostics)
        }
        Expr::NestedIndex(base, indexes) => {
            check_expr_constant_reference_arguments(base, constants, routines, diagnostics);
            for expression in indexes {
                check_expr_constant_reference_arguments(
                    expression,
                    constants,
                    routines,
                    diagnostics,
                );
            }
        }
        Expr::ArrayLiteral(expressions) => {
            for expression in expressions.iter().flatten() {
                check_expr_constant_reference_arguments(
                    expression,
                    constants,
                    routines,
                    diagnostics,
                );
            }
        }
        Expr::Unary(_, operand) => {
            check_expr_constant_reference_arguments(operand, constants, routines, diagnostics)
        }
        Expr::Binary(left, _, right) => {
            check_expr_constant_reference_arguments(left, constants, routines, diagnostics);
            check_expr_constant_reference_arguments(right, constants, routines, diagnostics);
        }
        Expr::Call(name, arguments, line) => {
            check_constant_reference_call(name, arguments, *line, constants, routines, diagnostics);
            for argument in arguments {
                check_expr_constant_reference_arguments(argument, constants, routines, diagnostics);
            }
        }
        Expr::Number(_) | Expr::String(_) | Expr::Boolean(_) | Expr::Variable(_) => {}
    }
}

pub(super) fn check_constant_reference_call(
    name: &str,
    arguments: &[Expr],
    line: usize,
    constants: &dyn Fn(&str) -> bool,
    routines: &HashMap<String, Routine>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let routine = routines.get(name);
    for (index, argument) in arguments.iter().enumerate() {
        let by_reference = match routine {
            Some(routine) => routine
                .parameters
                .get(index)
                .is_some_and(|p| p.by_reference),
            None => match name {
                "inc" | "dec" => index == 0,
                "swap" | "intercambiar" | "get_color" | "get_curpos" | "get_scrsize" => index < 2,
                _ => false,
            },
        };
        if !by_reference {
            continue;
        }
        if let Some(constant) = expression_root_name(argument)
            && constants(constant)
        {
            diagnostics.push(diagnostic(
                line,
                1,
                format!("constant `{constant}` cannot be passed to a ref parameter"),
            ));
        }
    }
}

fn expression_root_name(expression: &Expr) -> Option<&str> {
    match expression {
        Expr::Variable(name) | Expr::Index(name, _) => Some(name),
        Expr::Field(base, _) | Expr::NestedIndex(base, _) => expression_root_name(base),
        _ => None,
    }
}
