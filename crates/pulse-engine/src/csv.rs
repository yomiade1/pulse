//! CSV output for the CLI. Every field is quoted and spreadsheet formula prefixes are neutralised, because
//! process names and paths are chosen by arbitrary local programs.

/// True when `text` parses as a floating-point number the way .NET `double.TryParse(Float, Invariant)` does.
fn is_number(text: &str) -> bool {
    let t = text.trim_matches(|c: char| c.is_ascii_whitespace());
    !t.is_empty()
        && t.parse::<f64>().is_ok()
        && !t.eq_ignore_ascii_case("inf")
        && !t.eq_ignore_ascii_case("infinity")
        && !t.eq_ignore_ascii_case("nan")
}

pub fn field(value: Option<&str>) -> String {
    let mut text = value.unwrap_or("").to_owned();
    if let Some(first) = text.chars().next()
        && matches!(first, '=' | '+' | '-' | '@' | '\t' | '\r')
        && !is_number(&text)
    {
        text.insert(0, '\'');
    }
    format!("\"{}\"", text.replace('"', "\"\""))
}

pub fn row<'a>(values: impl IntoIterator<Item = Option<&'a str>>) -> String {
    values.into_iter().map(field).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formula_prefixes_are_neutralized() {
        assert_eq!(field(Some("=cmd|' /C calc'!A0")), "\"'=cmd|' /C calc'!A0\"");
        assert_eq!(field(Some("+1+1")), "\"'+1+1\"");
        assert_eq!(field(Some("@SUM(A1)")), "\"'@SUM(A1)\"");
        assert_eq!(field(Some("\tx")), "\"'\tx\"");
    }

    #[test]
    fn numbers_quotes_and_nulls_are_kept() {
        assert_eq!(field(Some("-5.5")), "\"-5.5\"");
        assert_eq!(field(Some("say \"hi\"")), "\"say \"\"hi\"\"\"");
        assert_eq!(field(None), "\"\"");
        assert_eq!(row([Some("a"), Some("b,c")]), "\"a\",\"b,c\"");
    }
}
