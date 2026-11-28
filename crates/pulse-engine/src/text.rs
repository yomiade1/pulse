//! Text that other local programs control (process names, paths, window and container names, session
//! metadata, command lines) is untrusted (S2). Before it leaves the engine it is capped in length and stripped
//! of control and invisible formatting characters, so it cannot smuggle terminal escapes, fake line breaks or
//! hidden instructions into a terminal, a log or an assistant's context.

/// Length caps in UTF-16 code units (the unit Windows and the 0.2.1 contract use).
pub const NAME_LIMIT: usize = 260;
pub const PATH_LIMIT: usize = 32_767;
pub const COMMAND_LINE_LIMIT: usize = 32_767;
pub const FIELD_LIMIT: usize = 1024;
pub const RAW_JSON_LIMIT: usize = 4096;

fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{200B}'..='\u{200F}' // zero-width spaces and direction marks
            | '\u{202A}'..='\u{202E}' // bidirectional embeddings and overrides
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}' // bidirectional isolates
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{E0000}'..='\u{E007F}') // tag characters
}

/// Removes control and invisible formatting characters and caps the length, marking truncation with `…`.
pub fn clean(text: &str, limit: usize) -> String {
    let mut out = String::with_capacity(text.len().min(limit * 3));
    let mut units = 0usize;
    let mut truncated = false;
    for c in text.chars() {
        if invisible(c) {
            continue;
        }
        let width = c.len_utf16();
        if units + width > limit {
            truncated = true;
            break;
        }
        units += width;
        out.push(c);
    }
    if truncated {
        while units + 1 > limit {
            match out.pop() {
                Some(c) => units -= c.len_utf16(),
                None => break,
            }
        }
        out.push('…');
    }
    out
}

pub fn name(text: &str) -> String {
    clean(text, NAME_LIMIT)
}

pub fn path(text: &str) -> String {
    clean(text, PATH_LIMIT)
}

pub fn field(text: &str) -> String {
    clean(text, FIELD_LIMIT)
}

pub fn option_field(text: Option<&str>) -> Option<String> {
    text.map(field)
}

/// Command lines keep tabs as spaces so arguments stay separated after control characters are removed.
pub fn command_line(text: &str) -> String {
    clean(&text.replace(['\t', '\r', '\n'], " "), COMMAND_LINE_LIMIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_controls_and_invisible_characters() {
        assert_eq!(
            clean("a\u{1b}[31mb\nc\u{202e}d\u{200b}e\u{e0041}", 100),
            "a[31mbcde"
        );
    }

    #[test]
    fn caps_length_in_utf16_units() {
        assert_eq!(clean("abcdef", 4), "abc…");
        assert_eq!(clean("abcd", 4), "abcd");
        assert_eq!(clean("😀😀😀", 4), "😀…");
        assert_eq!(name(&"x".repeat(300)).encode_utf16().count(), NAME_LIMIT);
    }

    #[test]
    fn command_lines_keep_argument_separation() {
        assert_eq!(command_line("a\tb\r\nc"), "a b  c");
    }
}
