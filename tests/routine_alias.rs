use potoo_sl_interpreter::{
    EditorConstruct, EditorTokenKind, Host, Interpreter, LANGUAGE_KEYWORDS, SourceConstruct,
    declared_names_in_partial_source, editor_line, editor_tokens, parse, parse_with_inspection,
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
fn both_spellings_define_functions_and_procedures() {
    let source = "inicio\nimprimir(sumar(2))\ncambiar()\nfin\nsub sumar(n: numerico) retorna numerico\ninicio\nretorna n + 1\nfin\nsubrutina cambiar()\ninicio\nimprimir(4)\nfin";
    let program = parse_with_inspection(source).unwrap();
    assert_eq!(
        program.source_info(5).unwrap().construct,
        SourceConstruct::Function
    );
    assert_eq!(
        program.source_info(9).unwrap().construct,
        SourceConstruct::Procedure
    );
    assert_eq!(
        editor_line(&program, source, 5).unwrap().construct,
        EditorConstruct::Function
    );
    let mut interpreter = Interpreter::new(Output::default());
    interpreter.run(&program).unwrap();
    assert_eq!(interpreter.host_mut().0, "34");
}

#[test]
fn editor_recognizes_the_alias_in_complete_and_incomplete_source() {
    assert!(LANGUAGE_KEYWORDS.contains(&"sub"));
    let tokens = editor_tokens("sub sumar()", &|| false).unwrap();
    assert_eq!(tokens[0].kind, EditorTokenKind::Keyword);
    assert_eq!(
        declared_names_in_partial_source("inicio\nfin\nsub sumar(n: numerico)"),
        ["sumar", "n"]
    );
    parse("inicio\nfin\nsub\tprueba()\ninicio\nfin").unwrap();
    assert!(parse("var\nsub: numerico\ninicio\nfin").is_err());
    parse("var\nsubmarino: numerico\ninicio\nsubmarino = 1\nfin").unwrap();
}
