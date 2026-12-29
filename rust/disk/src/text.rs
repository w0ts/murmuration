//! Small files of lines key=value

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// As radio_read(): whole, or an error. A file of `cap` bytes or more is not ours
pub fn read(path: &Path, cap: usize) -> io::Result<String> {
    let mut bytes = Vec::new();
    File::open(path)?.take(cap as u64).read_to_end(&mut bytes)?;
    if bytes.len() >= cap {
        return Err(io::ErrorKind::InvalidData.into());
    }
    bytes.truncate(bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len()));
    // a text that was cut in the middle of a letter is still one
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn first_line(text: &str) -> &str {
    text.split('\n').next().unwrap_or_default()
}

/// As radio_field(): the first line with this key; none when it is as long as `cap`, or longer
pub fn field<'a>(text: &'a str, key: &str, cap: usize) -> Option<&'a str> {
    text.split('\n').find_map(|line| line.strip_prefix(key)?.strip_prefix('=')).filter(|v| v.len() < cap)
}

/// As strtoul() reads our numbers: the digits it begins with
pub fn number(text: &str) -> u32 {
    let digits = text.trim_start();
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    digits[..end].parse().unwrap_or(0)
}

/// The same with a sign, for MHz
pub fn signed(text: &str) -> i32 {
    let text = text.trim_start();
    let value = |digits: &str| i32::try_from(number(digits)).unwrap_or(0);
    text.strip_prefix('-').map_or_else(|| value(text), |digits| -value(digits))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields() {
        let text = "seq=12\nsource=fpvos\nsource=raven\nwhy=\nlong=12345678";
        assert_eq!(field(text, "source", 24), Some("fpvos"));
        assert_eq!((field(text, "why", 8), field(text, "sou", 24), field(text, "long", 8)), (Some(""), None, None));
        assert_eq!((number("12a"), number(""), number("-3"), number("99999999999")), (12, 0, 0, 0));
        assert_eq!((signed("5806"), signed("-1"), signed("x")), (5806, -1, 0));
    }
}
