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
