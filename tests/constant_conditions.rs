use potoo_sl_interpreter::constant_conditions;

#[test]
fn reports_only_direct_boolean_conditions_at_the_literal() {
    let source = "inicio\n si (TRUE) {\n  imprimir(1)\n }\n si (1 == 1) {\n  imprimir(2)\n }\n si (FALSE) {\n  imprimir(3)\n }\nfin";
    potoo_sl_interpreter::parse(source).expect("fixture must parse");
    let conditions = constant_conditions(source);
    assert_eq!(conditions.len(), 2, "{conditions:?}");
    assert!(conditions[0].value);
    assert!(!conditions[1].value);
    for condition in conditions {
        let line = source.lines().nth(condition.line - 1).unwrap();
        let tail: String = line.chars().skip(condition.column - 1).collect();
        let literal = tail
            .split(|c: char| !c.is_alphabetic())
            .next()
            .unwrap()
            .to_lowercase();
        assert!(
            matches!(literal.as_str(), "true" | "false" | "si" | "no"),
            "{tail}"
        );
    }
    assert!(constant_conditions("si verdadero").is_empty());
}
