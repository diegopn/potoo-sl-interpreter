use potoo_sl_interpreter::{Host, Interpreter, LANGUAGE_KEYWORDS, RESERVED_WORDS, parse};

#[test]
fn alternative_words_are_not_logical_operators() {
    for (expression, alias, operator) in [
        ("TRUE y FALSE", "y", "and"),
        ("TRUE o FALSE", "o", "or"),
        ("no FALSE", "no", "not"),
    ] {
        for source in [
            format!("inicio\nimprimir({expression})\nfin"),
            format!("inicio\nsi ({expression}) {{ imprimir(1) }}\nfin"),
            format!("const\nX = {expression}\ninicio\nfin"),
        ] {
            let errors = parse(&source).unwrap_err();
            assert!(
                errors[0].message.contains(&format!("`{operator}`")),
                "{source}: {}",
                errors[0]
            );
            assert_eq!(errors[0].span.line, 2, "{source}");
            let line = source.lines().nth(1).unwrap();
            assert_eq!(
                errors[0].span.column,
                line.find(expression).unwrap() + expression.find(alias).unwrap() + 1,
                "{source}"
            );
        }
    }
}

#[test]
fn lowercase_identifiers_and_uppercase_constant_remain_available() {
    for name in ["y", "o", "no"] {
        assert!(!RESERVED_WORDS.contains(&name));
        assert!(!LANGUAGE_KEYWORDS.contains(&name));
    }
    assert!(RESERVED_WORDS.contains(&"NO"));
    parse("var\ny, o, no: logico\ninicio\ny = TRUE\no = FALSE\nno = NO\nimprimir(y and not o, no or NO)\nfin").unwrap();
    parse("inicio\nimprimir(NO, FALSE, \"y o no\") // no y o\nfin").unwrap();
}

#[test]
fn identifiers_and_predefined_constant_work_at_runtime() {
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
    let program = parse("var\ny, o, no: logico\ninicio\ny = TRUE\no = FALSE\nno = NO\nimprimir(y, \":\", o, \":\", no, \":\", NO)\nfin").unwrap();
    let mut interpreter = Interpreter::new(Output::default());
    interpreter.run(&program).unwrap();
    assert_eq!(interpreter.host_mut().0, "TRUE:FALSE:FALSE:FALSE");
}
