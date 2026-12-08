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
