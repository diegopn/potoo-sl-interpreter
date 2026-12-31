use potoo_sl_interpreter::editor_expression;

fn selected(source: &str, marker: &str) -> (usize, usize) {
    let before = &source[..source.find(marker).expect("marker")];
    let line = before.chars().filter(|&c| c == '\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap().chars().count() + 1;
    (line, column)
}

#[test]
fn selects_native_statements_without_losing_original_text() {
    let source = "programa aula\nvar\n contador: numerico\ninicio\n contador = 1 + 2; imprimir(\"ação\")\n leer(contador)\n si (contador < 3) {\n  imprimir(contador)\n }\nfin";
    potoo_sl_interpreter::parse(source).expect("fixture must parse");
    let markers = [
        "contador = 1",
        "imprimir(\"ação\")",
        "leer(contador)",
        "si (contador",
    ];
    for (marker, text, target) in [
        (markers[0], Some("1 + 2"), Some("contador")),
        (markers[1], Some("\"ação\""), None),
        (markers[2], None, Some("contador")),
        (markers[3], Some("contador < 3"), None),
    ] {
        let (line, column) = selected(source, marker);
        let result = editor_expression(source, line, column).expect(marker);
        assert_eq!(result.text.as_deref(), text, "{marker}");
        assert_eq!(result.target.as_deref(), target, "{marker}");
        if text == Some("1 + 2") {
            assert_eq!(result.integer_range, Some(0..1));
        } else if text == Some("\"ação\"") {
            assert_eq!(result.integer_range, None);
        }
    }
    assert!(editor_expression(source, 0, 0).is_none());
    assert!(editor_expression("incompleto", 1, 1).is_none());
}

#[test]
fn positions_after_unicode_and_separated_statements_remain_scalar_columns() {
    let source =
        "programa aula\nvar\nx: numerico\ninicio\nimprimir(\"ação🙂\"); x=42; imprimir(x)\nfin";
    let (line, column) = selected(source, "x=42");
    let result = editor_expression(source, line, column).expect("assignment");
    assert_eq!(result.target.as_deref(), Some("x"));
    assert_eq!(result.text.as_deref(), Some("42"));
    assert_eq!(result.integer_range, Some(0..2));
    let (line, column) = selected(source, "imprimir(x)");
    assert_eq!(
        editor_expression(source, line, column)
            .unwrap()
            .text
            .as_deref(),
        Some("x")
    );
}

#[test]
fn integer_range_skips_decimals_after_unicode() {
    let source = format!(
        "programa aula\ninicio\nimprimir(\"ação\", {}42)\nfin",
        "1.5, ".repeat(4_000)
    );
    let result = editor_expression(&source, 3, 1).expect("output");
    let text = result.text.as_deref().unwrap();
    let range = result.integer_range.unwrap();
    assert_eq!(&text[range], "42");
}
