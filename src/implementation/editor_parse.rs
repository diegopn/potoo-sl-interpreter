use super::{Diagnostic, Program, parse_with_inspection};

/// A strict parse or the longest prefix accepted with an editor-only ending.
/// Diagnostics always refer to the original source.
pub struct EditorParse {
    pub program: Option<Program>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Inspects incomplete source using the native parser. Returns None on
/// cancellation. Synthetic endings are only used for inspection, never execution.
pub fn parse_for_editor(source: &str, cancelled: &dyn Fn() -> bool) -> Option<EditorParse> {
    if cancelled() {
        return None;
    }
    let diagnostics = match parse_with_inspection(source) {
        Ok(program) => {
            return (!cancelled()).then_some(EditorParse {
                program: Some(program),
                diagnostics: Vec::new(),
            });
        }
        Err(diagnostics) => diagnostics,
    };
    let mut end = source.len();
    for _ in 0..16 {
        let prefix = &source[..end];
        let mut error_line = 0;
        for ending in ["fin", "inicio\nfin"] {
            if cancelled() {
                return None;
            }
            match parse_with_inspection(&format!("{prefix}\n{ending}")) {
                Ok(program) => {
                    return (!cancelled()).then_some(EditorParse {
                        program: Some(program),
                        diagnostics,
                    });
                }
                Err(errors) => {
                    for error in errors {
                        error_line = error_line.max(error.span.line);
                    }
                }
            }
        }
        let line_start = prefix
            .match_indices('\n')
            .take(error_line.saturating_sub(1))
            .last()
            .map_or(0, |(index, _)| index + 1);
        if line_start == 0 {
            break;
        }
        end = if line_start < end {
            line_start
        } else {
            prefix[..line_start - 1]
                .rfind('\n')
                .map_or(0, |index| index + 1)
        };
        if end == 0 {
            break;
        }
    }
    (!cancelled()).then_some(EditorParse {
        program: None,
        diagnostics,
    })
}
