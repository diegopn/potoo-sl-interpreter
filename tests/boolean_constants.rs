use potoo_sl_interpreter::{
    Host, Interpreter, LANGUAGE_KEYWORDS, RESERVED_WORDS, constant_conditions, parse,
};

#[derive(Default)]
struct TestHost {
    input: String,
    output: String,
}

impl Host for TestHost {
    fn input(&mut self) -> Result<String, String> {
        Ok(std::mem::take(&mut self.input))
    }
    fn output(&mut self, text: &str) -> Result<(), String> {
        self.output.push_str(text);
        Ok(())
    }
}

#[test]
fn only_reference_constants_are_predefined_in_source() {
    for name in ["true", "false", "verdadero", "falso"] {
        assert!(!RESERVED_WORDS.contains(&name));
        assert!(!LANGUAGE_KEYWORDS.contains(&name));
    }
    for name in ["TRUE", "FALSE", "SI", "NO"] {
        assert!(RESERVED_WORDS.contains(&name));
        assert!(LANGUAGE_KEYWORDS.contains(&name));
    }
    let source = "var\ntrue, false, verdadero, falso: logico\ninicio\ntrue = FALSE\nfalse = TRUE\nverdadero = NO\nfalso = SI\nsi (true) {\nimprimir(1)\n}\nimprimir(true, \":\", false, \":\", verdadero, \":\", falso)\nfin";
    let program = parse(source).unwrap();
    assert!(constant_conditions(source).is_empty());
    let mut interpreter = Interpreter::new(TestHost::default());
    interpreter.run(&program).unwrap();
    assert_eq!(interpreter.host_mut().output, "FALSE:TRUE:FALSE:TRUE");
}

#[test]
fn logical_input_follows_the_reference_case_rules() {
    let program = parse("var\nx: logico\ninicio\nleer(x)\nimprimir(x)\nfin").unwrap();
    for (input, expected) in [
        ("TRUE", "TRUE"),
        ("true", "TRUE"),
        ("sI", "TRUE"),
        ("FALSE", "FALSE"),
        ("fAlSe", "FALSE"),
        ("no", "FALSE"),
    ] {
        let mut interpreter = Interpreter::new(TestHost {
            input: format!("{input}\n"),
            ..Default::default()
        });
        interpreter.run(&program).unwrap();
        assert_eq!(interpreter.host_mut().output, expected, "{input}");
    }
    for input in ["verdadero", "falso"] {
        let mut interpreter = Interpreter::new(TestHost {
            input: format!("{input}\n"),
            ..Default::default()
        });
        assert!(interpreter.run(&program).is_err(), "{input}");
    }
}

#[test]
fn direct_reference_constants_are_reported_in_conditions() {
    let source = "inicio\nsi (SI) {\nimprimir(1)\n}\nsi (NO) {\nimprimir(0)\n}\nfin";
    let conditions = constant_conditions(source);
    assert_eq!(conditions.len(), 2);
    assert!(conditions[0].value);
    assert!(!conditions[1].value);
}
