use super::*;

pub(in crate::implementation) fn validate_constant_reference_arguments(
    program: &Program,
) -> Result<(), Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    check_block_constant_reference_arguments(
        &program.body,
        &program.constants,
        &program.routines,
        &mut diagnostics,
    );
    for (_, expression, _) in &program.initializers {
        check_expr_constant_reference_arguments(
            expression,
            &program.constants,
            &program.routines,
            &mut diagnostics,
        );
    }
    for routine in program.routines.values() {
        let mut constants = program.constants.clone();
        for name in routine
            .locals
            .keys()
            .chain(routine.parameters.iter().map(|parameter| &parameter.name))
        {
            constants.remove(name);
        }
        constants.extend(routine.constants.iter().cloned());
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
    constants: &HashSet<String>,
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
    constants: &HashSet<String>,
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
    constants: &HashSet<String>,
    routines: &HashMap<String, Routine>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let reference_positions = if let Some(routine) = routines.get(name) {
        routine
            .parameters
            .iter()
            .enumerate()
            .filter_map(|(index, parameter)| parameter.by_reference.then_some(index))
            .collect::<Vec<_>>()
    } else {
        match name {
            "inc" | "dec" => vec![0],
            "swap" | "intercambiar" | "get_color" | "get_curpos" | "get_scrsize" => {
                vec![0, 1]
            }
            _ => Vec::new(),
        }
    };
    for index in reference_positions {
        let Some(argument) = arguments.get(index) else {
            continue;
        };
        let Ok(target) = expression_target(argument) else {
            continue;
        };
        if let Some(constant) = target_root_name(&target)
            && constants.contains(constant)
        {
            diagnostics.push(diagnostic(
                line,
                1,
                format!("constant `{constant}` cannot be passed to a ref parameter"),
            ));
        }
    }
}
