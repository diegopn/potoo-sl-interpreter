use potoo_sl_interpreter::{Host, Interpreter, parse};

#[derive(Default)]
struct Output(String);
impl Host for Output {
    fn input(&mut self) -> Result<String, String> {
        Ok(String::new())
    }
    fn output(&mut self, text: &str) -> Result<(), String> {
        self.0.push_str(text);
        Ok(())
    }
}

#[test]
fn words_evaluate_both_sides_and_symbols_short_circuit() {
    let source = r#"var
n: numerico
inicio
n = 0
imprimir(FALSE and probe(n), TRUE or probe(n))
imprimir(FALSE && probe(n), TRUE || probe(n))
imprimir(TRUE && probe(n), FALSE || probe(n))
imprimir(":", n)
fin
sub probe(ref n: numerico) retorna logico
inicio
n = n + 1
retorna TRUE
fin"#;
    let program = parse(source).unwrap();
    let mut interpreter = Interpreter::new(Output::default());
    interpreter.run(&program).unwrap();
    assert_eq!(interpreter.host_mut().0, "FALSETRUEFALSETRUETRUETRUE:4");
}

#[test]
fn short_circuit_applies_to_constants_and_nested_expressions() {
    let source = r#"const
A = FALSE && (1 / 0 == 0)
B = TRUE || (1 / 0 == 0)
C = (FALSE && (1 / 0 == 0)) or TRUE
inicio
imprimir(A, B, C)
fin"#;
    let program = parse(source).unwrap();
    let mut interpreter = Interpreter::new(Output::default());
    interpreter.run(&program).unwrap();
    assert_eq!(interpreter.host_mut().0, "FALSETRUETRUE");
    for expression in [
        "FALSE and (1 / 0 == 0)",
        "TRUE or (1 / 0 == 0)",
        "FALSE && 1",
        "TRUE || missing",
    ] {
        assert!(
            parse(&format!("const\nX = {expression}\ninicio\nfin")).is_err(),
            "{expression}"
        );
    }
}

#[test]
fn skipped_operands_are_still_type_checked() {
    for expression in ["FALSE && 1", "TRUE || missing"] {
        assert!(
            parse(&format!("inicio\nimprimir({expression})\nfin")).is_err(),
            "{expression}"
        );
    }
    for source in [
        "inicio\nimprimir(FALSE and (1 / 0 == 0))\nfin",
        "inicio\nimprimir(TRUE or (1 / 0 == 0))\nfin",
    ] {
        let program = parse(source).unwrap();
        assert!(Interpreter::new(Output::default()).run(&program).is_err());
    }
}

#[test]
fn only_supported_symbols_are_accepted_outside_text() {
    for (expression, symbol, word) in [("!FALSE", "!", "not"), ("TRUE != FALSE", "!=", "<>")] {
        let errors = parse(&format!("inicio\nimprimir({expression})\nfin")).unwrap_err();
        assert!(
            errors[0].message.contains(&format!("`{word}`")),
            "{}",
            errors[0]
        );
        assert!(
            errors[0].message.contains(&format!("`{symbol}`")),
            "{}",
            errors[0]
        );
    }
    for expression in ["TRUE & FALSE", "TRUE | FALSE"] {
        assert!(parse(&format!("inicio\nimprimir({expression})\nfin")).is_err());
    }
    parse("inicio\nimprimir(\"&& || !\", TRUE and not FALSE or FALSE) // && || !\nfin").unwrap();
}
