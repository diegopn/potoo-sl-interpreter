use std::env;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_FILE: AtomicU64 = AtomicU64::new(0);

struct SourceFile(PathBuf);

impl SourceFile {
    fn new(extension: &str, source: &str) -> Self {
        let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!(
            "potoo-potoo-sl-{}-{id}.{extension}",
            std::process::id()
        ));
        fs::write(&path, source).expect("temporary source should be writable");
        Self(path)
    }
}

impl Drop for SourceFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn run_source(source: &str, prefix_args: &[&str], input: Option<&[u8]>) -> Output {
    let source = SourceFile::new("sl", source);
    let mut child = Command::new(env!("CARGO_BIN_EXE_potoo-sl"))
        .args(prefix_args)
        .arg(&source.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("CLI should start");
    if let Some(input) = input {
        child
            .stdin
            .as_mut()
            .expect("stdin should be piped")
            .write_all(input)
            .expect("test input should be writable");
    }
    drop(child.stdin.take());
    child.wait_with_output().expect("CLI should finish")
}

fn assert_output(output: &Output, expected: &[u8]) {
    assert!(
        output.status.success(),
        "CLI failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, expected);
}

#[test]
fn cli_runs_documented_example_and_matches_exact_stdout() {
    let output = run_source("programa ejemplo\ninicio\nimprimir(42)\nfin\n", &[], None);
    assert_output(&output, b"42");
}

#[test]
fn cli_reads_standard_input_and_matches_exact_stdout() {
    let output = run_source(
        "programa entrada\nvar\nvalue: numerico\ninicio\nleer(value)\nimprimir(value)\nfin\n",
        &[],
        Some(b"42\n"),
    );
    assert_output(&output, b"42");
}

#[test]
fn cli_executes_reference_feature_and_matches_exact_stdout() {
    let output = run_source(
        "programa arreglo\nvar\nvalues: vector [2] numerico\ninicio\nvalues[1] = 7\nimprimir(values[1])\nfin\n",
        &[],
        None,
    );
    assert_output(&output, b"7");
}

#[test]
fn cli_preserves_unicode_string_search_slice_and_indexed_replacement() {
    let output = run_source(
        "programa cadenas\nvar\ntexto: cadena\ninicio\ntexto = \"açã🙂\"\nimprimir(pos(texto, \"ã\", 1))\nimprimir(substr(texto, 2, 2))\ntexto[2] = \"ж\"\nimprimir(texto)\nfin\n",
        &[],
        None,
    );
    assert_output(&output, "3çãaжã🙂".as_bytes());
}

#[test]
fn cli_flushes_large_buffered_output_before_exit() {
    let output = run_source(
        "programa saida\nvar\nindex: numerico\ninicio\ndesde index = 1 hasta 20000 paso 1 {\nimprimir(\"x\")\n}\nfin\n",
        &[],
        None,
    );
    assert_output(&output, &vec![b'x'; 20_000]);
}

#[test]
fn cli_flushes_buffered_output_before_reporting_runtime_errors() {
    let output = run_source(
        "programa erro\nvar\nvalue: numerico\ninicio\nimprimir(\"antes\")\nvalue = 1 / 0\nfin\n",
        &[],
        None,
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"antes");
    assert!(String::from_utf8_lossy(&output.stderr).contains("division by zero"));
}

#[test]
fn cli_rejects_malformed_source_with_useful_diagnostic() {
    let output = run_source("programa sin_cuerpo\n", &[], None);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("1:1:"), "missing source location: {stderr}");
    assert!(
        stderr.to_lowercase().contains("inicio"),
        "missing useful diagnostic: {stderr}"
    );
}

#[test]
fn cli_preserves_routine_parameter_diagnostic_location() {
    let source = "programa diagnostico\ninicio\nfin\nsubrutina outer(value numerico)\ninicio\nfin";
    let output = run_source(source, &[], None);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "4:6: expected `name : type` for parameter\n"
    );
}

#[test]
fn powers_associate_to_the_right() {
    assert_output(
        &run_source(
            "programa prueba\ninicio\nimprimir(2 ^ 3 ^ 2)\nfin",
            &[],
            None,
        ),
        b"512",
    );
}

#[test]
fn comments_separators_and_quoted_arguments_are_handled() {
    let source = "programa prueba\nvar\ny: numerico\ninicio\n/* first\nsecond */ y=2; imprimir('a,b',\";\",y) // end\nfin";
    assert_output(&run_source(source, &[], None), b"a,b;2");
    let invalid = run_source("programa prueba\ninicio\n/* missing\nfin", &[], None);
    assert!(!invalid.status.success());
    for call in ["imprimir(,1)", "imprimir(1,,2)", "imprimir(1,)"] {
        let source = format!("programa prueba\ninicio\n{call}\nfin");
        assert!(!run_source(&source, &[], None).status.success(), "{call}");
    }
}

#[test]
fn blocks_on_following_lines_and_array_fill_work() {
    let source = "programa prueba\nvar\ni: numerico\nv: vector [5] numerico\ninicio\nv={1,2,...}\nsi (TRUE)\n{\nimprimir(v[5]);\n}\nmientras (FALSE)\n{\nimprimir(0)\n}\ndesde i=3 hasta 1.5 paso -1\n{\nimprimir(i)\n}\nfin";
    assert_output(&run_source(source, &[], None), b"232");
}

#[test]
fn rejects_invalid_numeric_results_and_excessive_expression_depth() {
    for expression in ["1e308*10", "(-1)^0.5", "val(\"NaN\")", "1==\"1\""] {
        let source = format!("programa prueba\ninicio\nimprimir({expression})\nfin");
        assert!(
            !run_source(&source, &[], None).status.success(),
            "{expression}"
        );
    }
    let source = format!(
        "programa prueba\ninicio\nimprimir({}1{})\nfin",
        "(".repeat(20_000),
        ")".repeat(20_000)
    );
    assert!(!run_source(&source, &[], None).status.success());
}

#[test]
fn cli_reads_and_writes_files_and_reports_eof() {
    let input = SourceFile::new("txt", "1,2\n");
    let output = SourceFile::new("txt", "old");
    let escape = |path: &PathBuf| path.to_string_lossy().replace('\\', "\\\\");
    let source = format!(
        "programa archivos\nvar\nx,y: numerico\nok: logico\ninicio\nok=set_stdin(\"{}\")\nleer(x)\nleer(y)\nok=set_stdout(\"{}\",\"wt\")\nimprimir(x,\":\",y,\":\",eof())\nok=set_stdout(\"{}\",\"at\")\nimprimir(\"!\")\nfin",
        escape(&input.0),
        escape(&output.0),
        escape(&output.0)
    );
    let result = run_source(&source, &[], None);
    assert_output(&result, b"");
    assert_eq!(fs::read_to_string(&output.0).unwrap(), "1:2:TRUE!");
}

#[test]
fn cli_restores_standard_streams_and_keeps_open_files_on_failure() {
    let input = SourceFile::new("txt", "7\n8\n");
    let output = SourceFile::new("txt", "");
    let escape = |path: &PathBuf| path.to_string_lossy().replace('\\', "\\\\");
    let missing = escape(&input.0.join("missing"));
    let source = format!(
        "programa flujos\nvar\nx,y,z: numerico\nok: logico\ninicio\nok=set_stdin(\"{}\")\nleer(x)\nok=set_stdin(\"{missing}\")\nimprimir(ok,\":\")\nleer(y)\nok=set_stdin(\"\")\nleer(z)\nok=set_stdout(\"{}\")\nimprimir(x,\":\",y,\":\",z)\nok=set_stdout(\"{missing}\")\nimprimir(\":\",ok)\nok=set_stdout(\"\")\nimprimir(\":\",ok)\nfin",
        escape(&input.0),
        escape(&output.0)
    );
    assert_output(&run_source(&source, &[], Some(b"9\n")), b"FALSE::TRUE");
    assert_eq!(fs::read_to_string(&output.0).unwrap(), "7:8:9:FALSE");
}

#[test]
fn redirected_terminal_services_do_not_modify_streams() {
    let input = SourceFile::new("txt", "42\n");
    let output = SourceFile::new("txt", "");
    let escape = |path: &PathBuf| path.to_string_lossy().replace('\\', "\\\\");
    let source = format!(
        "programa terminal\nvar\na,b,n: numerico\nok: logico\ninicio\nok=set_stdin(\"{}\")\nok=set_stdout(\"{}\")\na=9\nb=9\nget_curpos(a,b)\nset_curpos(2,3)\nset_color(1,2)\ncls()\nbeep(0,0)\nimprimir(readkey(),\":\",a,\":\",b,\":\")\nleer(n)\nimprimir(n)\nfin",
        escape(&input.0),
        escape(&output.0)
    );
    assert_output(&run_source(&source, &[], None), b"");
    assert_eq!(fs::read_to_string(&output.0).unwrap(), "0:0:0:42");
}
