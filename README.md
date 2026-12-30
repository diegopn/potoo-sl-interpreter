
Official CI and release builds target Linux x86_64 and Windows x86_64. macOS is no longer supported. Any macOS archives or instructions below refer to historical releases only.
<p align="center">
  <img src="https://diegopn.github.io/potoo-site/src/assets/images/language-interpreter-icon.svg?v=1c651ca7" alt="Potoo IDE language interpreter icon" width="120" />
</p>

<h1 align="center">SL Interpreter</h1>

<p align="center">A Rust interpreter for the documented core of SL/SLE, the Spanish educational algorithm language.</p>

<p align="center">
  <a href="https://github.com/diegopn/potoo-sl-interpreter/releases">Download</a> ·
  <a href="https://diegopn.github.io/potoo-site/manual/sl/">Website</a> ·
  <a href="https://diegopn.github.io/potoo-site/manual/sl/">User manual</a>
</p>

<p align="center">
  <a href="https://www.rust-lang.org/"><img alt="Rust" src="https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white"></a>
  <a href="https://doc.rust-lang.org/cargo/"><img alt="Cargo" src="https://img.shields.io/badge/Cargo-DEA584?style=for-the-badge&logo=rust&logoColor=white"></a>
  <img alt="Rust library" src="https://img.shields.io/badge/Rust_library-4A86CF?style=for-the-badge">
  <img alt="CLI" src="https://img.shields.io/badge/CLI-6A4C93?style=for-the-badge">
</p>

Run Spanish SL/SLE programs against the documented core in a CLI or Rust host.

**Key features**

- Use declarations, constants, scalar values, vectors, nested arrays, and records.
- Write branches, selection, loops, procedures, functions, and recursion.
- Pass live reference parameters and return scalar or aggregate values.
- Use documented mathematical and string functions with typed input/output.
- Connect keyboard, file, and environment-specific commands through host services.


[Potoo IDE v0.4.0](https://github.com/diegopn/potoo-ide/releases/tag/v0.4.0) includes this interpreter for `.sl` files. The desktop IDE and this repository’s standalone command-line runner are distributed separately. The commands below are for the standalone runner.

## Original language references

- [Official SL portal, Facultad Politécnica, Universidad Nacional de Asunción](https://www.cnc.una.py/sl/SL-index.html)
- [Official SL standard functions reference](https://www.cnc.una.py/sl/SL-stdf.html)
- [Potoo SL manual](https://diegopn.github.io/potoo-site/manual/sl/)

## Supported language features

- `programa`, declarations before `inicio`, and the `inicio` / `fin` program body.
- Global and subroutine-local `const` declarations with scalar constant expressions; the predefined Boolean constants are `TRUE`, `FALSE`, `SI`, and `NO`. Writes to constants are rejected during parsing, including indirect writes through reference parameters and mutating functions.
- Typed variable declarations with initializers and inferred primitive declarations such as `count = 0` or `rows = alen(matrix)`; initializer expressions run in source order before the containing body.
- Case-sensitive identifiers of up to 32 characters. They start with an unaccented ASCII letter or `_`, may contain ASCII letters, digits, `_`, `ñ`, or `Ñ`, and cannot be reserved words. Language keywords must be lowercase.
- Numeric, string, and Boolean scalar values; fixed and open vectors and nested arrays with one-based indexing.
- Inline and aliased record types, including nested records and arrays of records; dot-field access, structural assignment, structured record literals, the array-literal fill marker, record input/output, and dynamic sizing of open arrays in variables and record fields.
- `salir` exits the innermost `mientras`, `repetir...hasta`, or `desde` loop. Using it outside a loop is a compile error.
- Arithmetic, comparison, and Boolean expressions, plus string concatenation with `+`.
- `leer`, `imprimir`, `si` / `sino`, `eval` / `caso`, `mientras`, `repetir` / `hasta`, `desde` / `hasta` / `paso`, and `dim`.
- Procedures and functions declared with `sub` or `subrutina`, with local declarations, recursion, scalar and aggregate return values, and live `ref` parameters that alias variables, fields, and indexed elements during the call.
- Functions may return scalar values, arrays, or records.
- Mathematical functions `abs`, `arctan`, `cos`, `exp`, `int`, `log`, `sin`, `sqrt`, and `tan`.
- String functions `ascii`, `lower`, `ord`, `pos`, `strdup`, `strlen`, `substr`, and `upper`, plus numeric conversion/formatting with `str` and `val`.
- `alen`, `ifval`, `inc`, `dec`, `intercambiar`/`swap`, `max`, `min`, `random`, `pcount`, `paramval`, and `sec`.

With `set_ifs("")`, `leer` reads one character per field, including line breaks. CRLF is read as one LF character. An unterminated final line receives no extra character.

The parser checks names, types, and routine signatures in every branch before execution. Array bounds, division by zero, and execution-limit failures return runtime errors. Input and output are provided by the embedding host. The CLI uses standard streams and supports switching to files with `set_stdin` and `set_stdout`. The `Host::environment` hook covers release-dependent terminal and file services, key input, `runcmd`, and reference outputs from screen queries. `set_ifs` and `set_ofs` are interpreted directly, including array input and display formatting. `ord` uses the first character and rejects empty strings and characters outside the reference's byte-table range; `set_stdout` accepts only the documented `wt` and `at` modes.

Numeric source literals may use `_` between digits, including in the fractional part and exponent, as in `1_000.25_0e+1_2`. Separators must occur between digits. This syntax applies to source literals.

In source code, the predefined logical constants are `TRUE`, `FALSE`, `SI`, and `NO`. Lowercase `true`, `false`, `verdadero`, and `falso` are identifiers. For `leer` input, `TRUE`, `SI`, `FALSE`, and `NO` are accepted in any letter case.

The built-in type names are `numerico`, `cadena`, and `logico`. The parser rejects `numeric`, `string`, `boolean`, and `booleano` as built-in type names and suggests the corresponding SL name. Types declared under `tipos` remain supported. Use `==` for equality in expressions and `=` for assignment. The parser rejects `=` in comparisons and suggests `==`. Use `<>` for inequality. The parser rejects `!=` and suggests `<>`. Use `and` and `or` to evaluate both operands. Use `&&` and `||` for short-circuit evaluation. Negate with `not`; the parser rejects `!`. The lowercase names `y`, `o`, and `no` are identifiers, not logical operators. Uppercase `NO` remains a predefined constant equivalent to `FALSE`. Strings use Unicode characters, while `ord` and `ascii` are limited to the range 0–255. `sec()` uses Unix epoch seconds, following the 2004 reference.

## Current limits

`random` accepts a positive numeric upper bound, including decimals. It returns an integer from zero up to, but excluding, the bound. For example, `random(2.5)` can return `0`, `1`, or `2`.

`sqrt` requires a positive argument. Zero and negative arguments produce a runtime error, as specified by the official function reference.

`int` discards the fractional part toward zero. For example, `int(-3.7)` returns `-3`.

`pos` returns the one-based position of the first match, or `0` if none is found. The optional third argument sets the starting position. An empty search string matches at the starting position when it is within the string or immediately after its last character. The reference does not specify this empty-search case.

`val()` converts a numeric string and returns `0` when it cannot be converted. The entire trimmed string must be numeric. Non-finite values also return `0`. The reference does not specify partial numeric strings, so `val("123abc")` returns `0` in this implementation.

Interactive key input, screen queries and adjustments, and `runcmd` require a host that provides those services. A failed `set_stdin` preserves the active input, separator, and pending fields. A successful switch resets the separator to a comma and discards pending fields. The CLI supports file switching, `terminar`, and clearing an interactive terminal. Passing an empty path to `set_stdin` or `set_stdout` restores the corresponding standard stream. Failed opens leave the current stream in place. Redirected input makes `readkey` return zero. Screen changes have no effect on redirected output, and `get_curpos` returns zero coordinates. The CLI supports `beep` as a pause with an optional terminal bell, whose frequency depends on the terminal. End of input is reported by `eof()` without changing targets on an incomplete read. Inferred declarations are limited to primitive values, as specified by the official SL portal. Values have a 32 MiB logical allocation budget and strings are limited to 16 MiB. These limits exclude allocator overhead and temporary interpreter copies. Type nesting and routine recursion are bounded to protect the host. The official site distinguishes historical language details from behavior supported by individual SLE releases, so exact compatibility for those runtime-specific areas remains edition-dependent.

See [reference coverage](REFERENCE-COVERAGE.md) for the source-by-source feature matrix.

## Source example

Save a minimal program in `example.sl`:

```text
programa ejemplo
inicio
imprimir(42)
fin
```

## Development

Use Rust 1.93 or later for local development. Run these commands from the repository root:

```sh
cargo fmt --all -- --check
cargo check --locked
cargo test --locked --all-targets
```

## Standalone command-line runner

Run it from this repository or after installing the command:

```sh
cargo run --locked -- example.sl
potoo-sl example.sl
```

The CLI reads a UTF-8 source file, passes trailing command-line arguments to `pcount`/`paramval`, and uses standard input/output for `leer` and `imprimir` until switched to a file.

## Install a prebuilt runner

After a release is published, download `SHA256SUMS` and the archive for your platform from the [GitHub Releases page](https://github.com/diegopn/potoo-sl-interpreter/releases). The archive names are:

- Linux x86_64 GNU: `potoo-sl-interpreter-<tag>-x86_64-unknown-linux-gnu.tar.gz`
- Windows x86_64 MSVC: `potoo-sl-interpreter-<tag>-x86_64-pc-windows-msvc.zip`
- Intel macOS: `potoo-sl-interpreter-<tag>-x86_64-apple-darwin.tar.gz`
- Apple silicon macOS: `potoo-sl-interpreter-<tag>-aarch64-apple-darwin.tar.gz`

Replace `<tag>` with the downloaded release tag and use the filename for your platform. The Linux build is made on Ubuntu 22.04 and may require a sufficiently recent glibc. On Linux or macOS, set `archive` to the exact downloaded filename and verify its matching checksum entry before extracting:

```sh
set -euo pipefail
archive="potoo-sl-interpreter-<tag>-x86_64-unknown-linux-gnu.tar.gz"
matches="$(awk -v archive="$archive" '$2 == archive { count++; line = $0 } END { if (count != 1) exit 1; print line }' SHA256SUMS)"
if command -v sha256sum >/dev/null 2>&1; then
  printf '%s\n' "$matches" | sha256sum --check -
else
  printf '%s\n' "$matches" | shasum -a 256 --check -
fi
mkdir -p "$HOME/.local/bin"
tar -xzf "$archive"
install -m 0755 "${archive%.tar.gz}/potoo-sl" "$HOME/.local/bin/potoo-sl"
export PATH="$HOME/.local/bin:$PATH"
```

For Intel or Apple silicon macOS, use the corresponding archive name above. Add the `PATH` line to `~/.profile` or your shell configuration to keep it for future sessions. On Windows PowerShell, use the Windows archive and verify the exact entry before extraction:

```powershell
$archive = "potoo-sl-interpreter-<tag>-x86_64-pc-windows-msvc.zip"
$checksumEntries = @(Get-Content .\SHA256SUMS | Where-Object { $_ -match "^\w+\s+$([regex]::Escape($archive))$" })
if ($checksumEntries.Count -ne 1) { throw "Expected one SHA256SUMS entry for $archive" }
$expected = ($checksumEntries[0] -split '\s+')[0].ToLowerInvariant()
$actual = (Get-FileHash -Algorithm SHA256 $archive).Hash.ToLowerInvariant()
if ($actual -ne $expected) { throw "SHA-256 mismatch for $archive" }
Expand-Archive -Path $archive -DestinationPath .
$bundleDir = [IO.Path]::GetFileNameWithoutExtension($archive)
$installDir = Join-Path $env:LOCALAPPDATA "Programs\potoo-sl"
New-Item -ItemType Directory -Force $installDir | Out-Null
Copy-Item (Join-Path $bundleDir "potoo-sl.exe") $installDir
$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
if (($userPath -split ';') -notcontains $installDir) {
  $updatedPath = if ([string]::IsNullOrWhiteSpace($userPath)) { $installDir } else { "$userPath;$installDir" }
  [Environment]::SetEnvironmentVariable("Path", $updatedPath, "User")
}
$env:Path = "$installDir;$env:Path"
```

The Windows commands add the user-writable install directory to your user `PATH`; open a new terminal to use the command in future sessions.

## Install from source

Install Rust 1.93 or later, then build and install the CLI from this repository:

```sh
cargo build --release --locked --bin potoo-sl
cargo install --path . --locked --bin potoo-sl
```

Cargo installs the command in its configured binary directory, usually `~/.cargo/bin`. Ensure that directory is on `PATH`, then run `potoo-sl example.sl`.

## Use as a Rust library

Call `parse(source)` and then `Interpreter::new(host).run(&program)`. Implement `Host` to provide input, output, positional parameters, and the `environment` operations needed by a program. `HostResponse` can return a value and values written through output parameters. The returned `Execution` contains the final variables and the number of executed statements.

If the host cannot execute `runcmd`, the function returns `127` and execution continues. The interpreter calls `Host::on_warning` with an explanatory message and the host's failure reason. The default callback does nothing. An embedding host can display or record the warning without mixing it into program output. A command that executes and itself returns `127` does not produce this warning.

`Host::on_line` reports each source statement before it executes. Hosts can implement `Host::check_stop` to interrupt execution at step boundaries, including empty loop iterations. Return `Err` with a cancellation message to stop. The default returns `Ok(())` and does not interrupt execution. These checks do not emit source events or request debugger pauses. Hosts remain responsible for interrupting their own blocking operations.

## License

This project is licensed under [GPL-3.0-or-later](LICENSE).

## Support

If this interpreter is useful in your work, you can support its continued development:

<p align="left">
  <a href="https://github.com/sponsors/diegopn"><img alt="Become a sponsor" src="https://img.shields.io/badge/Become_a_sponsor-EA4AAA?style=for-the-badge&logo=githubsponsors&logoColor=white"></a>
</p>

## Project policies

- [Code of Conduct](CODE_OF_CONDUCT.md)
- [Contributing](CONTRIBUTING.md)
- [Security Policy](SECURITY.md)

## DOI and citation

No Figshare DOI is assigned for this project. Use the repository's [main branch](https://github.com/diegopn/potoo-sl-interpreter/tree/main) as the source.

Suggested reference (ABNT NBR 6023:2018):

> NASCIMENTO, Diego Pereira do. *SL Interpreter*. 2026. Programa de computador. Disponível em: https://github.com/diegopn/potoo-sl-interpreter/tree/main. Acesso em: 3 dez. 2026.
