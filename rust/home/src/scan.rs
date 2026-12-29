//! Numbers in the text that other programs write, taken as C's scanf takes them.

/// The number at the beginning, after spaces, and what follows it. One that is too large is no number.
pub fn number(text: &str) -> Option<(i64, &str)> {
    let text = text.trim_ascii_start();
    let sign = usize::from(text.starts_with(['-', '+']));
    let digits = text[sign..].bytes().take_while(u8::is_ascii_digit).count();
    let (number, rest) = text.split_at(sign + digits);
    Some((number.parse().ok()?, rest))
}

/// The number right after `key`, wherever that is first
pub fn after(text: &str, key: &str) -> Option<i64> {
    number(text.split_once(key)?.1).map(|(n, _)| n)
}

/// As many bytes as `room`, but whole characters
pub fn cut(text: &str, room: usize) -> &str {
    &text[..text.floor_char_boundary(room)]
}

/// As many of the characters at the beginning as fit, at least one, and the rest
pub fn run(text: &str, most: usize, is: impl Fn(char) -> bool) -> Option<(&str, &str)> {
    let end = text.find(|c| !is(c)).unwrap_or(text.len()).min(most);
    (end > 0).then(|| text.split_at_checked(end)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(number(" -12<-> 5"), Some((-12, "<-> 5")));
        assert_eq!(number("+7"), Some((7, "")));
        assert_eq!((number(""), number("-"), number("x1"), number("99999999999999999999")), (None, None, None, None));
        assert_eq!((after("a rpm[ 90] rpm[7]", "rpm["), after("rpm[x", "rpm["), after("", "rpm[")), (Some(90), None, None));
    }

    #[test]
    fn a_cut_keeps_whole_characters() {
        assert_eq!((cut("a°b", 2), cut("a°b", 3), cut("a", 9)), ("a", "a°", "a"));
    }
}
