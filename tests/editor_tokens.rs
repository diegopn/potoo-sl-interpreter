use potoo_sl_interpreter::{EditorTokenKind as K, editor_tokens};

#[test]
fn uses_native_tokens_and_unicode_character_offsets() {
    let source = r#"// se 9
"ação🙂 44" si ident12 -12 3.5
"aberto 77"#;
    let chars: Vec<_> = source.chars().collect();
    let tokens = editor_tokens(source, &|| false).expect("tokens");
    let actual: Vec<_> = tokens
        .into_iter()
        .map(|token| (token.kind, chars[token.range].iter().collect::<String>()))
        .collect();
    assert_eq!(
        actual,
        [
            (K::Keyword, "si".to_owned()),
            (K::Identifier, "ident12".to_owned()),
            (K::Number, "12".to_owned()),
            (K::Number, "3.5".to_owned()),
        ]
    );
}

#[test]
fn cancelled_highlighting_returns_no_partial_results() {
    use std::cell::Cell;
    let calls = Cell::new(0);
    let cancelled = || {
        calls.set(calls.get() + 1);
        calls.get() > 4
    };
    assert!(editor_tokens(&"ident12 ".repeat(50_000), &cancelled).is_none());
}
