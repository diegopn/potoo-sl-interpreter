use potoo_sl_interpreter::parse;

#[test]
fn inequality_requires_the_reference_operator() {
    parse("inicio\nimprimir(1 <> 2)\nfin").unwrap();
    for source in [
        "inicio\nimprimir(1 != 2)\nfin",
        "inicio\nsi (1 != 2) { imprimir(1) }\nfin",
        "const\nX = 1 != 2\ninicio\nfin",
    ] {
        let errors = parse(source).unwrap_err();
        assert!(
            errors[0].message.contains("use `<>`"),
            "{source}: {}",
            errors[0]
        );
        assert_eq!(errors[0].span.line, 2, "{source}");
    }
    let errors = parse("inicio\nimprimir(1 != 2)\nfin").unwrap_err();
    assert_eq!(errors[0].span.column, 12);
}

#[test]
fn inequality_text_and_other_operators_are_unaffected() {
    parse("inicio\nimprimir(\"!=\", 1 <> 2, not FALSE) // !=\nfin").unwrap();
}
