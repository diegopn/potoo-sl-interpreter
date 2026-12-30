use potoo_sl_interpreter::{SourceConstruct, parse_with_inspection};

#[test]
fn source_inspection_uses_parsed_declarations_and_statements() {
    let source = "programa exemplo\nvar\nvalues: vector [3] numerico\nopen: vector [*] numerico\ninicio\nimprimir(1)\nfin\nsubrutina change(ref item: numerico)\ninicio\nitem = 1\nfin";
    let program = parse_with_inspection(source).unwrap();
    assert_eq!(
        program.declared_names(),
        ["values", "open", "change", "item"]
    );
    let declaration = program.source_info(3).unwrap();
    assert_eq!(declaration.construct, SourceConstruct::VariableDeclaration);
    assert_eq!(declaration.variables[0].dimensions, [Some(3)]);
    assert_eq!(
        program.source_info(4).unwrap().variables[0].dimensions,
        [None]
    );
    assert_eq!(
        program.source_info(6).unwrap().construct,
        SourceConstruct::Output
    );
    let routine = program.source_info(8).unwrap();
    assert_eq!(routine.construct, SourceConstruct::Procedure);
    assert!(routine.parameters[0].by_reference);
    assert_eq!(
        program.source_info(10).unwrap().construct,
        SourceConstruct::Assignment
    );
    assert!(program.source_info(2).is_none());
}

#[test]
fn incomplete_source_uses_native_declarations_for_completion() {
    use potoo_sl_interpreter::declared_names_in_partial_source;

    assert_eq!(
        declared_names_in_partial_source(
            "var\nnota: numerico\nsubrutina sumar(a: numerico, b: numerico)\ninicio\nnota = 2\nimprimir(\"falso: texto\")"
        ),
        ["nota", "sumar", "a", "b"]
    );
    assert_eq!(
        declared_names_in_partial_source("x, y: numerico"),
        ["x", "y"]
    );
}
