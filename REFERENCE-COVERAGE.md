# SL reference coverage

This crate follows the language described in the Universidad Nacional de Asunción SL book and the official standard-function reference. It does not emulate the SLE editor or compiler UI. Platform-specific terminal, file, keyboard, and operating-system services are exposed through the host API.

| Area in the reference | Implemented profile |
| --- | --- |
| Identifiers and reserved words (book, pp. 15–16) | Case-sensitive identifiers of at most 32 characters; ASCII letters, digits, `_`, and `ñ`/`Ñ` are accepted, with a letter or `_` first. Accented letters and reserved words are rejected as identifiers; language keywords are matched in lowercase. |
| Basic types, constants, and declarations (book, pp. 25–28; official portal) | The built-in names are `numerico`, `cadena`, and `logico`. Undeclared `numeric`, `string`, `boolean`, and `booleano` are rejected with suggestions. Numeric source literals accept `_` between digits in the integer, fractional, and exponent parts. Numeric, string, and logical values; global and subroutine-local scalar constants; predefined `TRUE`, `FALSE`, `SI`, and `NO` in source code, with lowercase `true`, `false`, `verdadero`, and `falso` available as identifiers. Logical input accepts the four predefined names in any letter case; typed initializers and inferred primitive initializers; default initialization for declarations without an initializer. |
| Arrays | Fixed and open vectors and n-dimensional matrices, one-based indexing, dynamic sizing with dim, nested arrays, arrays of records, structured literals, and the optional fill marker for fixed-size arrays. Open dimensions can be resized on variable and record-field targets. |
| Records and named types | Inline records, nested record fields, record aliases, aliases of other types, structural type compatibility by field order and type, positional aggregate initialization, and record assignment. Field names are unique within a record. |
| Expressions and control | Arithmetic, relational and logical operators, including the reference inequality `<>`. The parser requires `==` for equality in expressions and rejects `=` there with a suggestion to use `==`. Assignments and declarations use `=`. The parser rejects `!=` with a suggestion to use `<>`. Logical operations use `and`, `or`, and `not`. Following the 2003 notes, `and` and `or` evaluate both operands, while `&&` and `||` short-circuit. The parser rejects `!`, `&`, and `|`. Lowercase `y`, `o`, and `no` are identifiers rather than operators. `NO` remains a predefined logical constant. String concatenation, si, eval / caso, mientras, repetir / hasta, and desde. The 2003 SL `salir` statement exits the innermost loop and is rejected outside a loop. |
| Subprograms | Procedures and functions declared with `sub` or `subrutina` (2003 SL notes), local declarations and types, value and ref parameters, recursion, and scalar or aggregate return values. |
| Input and output | Scalar, array, and record reads; value display with the configured input and output separators. An empty `set_ifs` reads individual characters including line breaks. CRLF is normalized to LF. A failed `set_stdin` preserves the separator, buffered fields, and EOF state. The 2003 notes do not specify failed switches; this is the Potoo policy. |
| Standard functions | The documented mathematical, string, conversion, array, parameter, random, and mutation functions listed in the README. `ord`/`ascii` use the reference's 0–255 character table; `str` accepts all four documented format forms; `set_stdout` validates `wt`/`at`. Host-backed functions require an embedding host. |

Known gaps:

- Terminal, file, keyboard, and operating-system functions depend on host services. When `runcmd` cannot execute, the runtime returns `127` and exposes the reason through `Host::on_warning`. A command that returns `127` itself does not trigger a warning. The default CLI does not execute external commands.
- Some terminal APIs and behavior vary among SLE releases. Their host contract remains based on the selected historical reference.
- `random` accepts positive decimal bounds. Its integer result is at least zero and strictly less than the bound. The reference does not specify fractional bounds explicitly.
- The official function reference requires a positive argument to `sqrt` and specifies a runtime error otherwise. This profile therefore rejects zero as well as negative arguments.
- The reference describes `int` as extracting the integer part. This profile truncates toward zero for negative values, so `int(-3.7)` returns `-3`. The reference's example uses a positive number.
- The reference defines `pos` as returning the first match or zero when no match is found. It does not define an empty search string. This implementation treats it as a match at the requested starting position through the position just after the last character.
- `val` returns zero for strings that cannot be interpreted as numbers. The reference does not specify partial numeric strings; this implementation requires the entire trimmed string to be numeric and returns zero for non-finite values.
- The source does not define `ord` behavior for an empty string or characters outside its 0–255 table. This profile reports a runtime error for both.
- Named constants are limited to primitive values and scalar constant expressions. The parser rejects direct writes and writes through reference parameters, mutating standard functions, and host output parameters during compilation. Inferred declarations are limited to the primitive types named by the official portal; typed declarations can use structured initializers.

## Sources

- [SL book, Universidad Nacional de Asunción](https://www.cnc.una.py/sl/libro-sl.pdf), especially chapters 5, 8, 9, and 11.
- [Official SL standard-function reference](https://www.cnc.una.py/sl/SL-stdf.html).
- [Official SL portal](https://www.cnc.una.py/sl/SL-index.html).
