use potoo_sl_interpreter::parse;

#[test]
fn comparison_requires_double_equals() {
    for (source, line) in [
        ("inicio\nimprimir(1 = 2)\nfin", 2),
        (
            "var\nx: numerico\ninicio\nsi (x = 2) {\nimprimir(x)\n}\nfin",
            4,
        ),
        ("const\nX = 1 = 2\ninicio\nfin", 2),
        ("var\nx: logico\ninicio\nx = (1 = 2)\nfin", 4),
        ("inicio\nimprimir(ifval(1 = 2, 3, 4))\nfin", 2),
    ] {
        let errors = parse(source).unwrap_err();
        let error = &errors[0];
        assert!(error.message.contains("use `==`"), "{source}: {error}");
        assert_eq!(error.span.line, line, "{source}");
        assert_eq!(
            error.span.column,
            source.lines().nth(line - 1).unwrap().rfind('=').unwrap() + 1,
            "{source}"
        );
    }
}

#[test]
fn assignments_declarations_and_reference_comparisons_remain_valid() {
    parse(
        "const\nN = 2\nvar\nx: numerico\ninicio\nx = N\ndesde x = 1 hasta 2 {\nimprimir(x == 2, x <= 2, x >= 1, x <> 0, \"=\")\n}\nfin",
    )
    .unwrap();
}
