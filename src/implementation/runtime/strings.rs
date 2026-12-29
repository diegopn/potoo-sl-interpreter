use super::*;

pub(super) fn checked_integer(value: f64, description: &str) -> Result<i64, RuntimeError> {
    if !value.is_finite()
        || value.fract() != 0.0
        || value < i64::MIN as f64
        || value >= i64::MAX as f64
    {
        return Err(runtime_error(format!(
            "`{description}` must be a finite integer"
        )));
    }
    Ok(value as i64)
}

pub(super) fn string_value<'a>(
    value: &'a Value,
    description: &str,
) -> Result<&'a str, RuntimeError> {
    match value {
        Value::String(text) => Ok(text),
        _ => Err(runtime_error(format!("{description} must be a string"))),
    }
}

pub(super) fn find_string_position(haystack: &str, needle: &str, start: usize) -> usize {
    if start == 0 {
        return 0;
    }

    let byte_start = match haystack.char_indices().nth(start - 1) {
        Some((byte_index, _)) => byte_index,
        None => {
            return if needle.is_empty() && start == haystack.chars().count().saturating_add(1) {
                start
            } else {
                0
            };
        }
    };
    let suffix = &haystack[byte_start..];
    suffix
        .find(needle)
        .map(|byte_at| start + suffix[..byte_at].chars().count())
        .unwrap_or(0)
}

pub(super) fn string_slice(text: &str, start: usize, length: Option<usize>) -> String {
    let byte_start = text
        .char_indices()
        .nth(start.saturating_sub(1))
        .map(|(byte_index, _)| byte_index)
        .unwrap_or(text.len());
    let suffix = &text[byte_start..];
    let byte_end = length
        .and_then(|length| {
            suffix
                .char_indices()
                .nth(length)
                .map(|(byte_index, _)| byte_start + byte_index)
        })
        .unwrap_or(text.len());
    text[byte_start..byte_end].to_owned()
}

pub(super) fn replace_string_character(
    text: &str,
    position: usize,
    replacement: char,
) -> Option<String> {
    let mut characters = text.char_indices().skip(position.checked_sub(1)?);
    let (byte_start, _) = characters.next()?;
    let byte_end = characters
        .next()
        .map(|(byte_index, _)| byte_index)
        .unwrap_or(text.len());

    let mut updated = String::with_capacity(
        text.len()
            .saturating_sub(byte_end - byte_start)
            .saturating_add(replacement.len_utf8()),
    );
    updated.push_str(&text[..byte_start]);
    updated.push(replacement);
    updated.push_str(&text[byte_end..]);
    Some(updated)
}

#[cfg(test)]
mod memory_optimization_tests {
    use super::{Value, find_string_position, replace_string_character, set_nested, string_slice};

    #[test]
    fn position_search_keeps_unicode_and_empty_search_positions() {
        let text = "café café";

        assert_eq!(find_string_position(text, "é", 1), 4);
        assert_eq!(find_string_position(text, "é", 6), 9);
        assert_eq!(find_string_position(text, "", 10), 10);
        assert_eq!(find_string_position(text, "", 11), 0);
    }

    #[test]
    fn string_slices_keep_character_counts_and_out_of_range_behavior() {
        let text = "açã🙂";

        assert_eq!(string_slice(text, 2, Some(2)), "çã");
        assert_eq!(string_slice(text, 2, None), "çã🙂");
        assert_eq!(string_slice(text, 1, Some(0)), "");
        assert_eq!(string_slice(text, 2, Some(99)), "çã🙂");
        assert_eq!(string_slice(text, 6, Some(2)), "");
    }

    #[test]
    fn indexed_string_replacement_keeps_unicode_and_bounds() {
        assert_eq!(
            replace_string_character("açã🙂", 2, 'ж').as_deref(),
            Some("aжã🙂")
        );
        assert_eq!(replace_string_character("aç", 3, '🙂'), None);
        assert_eq!(replace_string_character("aç", 0, '🙂'), None);
    }

    #[test]
    fn nested_string_replacement_keeps_unicode_and_bounds() {
        let mut value = Value::String("açã🙂".to_owned());

        set_nested(&mut value, &[2], Value::String("ж".to_owned()))
            .expect("valid nested string replacement");

        assert_eq!(value, Value::String("aжã🙂".to_owned()));
        assert!(set_nested(&mut value, &[6], Value::String("x".to_owned())).is_err());
    }
}

pub(super) fn string_position(value: f64) -> Result<Option<usize>, RuntimeError> {
    let index = checked_integer(value, "string index")?;
    Ok(usize::try_from(index).ok().filter(|index| *index > 0))
}

pub(super) fn string_at(text: &str, index: f64) -> Result<String, RuntimeError> {
    Ok(string_position(index)?
        .and_then(|position| text.chars().nth(position - 1))
        .map_or_else(String::new, |character| character.to_string()))
}

pub(super) fn replace_string_at(
    text: &mut String,
    index: f64,
    replacement: Value,
) -> Result<(), RuntimeError> {
    let Value::String(replacement) = replacement else {
        return Err(runtime_error("a string index accepts a character string"));
    };
    let mut chars = replacement.chars();
    let Some(character) = chars.next() else {
        return Err(runtime_error("a string index needs one character"));
    };
    if chars.next().is_some() {
        return Err(runtime_error("a string index needs one character"));
    }
    if let Some(position) = string_position(index)? {
        if let Some(updated) = replace_string_character(text, position, character) {
            *text = updated;
        }
    }
    Ok(())
}
