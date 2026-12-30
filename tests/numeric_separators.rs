use potoo_sl_interpreter::{
    EditorTokenKind, Host, Interpreter, editor_expression, editor_tokens, parse,
};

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
fn separators_are_ignored_in_all_numeric_parts() {
    let program = parse("inicio\nimprimir(1_000_000 == 1000000, 1_2.5_0e+0_1 == 125, 1e-0_2 == 0.01, .1_2 == 0.12)\nfin").unwrap();
    let mut interpreter = Interpreter::new(Output::default());
    interpreter.run(&program).unwrap();
    assert_eq!(interpreter.host_mut().0, "TRUETRUETRUETRUE");
    parse("var\n_123: numerico\ninicio\n_123 = 1_000\nfin").unwrap();
}

#[test]
fn misplaced_separators_are_rejected_at_the_separator() {
    for literal in ["1_", "1__2", "1_.2", "1._2", "1e_2", "1e2_"] {
        let source = format!("inicio\nimprimir({literal})\nfin");
        let errors = parse(&source).unwrap_err();
        assert!(
            errors[0].message.contains("between digits"),
            "{literal}: {}",
            errors[0]
        );
        assert_eq!(errors[0].span.line, 2);
    }
}

#[test]
fn editor_preserves_the_full_original_literal() {
    let source = "inicio\nimprimir(1_000, 1.2_5e1_0)\nfin";
    let tokens = editor_tokens(source, &|| false).unwrap();
    let chars: Vec<_> = source.chars().collect();
    let numbers: Vec<String> = tokens
        .into_iter()
        .filter(|token| token.kind == EditorTokenKind::Number)
        .map(|token| chars[token.range].iter().collect())
        .collect();
    assert_eq!(numbers, ["1_000", "1.2_5e1_0"]);
    let result = editor_expression(source, 2, 1).unwrap();
    let range = result.integer_range.unwrap();
    assert_eq!(&result.text.unwrap()[range], "1_000");
}
