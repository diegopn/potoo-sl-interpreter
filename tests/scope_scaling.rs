use potoo_sl_interpreter::parse;

#[test]
fn routine_scopes_preserve_global_types_and_shadowing() {
    let source = "programa escopo\nvar\ng: numerico\ninicio\ng=1\nfin\n\
        subrutina f(g: cadena)\nvar\nlocal: cadena\ninicio\nlocal=\"a\"\ng=local\nfin\n\
        subrutina h()\ninicio\ng=2\nfin";
    assert!(parse(source).is_ok());

    let invalid = source.replace("g=2", "g=\"texto\"");
    assert!(parse(&invalid).is_err());
}

#[test]
#[ignore = "run in release to measure parsing with many routines"]
fn routines_without_locals_do_not_copy_all_globals() {
    use std::{hint::black_box, time::Instant};

    let measure = |count: usize| {
        let mut source = String::from("programa prueba\nvar\n");
        for i in 0..count {
            source.push_str(&format!("g{i}: numerico\n"));
        }
        source.push_str("inicio\nfin\n");
        for i in 0..count {
            source.push_str(&format!("subrutina f{i}()\ninicio\ng{i}=1\nfin\n"));
        }
        let mut samples = Vec::new();
        for _ in 0..5 {
            let start = Instant::now();
            let program = parse(black_box(&source)).unwrap();
            samples.push(start.elapsed());
            black_box(program);
        }
        samples.sort_unstable();
        eprintln!("{count} globals and routines: {:?}", samples[2]);
        samples[2]
    };
    let small = measure(100);
    let large = measure(400);
    assert!(large < small * 10, "{large:?} versus {small:?}");
}
