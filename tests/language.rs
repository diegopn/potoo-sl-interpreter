use std::collections::HashMap;

use potoo_sl_interpreter::{Host, Interpreter, Program, Value, parse};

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
