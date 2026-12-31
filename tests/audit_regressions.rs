use potoo_sl_interpreter::{Host, Interpreter, Value, parse};
use std::collections::{HashMap, VecDeque};

#[derive(Default)]
struct TestHost {
    input: VecDeque<String>,
    output: String,
    snapshots: Vec<(usize, HashMap<String, Value>)>,
}
impl Host for TestHost {
    fn input(&mut self) -> Result<String, String> {
        Ok(self.input.pop_front().unwrap_or_default())
    }
    fn input_eof(&mut self) -> Result<bool, String> {
        Ok(self.input.is_empty())
    }
    fn output(&mut self, text: &str) -> Result<(), String> {
        self.output.push_str(text);
        Ok(())
    }
    fn on_line(
        &mut self,
        line: usize,
        _: usize,
        values: &HashMap<String, Value>,
    ) -> Result<(), String> {
        self.snapshots.push((line, values.clone()));
        Ok(())
    }
}
fn run(source: &str, input: &[&str]) -> Result<TestHost, String> {
    let program = parse(source).map_err(|errors| {
        errors
            .into_iter()
            .map(|e| e.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    let host = TestHost {
        input: input.iter().map(|text| text.to_string()).collect(),
        ..Default::default()
    };
    let mut interpreter = Interpreter::new(host);
    interpreter.run(&program).map_err(|e| e.to_string())?;
    Ok(interpreter.host_mut().to_owned_for_test())
}
impl TestHost {
    fn to_owned_for_test(&mut self) -> Self {
        std::mem::take(self)
    }
}
fn main_program(declarations: &str, body: &str, routines: &str) -> String {
    format!("programa prueba\n{declarations}\ninicio\n{body}\nfin\n{routines}")
}

#[test]
fn multiline_branches_parameters_and_dimensions() {
    let source = main_program(
        "const\nN=2\nvar\na: vector [N+1] numerico\nx: numerico",
        "x=2 +\n3\na={1,\n2,3}\nsi (FALSE) {\nimprimir(0)\nsino si (x==5)\nimprimir(f(a[1],a[2]))\nsino\nimprimir(9)\n}",
        "subrutina f(a,b: numerico) retorna numerico\ninicio\nretorna a+b\nfin",
    );
    assert_eq!(run(&source, &[]).unwrap().output, "3");
}

#[test]
fn open_arrays_keep_declared_types_and_can_resize() {
    let source = main_program(
        "var\nv: vector [*] numerico\nm: matriz [*,*] numerico",
        "v={1,2}\nv={3}\nimprimir(v[1])\nv={}\nimprimir(v)\nm={{1,2},{3}}\nimprimir(m[2,1])",
        "",
    );
    assert_eq!(run(&source, &[]).unwrap().output, "3<nodim>3");
    for body in ["v={\"abc\"}", "dim(v,2)\nv={\"abc\"}", "m={{1},{\"bad\"}}"] {
        assert!(
            run(
                &main_program(
                    "var\nv: vector [*] numerico\nm: matriz [*,*] numerico",
                    body,
                    ""
                ),
                &[]
            )
            .is_err()
        );
    }
}

#[test]
fn lexical_scopes_and_resolved_references() {
    let source = main_program(
        "const\nN=5\nvar\ni: numerico\nv: vector [3] numerico",
        "i=0\nf(v[inc(i)])\nimprimir(i,\":\",v)\nlocal_test(2)",
        "subrutina f(ref n: numerico)\ninicio\nn=7\ng(n)\nn=9\nfin\nsubrutina g(ref n: numerico)\ninicio\nn=8\nfin\nsubrutina local_test(N: numerico)\nvar\nx: numerico\ninicio\nN=3\nx=N\nimprimir(x)\nfin",
    );
    assert_eq!(run(&source, &[]).unwrap().output, "1:9,0,03");
    let source = main_program(
        "var\ni: numerico\nv: vector [3] numerico",
        "i=0\ninc(v[inc(i)])\nimprimir(i,\":\",v)",
        "",
    );
    assert_eq!(run(&source, &[]).unwrap().output, "1:1,0,0");
}

#[test]
fn reference_snapshots_show_current_value_and_hide_caller_locals() {
    let source = main_program(
        "var\ntotal: numerico",
        "total=1\nf(total)",
        "subrutina f(ref n: numerico)\nvar\nsecret: numerico\ninicio\nsecret=7\nn=7\ng(n)\nfin\nsubrutina g(ref n: numerico)\ninicio\nn=8\nfin",
    );
    let host = run(&source, &[]).unwrap();
    let snapshot = host
        .snapshots
        .iter()
        .find(|(line, _)| *line == 18)
        .unwrap()
        .1
        .clone();
    assert_eq!(snapshot.get("n"), Some(&Value::Number(7.0)));
    assert!(!snapshot.contains_key("secret"));
    let invalid = main_program(
        "",
        "f()",
        "subrutina f()\nvar\nsecret: numerico\ninicio\ng()\nfin\nsubrutina g()\ninicio\nimprimir(secret)\nfin",
    );
    assert!(run(&invalid, &[]).is_err());
}

#[test]
fn for_targets_and_mutated_control_and_string_bounds() {
    let source = main_program(
        "var\nv: vector [1] numerico\ns: cadena",
        "desde v[1]=1 hasta 5 {\nimprimir(v[1])\nv[1]=5\n}\ns=\"abc\"\nimprimir(s[0],s[3],s[9])\ns[0]=\"z\"\ns[9]=\"z\"\nimprimir(s)",
        "",
    );
    assert_eq!(run(&source, &[]).unwrap().output, "1cabc");
    let source = main_program(
        "var\ni: numerico",
        "desde i=5 hasta 1 paso -1 {\nimprimir(i)\ni=1\n}",
        "",
    );
    assert_eq!(run(&source, &[]).unwrap().output, "5");
}

#[test]
fn input_fields_are_retained_and_eof_does_not_fail() {
    let source = main_program(
        "var\nx,z: numerico",
        "leer(x)\nleer(z)\nimprimir(x,\":\",z)\nleer(x)\nimprimir(eof())",
        "",
    );
    assert_eq!(run(&source, &["1,2\n"]).unwrap().output, "1:2TRUE");
}

#[test]
fn termination_in_function_stops_outer_expression() {
    let source = main_program(
        "var\nx: numerico",
        "x=f()+1\nimprimir(99)",
        "subrutina f() retorna numerico\ninicio\nterminar(\"bye\")\nretorna 1\nfin",
    );
    assert_eq!(run(&source, &[]).unwrap().output, "bye");
}

#[test]
fn allocation_limits_are_recoverable() {
    assert!(
        parse(&main_program(
            "var\nv: vector [1000000000] numerico",
            "",
            ""
        ))
        .is_err()
    );
    let source = main_program("var\nm: matriz [*,*] numerico", "dim(m,10000,10000)", "");
    assert!(run(&source, &[]).is_err());
    let source = main_program("", "imprimir(strdup(\"abc\",1000000))", "");
    assert_eq!(run(&source, &[]).unwrap().output.len(), 3_000_000);
    let source = main_program("", "imprimir(strdup(\"abcdefghijklmnopq\",1000000))", "");
    assert!(run(&source, &[]).is_err());
}

#[test]
fn diagnostics_use_source_columns() {
    let source = "programa x\ninicio\n  imprimir(1 + @)\nfin";
    let error = parse(source).unwrap_err();
    assert_eq!(error[0].span.column, 16);
}

#[test]
fn unused_ifval_branch_must_have_the_same_type() {
    assert!(parse(&main_program("", "imprimir(ifval(TRUE,1,\"x\"))", "")).is_err());
    let source = main_program("", "imprimir(ifval(TRUE,1,1/0))", "");
    assert_eq!(run(&source, &[]).unwrap().output, "1");
}

#[test]
fn static_checks_cover_dead_branches_forward_names_and_initializers() {
    for body in [
        "si (FALSE) {\nimprimir(unknown)\n}",
        "si (FALSE) {\nmissing()\n}",
        "imprimir(ifval(TRUE,1,missing()))",
        "retorna",
    ] {
        assert!(parse(&main_program("", body, "")).is_err(), "{body}");
    }
    assert!(parse(&main_program("var\na=b\nb=4", "imprimir(a)", "")).is_err());
    assert_eq!(
        run(&main_program("var\nb=4\na=b", "imprimir(a)", ""), &[])
            .unwrap()
            .output,
        "4"
    );
    let source = main_program(
        "var\nx: numerico",
        "x=f(3)\nimprimir(x)",
        "subrutina f(n: numerico) retorna numerico\ninicio\nsi (n==0) {\nretorna 1\n}\nretorna n*f(n-1)\nfin",
    );
    assert_eq!(run(&source, &[]).unwrap().output, "6");
}

#[test]
fn grouped_reference_parameters_and_local_constant_dimensions() {
    let source = main_program(
        "var\nx,y: numerico",
        "f(x,y)\nimprimir(x,y)",
        "subrutina f(ref a,b: numerico)\nconst\nN=2\nvar\nv: vector [N+1] numerico\ninicio\nv[3]=4\na=v[3]\nb=5\nfin",
    );
    assert_eq!(run(&source, &[]).unwrap().output, "45");
}

#[test]
fn decimal_format_rounds_ties_away_from_zero() {
    let source = main_program(
        "",
        r#"imprimir(str(2.5,0,0),":",str(-2.5,0,0),":",str(1.005,0,2),":",str(9.995,0,2))"#,
        "",
    );
    assert_eq!(run(&source, &[]).unwrap().output, "3:-3:1.01:10.00");
}

#[test]
fn multiline_and_unicode_diagnostics_point_to_physical_source() {
    let source = "programa x\ninicio\n  imprimir(1 +\n    @)\nfin";
    let error = parse(source).unwrap_err();
    assert_eq!(error[0].span.line, 4);
    assert_eq!(error[0].span.column, 5);
    let source = r#"programa x
inicio
  imprimir("ñ"); imprimir(1 + @)
fin"#;
    let error = parse(source).unwrap_err();
    assert_eq!(error[0].span.line, 3);
    assert_eq!(
        error[0].span.column,
        source
            .lines()
            .nth(2)
            .unwrap()
            .chars()
            .position(|c| c == '@')
            .unwrap()
            + 1
    );
}

#[test]
fn word_logic_and_unicode_profile_are_supported() {
    let source = main_program(
        "var\nx: numerico\ns: cadena",
        r#"x=ifval(TRUE and not FALSE or FALSE, 2, 3)
s="ñ🙂"
imprimir(x,":",strlen(s),":",ord("ñ"),":",ascii(241),":",1 <> 2)"#,
        "",
    );
    assert_eq!(run(&source, &[]).unwrap().output, "2:2:241:ñ:TRUE");
    assert!(run(&main_program("", r#"imprimir(ord("🙂"))"#, ""), &[]).is_err());
}

#[test]
fn indexed_reads_preserve_nested_values_and_index_effects() {
    let source = main_program(
        "var\nm: matriz [2,2] numerico\ni: numerico",
        r#"i=1
m[1,2]=7
m[2,1]=9
imprimir(m[indice(i),2],":",m[2,1],":",i)"#,
        "subrutina indice(ref n: numerico) retorna numerico\ninicio\nn=n+1\nretorna n-1\nfin",
    );
    assert_eq!(run(&source, &[]).unwrap().output, "7:9:2");
}
