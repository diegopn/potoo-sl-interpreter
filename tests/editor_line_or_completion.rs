use potoo_sl_interpreter::{EditorConstruct, editor_line, parse_with_inspection};

#[test]
fn projects_native_columns_symbols_and_calls() {
    let source = "programa demo\nvar\n    x: numerico\ninicio\n    leer(x)\n    x = 1\nfin";
    let program = parse_with_inspection(source).unwrap();
    let declaration = editor_line(&program, source, 3).unwrap();
    assert_eq!((declaration.line, declaration.column), (3, 5));
    assert_eq!(declaration.variables[0].name, "x");
    let input = editor_line(&program, source, 5).unwrap();
    assert_eq!((input.column, input.construct), (5, EditorConstruct::Input));
    assert_eq!(input.call.unwrap().arguments, ["x"]);
    assert_eq!(
        editor_line(&program, source, 6).unwrap().construct,
        EditorConstruct::Assignment
    );
    assert!(editor_line(&program, source, 2).is_none());
}
