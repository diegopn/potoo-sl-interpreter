use super::super::model::TokenKind;
use std::ops::Range;

/// A native lexical token for source highlighting. Ranges count Unicode characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorToken {
    pub range: Range<usize>,
    pub kind: EditorTokenKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorTokenKind {
    Keyword,
    Number,
    Identifier,
}

/// Returns native tokens for highlighting, including from incomplete source.
/// Comments and literals are omitted. Cancellation returns None.
pub fn editor_tokens(source: &str, cancelled: &dyn Fn() -> bool) -> Option<Vec<EditorToken>> {
    let regions = super::super::editor::editor_regions(source, cancelled)?;
    let mut chars = Vec::new();
    for (index, c) in source.chars().enumerate() {
        if index % 4096 == 0 && cancelled() {
            return None;
        }
        chars.push(c);
    }
    for region in regions {
        if cancelled() {
            return None;
        }
        for c in chars.get_mut(region.range)? {
            if *c != '\n' {
                *c = ' ';
            }
        }
    }
    let masked: String = chars.into_iter().collect();
    let mut result = Vec::new();
    let mut base = 0;
    for (line, source) in masked.split('\n').enumerate() {
        if cancelled() {
            return None;
        }
        let tokens = super::lexer::tokens_for_highlight(source, line + 1, cancelled)?;
        for token in tokens {
            if cancelled() {
                return None;
            }
            let kind = match token.kind {
                TokenKind::Name(word)
                    if super::super::language_info::LANGUAGE_KEYWORDS.contains(&word.as_str()) =>
                {
                    EditorTokenKind::Keyword
                }
                TokenKind::Name(_) => EditorTokenKind::Identifier,
                TokenKind::Number(_) => EditorTokenKind::Number,
                _ => continue,
            };
            result.push(EditorToken {
                range: base + token.column - 1..base + token.end_column - 1,
                kind,
            });
        }
        base += source.chars().count() + 1;
    }
    (!cancelled()).then_some(result)
}
