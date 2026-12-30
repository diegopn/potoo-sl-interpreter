use potoo_sl_interpreter::{EditorConstruct, editor_line, parse_for_editor, parse_with_inspection};

#[test]
fn keeps_original_diagnostics_and_validated_declarations() {
    let source = "programa demo\nvar\nx: numerico\ny: \ninicio\nfin";
    let expected = parse_with_inspection(source).err().unwrap();
    let recovered = parse_for_editor(source, &|| false).unwrap();
    assert_eq!(recovered.diagnostics, expected);
    let program = recovered.program.unwrap();
    let line = editor_line(&program, source, 3).unwrap();
    assert_eq!(line.construct, EditorConstruct::VariableDeclaration);
    assert_eq!(line.variables[0].name, "x");
    assert!(editor_line(&program, source, 4).is_none());
}

#[test]
fn cancellation_stops_retries_and_valid_sources_are_unchanged() {
    use std::cell::Cell;
    let source = "programa demo\nvar\nx: numerico\ny: \ninicio\nfin";
    let checks = Cell::new(0);
    assert!(
        parse_for_editor(source, &|| {
            checks.set(checks.get() + 1);
            checks.get() >= 3
        })
        .is_none()
    );
    let valid = "programa demo\ninicio\nimprimir(1)\nfin";
    let result = parse_for_editor(valid, &|| false).unwrap();
    assert!(result.program.is_some());
    assert!(result.diagnostics.is_empty());
}
