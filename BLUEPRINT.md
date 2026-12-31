# SL — Architecture Blueprint

## Purpose and scope

Parses SL declarations, expressions and statements, then evaluates routines, built-ins, variables, storage and assignment targets through a host interface. This document describes the current local implementation and the boundaries future changes should preserve. The interpreter remains an independent Rust crate; IDE adapters and cross-interpreter orchestration belong outside this repository.

- Package: `potoo-sl-interpreter` `0.6.0`
- License: `GPL-3.0-or-later`
- Repository: https://github.com/diegopn/potoo-sl-interpreter
- Executable target(s):
- `potoo-sl`

## Runtime lifecycle

```text
source → lexer/parser → declarations/statements → runtime checks/evaluation/execution → Host effects
```

The command-line binary is an adapter: it parses arguments, reads source and options, constructs or selects the host, invokes the library API, and maps diagnostics or runtime failures to process output and exit status. Keep language semantics in the library rather than duplicating them in the CLI.

## Architectural boundaries

- **Syntax:** owns source text scanning, tokens, spans, grammar rules and AST construction. Parser diagnostics should retain source locations.
- **Analysis:** where present, validates names, types, declarations, purity, profiles or other static constraints before execution. It should not perform runtime I/O.
- **Runtime:** owns interpreter state, evaluation order, scope/storage, control flow and built-in dispatch. Keep host effects behind the existing host or I/O interfaces.
- **Language model:** AST, runtime values, types, diagnostics, source locations and domain state are the contracts between phases.
- **CLI:** owns filesystem/terminal integration, argument parsing and process exit behavior. It should call the public library API.

## Source map

The paths below are the current Rust source inventory. Responsibility is grouped by directory and should follow the module name; update this map when modules move or new execution phases are introduced.

- `src/bin/potoo-sl.rs`
- `src/implementation/mod.rs`
- `src/implementation/model.rs`
- `src/implementation/runtime/builtins.rs`
- `src/implementation/runtime/checks.rs`
- `src/implementation/runtime/environment.rs`
- `src/implementation/runtime/evaluation.rs`
- `src/implementation/runtime/mod.rs`
- `src/implementation/runtime/routines.rs`
- `src/implementation/runtime/statements.rs`
- `src/implementation/runtime/storage.rs`
- `src/implementation/runtime/strings.rs`
- `src/implementation/runtime/targets.rs`
- `src/implementation/runtime/values.rs`
- `src/implementation/syntax/declarations/constants.rs`
- `src/implementation/syntax/declarations/mod.rs`
- `src/implementation/syntax/declarations/routines.rs`
- `src/implementation/syntax/declarations/types.rs`
- `src/implementation/syntax/expressions.rs`
- `src/implementation/syntax/lexer.rs`
- `src/implementation/syntax/mod.rs`
- `src/implementation/syntax/statements.rs`
- `src/lib.rs`

## Input switching

Reset the input separator to a comma, clear buffered fields, and clear the EOF state only after `set_stdin` reports success. If it fails, preserve the current input state. The host must leave its active input unchanged on failure.

## Character input

With an empty input separator, preserve line breaks as individual characters. Normalize CRLF to LF and do not synthesize a line break at end of input. Nonempty separators retain the existing line-based field handling.

## Public API and host boundary

The library surface and its host traits are defined in `src/lib.rs` and the modules it re-exports. Prefer the existing parse/check/execute entry points and host abstractions when embedding the interpreter. Host implementations may provide input, output, files, graphics, time, randomness, modules or other services only where the current API exposes them. Avoid global process state and keep host effects observable and testable.

When the host cannot execute `runcmd`, the runtime returns `127` and reports the reason through `Host::on_warning`. The callback is silent by default. Hosts decide how to present or record warnings. A successful host response of `127` is preserved without a warning.

The runtime calls `Host::check_stop` at each execution tick, including loop iterations without statements. It propagates a host error through `RuntimeError` and unwinds routine scopes. Source events remain in `Host::on_line`, which runs before located statements. The default stop check leaves existing hosts unchanged.

## Diagnostics and failure behavior

- Syntax and analysis errors should identify the relevant source span or location where the current model supports it.
- Runtime errors should preserve the interpreter's established diagnostic type and exit behavior.
- Do not silently convert a language error into successful output; keep CLI formatting separate from diagnostic construction.
- When changing evaluation order, scope rules, built-ins or host calls, add a focused regression test for the observable behavior.

## Tests and verification

The integration-test files currently present are:

- `tests/cli.rs`
- `tests/language.rs`

Use unit tests for local helpers and integration tests for language-visible behavior. CLI tests should cover argument handling, input/output and exit codes. Conformance tests should capture documented language semantics; performance tests should measure behavior without fragile wall-clock assertions. Before merging a structural change, run `cargo fmt --all -- --check` and `cargo test --locked --offline` from this crate root.

## Extension and change guide

1. Add or change tokens and grammar in the syntax modules; keep AST construction and source spans consistent.
2. Add static rules to the analysis phase when they can be checked without executing the program.
3. Add runtime semantics in the narrowest existing evaluator, statement, call or built-in module.
4. Add host capabilities only through the existing trait/interface; keep the CLI as one concrete adapter.
5. Add tests for the new syntax, semantic rule, runtime result, diagnostics and host effects as applicable.
6. Update the README's supported-language claims and this blueprint when externally visible behavior or architecture changes.

## Invariants to preserve

- Preserve the language behavior already covered by the test suite, including evaluation order, scope, numeric rules, input/output and diagnostics.
- Keep parser, analyzer, runtime and CLI responsibilities distinct.
- Keep the crate independently buildable with its declared dependencies; do not add a dependency for work already handled by the standard library without measured need.
- Keep resource-heavy or nondeterministic host effects behind explicit interfaces and keep tests deterministic.

## Numeric literal separators

Accept `_` between digits in source literals, including fractional and exponent digits, following section 8 of the 2003 SL notes. Preserve original source ranges for editor inspection and remove separators only when converting the number. Potoo requires each separator to be between two digits. The notes do not give examples of repeated or trailing separators.

## Loop exit

`salir` exits the innermost `mientras`, `repetir...hasta`, or `desde` in the current program or subroutine. Validation rejects it outside a loop, including inside a subroutine called from a loop. The editor exposes it as a loop exit.

## Subroutine declarations

Accept `sub` and `subrutina` as equivalent declaration keywords, following the 2003 SL notes. The parser and editor inspection use the same header recognition.

## Equality syntax

Use `==` for equality in expressions, following table 11 of the SL book. The parser rejects `=` in comparisons and reports `==`. Keep `=` for assignments and declarations.

## Inequality syntax

The lexer accepts `<>` for inequality and rejects `!=` with a diagnostic suggesting `<>`, following table 11 of the SL book.

## Logical syntax

Use `and`, `or`, and `not` for logical operations. Following section 6 of the 2003 SL notes, `and` and `or` evaluate both operands, while `&&` and `||` short-circuit their right operand. Both forms have the same precedence as their word counterparts. Reject `!`, `&`, and `|`. Type-check both operands even when evaluation is skipped, including in constant expressions. Lowercase `y`, `o`, and `no` may be identifiers. Preserve the predefined constant `NO`. In source code, `true`, `false`, `verdadero`, and `falso` are identifiers. For `leer` input, accept `TRUE`, `SI`, `FALSE`, and `NO` regardless of letter case.

## Built-in type names

The type parser recognizes `numerico`, `cadena`, and `logico`. It reports the corresponding name for undeclared `numeric`, `string`, `boolean`, and `booleano`. User-defined types declared with `tipos` are resolved before reporting an unknown type. Keep the editor keyword catalog aligned with the built-in names.

## Signed operands after binary operators

Potoo requires parentheses around a unary sign immediately following a binary expression operator. For example, use `3 + (-2)` in place of `3 + -2`. A sign at the start of an expression, including an assignment value or a function argument, remains valid where the language supports it. Languages without expression grouping can use a separate variable for the signed value.

This is a Potoo policy where the original reference permits the unparenthesized form. The original book uses `a ^ 2 * -b` on page 41. Potoo requires `a ^ 2 * (-b)`. Each interpreter owns its validation and diagnostic.
