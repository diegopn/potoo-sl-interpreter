use potoo_sl_interpreter::parse;

#[test]
fn reference_checks_respect_local_shadowing() {
    let source = "const\nN=1\ninicio\nfin\n\
        subrutina cambiar(ref x: numerico)\ninicio\nx=2\nfin\n\
        subrutina sombra(N: numerico)\ninicio\ncambiar(N)\nfin";
    assert!(parse(source).is_ok());
    assert!(parse(&source.replace("inicio\nfin", "inicio\ncambiar(N)\nfin")).is_err());
}
