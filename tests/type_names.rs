use potoo_sl_interpreter::{LANGUAGE_KEYWORDS, parse};

#[test]
fn only_documented_builtin_type_names_are_accepted() {
    for (alias, correct) in [
        ("numeric", "numerico"),
        ("string", "cadena"),
        ("boolean", "logico"),
        ("booleano", "logico"),
    ] {
        assert!(!LANGUAGE_KEYWORDS.contains(&alias));
        for (source, line) in [
            (format!("var\nx: {alias}\ninicio\nfin"), 2),
            (format!("var\nx: vector [2] {alias}\ninicio\nfin"), 2),
            (format!("tipos\nT: {alias}\ninicio\nfin"), 2),
            (
                format!("var\nx: registro {{\nfield: {alias}\n}}\ninicio\nfin"),
                3,
            ),
            (
                format!("inicio\nfin\nsubrutina f(x: {alias})\ninicio\nfin"),
                3,
            ),
            (
                format!("inicio\nfin\nsubrutina f() retorna {alias}\ninicio\nfin"),
                3,
            ),
        ] {
            let errors = parse(&source).unwrap_err();
            assert_eq!(errors[0].span.line, line, "{source}");
            assert!(
                errors[0].message.contains(&format!("use '{correct}'")),
                "{source}: {}",
                errors[0]
            );
        }
    }
}

#[test]
fn declared_types_and_identifiers_still_work() {
    let source =
        "tipos\nMedida: numerico\nvar\nnumeric: Medida\ntexto: cadena\nativo: logico\ninicio\nfin";
    parse(source).unwrap();
}
