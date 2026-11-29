use potoo_sl_interpreter::parse;

#[test]
fn public_api_parses_one_based_array_program() {
    parse("programa arreglo\nvar\nvalues: vector [2] numerico\ninicio\nvalues[1] = 7\nimprimir(values[1])\nfin")
        .expect("one-based array program should parse");
}
