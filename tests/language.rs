use std::collections::HashMap;

use potoo_sl_interpreter::{Host, HostResponse, Interpreter, Program, Value, parse};

#[derive(Default)]
struct TraceHost {
    steps: Vec<(usize, usize, HashMap<String, Value>)>,
}

impl Host for TraceHost {
    fn input(&mut self) -> Result<String, String> {
        Ok(String::new())
    }

    fn output(&mut self, _text: &str) -> Result<(), String> {
        Ok(())
    }

    fn on_line(
        &mut self,
        line: usize,
        column: usize,
        variables: &HashMap<String, Value>,
    ) -> Result<(), String> {
        self.steps.push((line, column, variables.clone()));
        Ok(())
    }
}

fn traced_program(source: &str) -> (Program, TraceHost) {
    (
        parse(source).expect("SL sample should parse"),
        TraceHost::default(),
    )
}

#[test]
fn public_api_parses_one_based_array_program() {
    parse("programa arreglo\nvar\nvalues: vector [2] numerico\ninicio\nvalues[1] = 7\nimprimir(values[1])\nfin")
        .expect("one-based array program should parse");
}

#[test]
fn host_receives_statement_locations_and_current_variables() {
    let source = "programa ejemplo\nvar\nx: numerico\ninicio\n  x = 1\n  imprimir(x)\nfin";
    let (program, host) = traced_program(source);
    let mut interpreter = Interpreter::new(host);
    interpreter
        .run(&program)
        .expect("traced SL program should run");

    let steps = &interpreter.host().steps;
    assert_eq!(steps.len(), 2);
    assert_eq!((steps[0].0, steps[0].1), (5, 3));
    assert_eq!((steps[1].0, steps[1].1), (6, 3));
    assert_eq!(steps[1].2.get("x"), Some(&Value::Number(1.0)));
}

#[test]
fn empty_loop_iterations_do_not_emit_source_events() {
    let source =
        "programa ejemplo\nvar\ni: numerico\ninicio\ndesde i=1 hasta 1000 {\n}\nimprimir(i)\nfin";
    let (program, host) = traced_program(source);
    let mut interpreter = Interpreter::new(host);
    let execution = interpreter.run(&program).unwrap();
    assert!(execution.executed_statements >= 1000);
    assert_eq!(interpreter.host().steps.len(), 2);
}

#[derive(Default)]
struct CancelHost {
    checks: usize,
    cancel_at: usize,
    lines: Vec<usize>,
    output: String,
}

impl Host for CancelHost {
    fn input(&mut self) -> Result<String, String> {
        Ok(String::new())
    }

    fn output(&mut self, text: &str) -> Result<(), String> {
        self.output.push_str(text);
        Ok(())
    }

    fn check_stop(&mut self) -> Result<(), String> {
        self.checks += 1;
        if self.cancel_at != 0 && self.checks >= self.cancel_at {
            Err("host cancelled".into())
        } else {
            Ok(())
        }
    }

    fn on_line(
        &mut self,
        line: usize,
        _column: usize,
        _variables: &HashMap<String, Value>,
    ) -> Result<(), String> {
        self.lines.push(line);
        Ok(())
    }
}

#[test]
fn cancellation_checks_empty_and_nonempty_loops_without_debug_events() {
    for (body, expected_lines) in [
        ("mientras TRUE {\n}", vec![5]),
        ("repetir\nhasta FALSE", vec![5]),
        ("desde i=1 hasta 1000 {\n}", vec![5]),
        ("mientras TRUE {\ni = i + 1\n}", vec![5, 6, 6]),
    ] {
        let source =
            format!("programa ejemplo\nvar\ni: numerico\ninicio\n{body}\nimprimir(i)\nfin");
        let program = parse(&source).unwrap();
        let mut interpreter = Interpreter::new(CancelHost {
            cancel_at: 7,
            ..CancelHost::default()
        });
        let error = interpreter.run(&program).unwrap_err();
        assert_eq!(error.message, "host cancelled");
        assert_eq!(interpreter.host().checks, 7);
        assert_eq!(interpreter.host().lines, expected_lines);
        assert!(interpreter.host().output.is_empty());
    }
}

#[test]
fn cancellation_inside_a_function_unwinds_the_call() {
    let source = "programa ejemplo\nvar\nx: numerico\ninicio\nx = f()\nimprimir(x)\nfin\nsubrutina f() retorna numerico\ninicio\nmientras TRUE {\n}\nretorna 1\nfin";
    let program = parse(source).unwrap();
    let mut interpreter = Interpreter::new(CancelHost {
        cancel_at: 8,
        ..CancelHost::default()
    });
    let error = interpreter.run(&program).unwrap_err();
    assert_eq!(error.message, "host cancelled");
    assert_eq!(interpreter.host().lines, [5, 10]);
    assert!(interpreter.host().output.is_empty());
}

#[test]
fn checks_do_not_change_normal_execution_or_step_limits() {
    let source =
        "programa ejemplo\nvar\ni: numerico\ninicio\ndesde i=1 hasta 3 {\nimprimir(i)\n}\nfin";
    let program = parse(source).unwrap();
    let mut interpreter = Interpreter::new(CancelHost::default());
    let execution = interpreter.run(&program).unwrap();
    assert_eq!(interpreter.host().output, "123");
    assert_eq!(interpreter.host().lines, [5, 6, 6, 6]);
    assert_eq!(interpreter.host().checks, execution.executed_statements);
    let mut limited = Interpreter::new(CancelHost::default()).with_step_limit(2);
    assert_eq!(
        limited.run(&program).unwrap_err().message,
        "execution step limit exceeded"
    );
}

#[test]
fn nested_routine_calls_restore_reference_parameters_and_hide_locals() {
    let source = "programa rotinas\nvar\ntotal: numerico\ninicio\ntotal = 1\nouter(total)\nfin\nsubrutina outer(ref value: numerico)\nlocal: numerico\ninicio\nlocal = 20\ntotal = total + 2\ninner(value)\nvalue = value + 1\nfin\nsubrutina inner(ref value: numerico)\ninicio\nvalue = value + 10\nfin";
    let program = parse(source).expect("nested routine sample should parse");
    let mut interpreter = Interpreter::new(TraceHost::default());
    let execution = interpreter
        .run(&program)
        .expect("nested routine sample should run");

    assert_eq!(execution.variables.get("total"), Some(&Value::Number(14.0)));
    assert!(!execution.variables.contains_key("local"));
    assert!(!execution.variables.contains_key("value"));
}

#[test]
fn recursive_function_calls_restore_shadowed_parameters() {
    let source = "programa recursao\nvar\nresult: numerico\ninicio\nresult = factorial(5)\nfin\nsubrutina factorial(n: numerico) retorna numerico\ninicio\nsi (n <= 1) {\nretorna 1\n}\nretorna n * factorial(n - 1)\nfin";
    let program = parse(source).expect("recursive function sample should parse");
    let mut interpreter = Interpreter::new(TraceHost::default());
    let execution = interpreter
        .run(&program)
        .expect("recursive function sample should run");

    assert_eq!(
        execution.variables.get("result"),
        Some(&Value::Number(120.0))
    );
    assert!(!execution.variables.contains_key("n"));
}

#[derive(Default)]
struct EnvironmentTraceHost {
    calls: Vec<(String, Vec<Value>)>,
}

impl Host for EnvironmentTraceHost {
    fn input(&mut self) -> Result<String, String> {
        Ok(String::new())
    }

    fn output(&mut self, _text: &str) -> Result<(), String> {
        Ok(())
    }

    fn environment(
        &mut self,
        operation: &str,
        arguments: &[Value],
    ) -> Result<HostResponse, String> {
        self.calls.push((operation.to_owned(), arguments.to_vec()));
        let out_parameters = if operation == "get_color" {
            vec![(0, Value::Number(7.0)), (1, Value::Number(2.0))]
        } else {
            Vec::new()
        };
        let value = (operation == "runcmd").then_some(Value::Number(0.0));
        Ok(HostResponse {
            value,
            out_parameters,
        })
    }
}

#[test]
fn environment_builtins_preserve_host_order_and_output_references() {
    let source = "programa ambiente\nvar\nforeground: numerico\nbackground: numerico\nstatus: numerico\ninicio\nforeground = 0\nbackground = 0\nget_color(foreground, background)\nstatus = runcmd(\"echo SL\")\nfin";
    let program = parse(source).expect("environment sample should parse");
    let mut interpreter = Interpreter::new(EnvironmentTraceHost::default());
    let execution = interpreter
        .run(&program)
        .expect("environment sample should run");

    assert_eq!(
        interpreter.host().calls,
        vec![
            (
                "get_color".to_owned(),
                vec![Value::Number(0.0), Value::Number(0.0)]
            ),
            (
                "runcmd".to_owned(),
                vec![Value::String("echo SL".to_owned())]
            )
        ]
    );
    assert_eq!(
        execution.variables.get("foreground"),
        Some(&Value::Number(7.0))
    );
    assert_eq!(
        execution.variables.get("background"),
        Some(&Value::Number(2.0))
    );
    assert_eq!(execution.variables.get("status"), Some(&Value::Number(0.0)));
}

struct CommandHost {
    available: bool,
    warnings: Vec<String>,
    output: String,
}

impl Host for CommandHost {
    fn input(&mut self) -> Result<String, String> {
        Ok(String::new())
    }

    fn output(&mut self, text: &str) -> Result<(), String> {
        self.output.push_str(text);
        Ok(())
    }

    fn on_warning(&mut self, message: &str) {
        self.warnings.push(message.to_owned());
    }

    fn environment(
        &mut self,
        operation: &str,
        _arguments: &[Value],
    ) -> Result<HostResponse, String> {
        assert_eq!(operation, "runcmd");
        if self.available {
            Ok(HostResponse {
                value: Some(Value::Number(127.0)),
                out_parameters: Vec::new(),
            })
        } else {
            Err("command execution is unavailable".to_owned())
        }
    }
}

#[test]
fn runcmd_reports_unavailable_commands_without_stopping_the_program() {
    let program = parse("programa comando\nvar\nstatus: numerico\ninicio\nstatus = runcmd(\"missing\")\nimprimir(status)\nimprimir(\"continua\")\nfin")
        .expect("command sample should parse");
    for available in [false, true] {
        let mut interpreter = Interpreter::new(CommandHost {
            available,
            warnings: Vec::new(),
            output: String::new(),
        });
        let execution = interpreter
            .run(&program)
            .expect("execution should continue");
        assert_eq!(
            execution.variables.get("status"),
            Some(&Value::Number(127.0))
        );
        assert_eq!(interpreter.host().output, "127continua");
        if available {
            assert!(interpreter.host().warnings.is_empty());
        } else {
            assert_eq!(interpreter.host().warnings.len(), 1);
            let warning = &interpreter.host().warnings[0];
            assert!(warning.contains("runcmd"));
            assert!(warning.contains("127"));
            assert!(warning.contains("command execution is unavailable"));
        }
    }
}

#[test]
fn continued_and_separated_statements_keep_physical_unicode_columns() {
    let source =
        "programa prueba\nvar\nx: numerico\ninicio\nx=1 +\n   2; imprimir(\"ñ\"); x=4\nfin";
    let program = parse(source).unwrap();
    let mut interpreter = Interpreter::new(TraceHost::default());
    interpreter.run(&program).unwrap();
    let locations: Vec<_> = interpreter
        .host()
        .steps
        .iter()
        .map(|(line, column, _)| (*line, *column))
        .collect();
    assert_eq!(locations, [(5, 1), (6, 7), (6, 22)]);
}
