use potoo_sl_interpreter::{
    EditorConstruct, Host, Interpreter, LANGUAGE_KEYWORDS, SourceConstruct, editor_line, parse,
    parse_with_inspection,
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

fn output(source: &str) -> String {
    let program = parse(source).unwrap();
    let mut interpreter = Interpreter::new(Output::default());
    interpreter.run(&program).unwrap();
    interpreter.host_mut().0.clone()
}

#[test]
fn exits_each_loop_without_running_the_remaining_body_or_condition() {
    let source = "var\ni: numerico\ninicio\nmientras TRUE {\nimprimir(1)\nsalir\nimprimir(9)\n}\nrepetir\nimprimir(2)\nsalir\nhasta (1 / 0 == 0)\ndesde i = 1 hasta 3 {\nimprimir(i)\nsalir\n}\nimprimir(\":\", i)\nfin";
    assert_eq!(output(source), "121:1");
}

#[test]
fn nested_exit_passes_through_decisions_and_only_exits_the_inner_loop() {
    let source = "var\ni: numerico\ninicio\ndesde i = 1 hasta 2 {\nmientras TRUE {\neval {\ncaso TRUE\nsi (TRUE) {\nsalir\n}\n}\n}\nimprimir(i)\n}\nfin";
    assert_eq!(output(source), "12");
}

#[test]
fn exit_requires_a_loop_in_the_same_routine() {
    for source in [
        "inicio\nsalir\nfin",
        "inicio\nsi (FALSE) {\nsalir\n}\nfin",
        "inicio\nmientras TRUE {\nf()\nsalir\n}\nfin\nsub f()\ninicio\nsalir\nfin",
    ] {
        let errors = parse(source).unwrap_err();
        assert!(
            errors[0].message.contains("salir") && errors[0].message.contains("loop"),
            "{source}: {}",
            errors[0]
        );
    }
    assert_eq!(
        output("inicio\nf()\nimprimir(2)\nfin\nsub f()\ninicio\nmientras TRUE {\nsalir\n}\nfin"),
        "2"
    );
}

#[test]
fn editor_recognizes_loop_exit() {
    assert!(LANGUAGE_KEYWORDS.contains(&"salir"));
    let source = "inicio\nmientras TRUE {\nsalir\n}\nfin";
    let program = parse_with_inspection(source).unwrap();
    assert_eq!(
        program.source_info(3).unwrap().construct,
        SourceConstruct::LoopExit
    );
    assert_eq!(
        editor_line(&program, source, 3).unwrap().construct,
        EditorConstruct::LoopExit
    );
}
