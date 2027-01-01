//! What the flight controller writes on the screen, read for a recording's subtitles: the battery. The receivers leave the
//! letters as they came in run/radio/osd once a second (radio/osd_say.h); a lossless recording has them with each picture.
//!
//! The flight controller sends letters, not values. A value is known by its symbol, and those are Betaflight's
//! (betaflight/src/main/drivers/osd_symbols.h): of another flight controller nothing is read. What is not surely a value is none.

use crate::notes;

/// Two bytes each, 53 by 20 at most
const COLS: usize = 53;
const ROWS: usize = 20;
/// The first line of the file
const LINE: usize = 96;
pub const FILE_MOST: u64 = (LINE + COLS * ROWS * 2) as u64;

/// Letters that old are not shown any more, nor noted, whatever the user chose for the screen: OSD_OLD_MS of radio/osd_old.h
const OLD_MS: i64 = 3000;

const BATTERIES: std::ops::RangeInclusive<u8> = 0x90..=0x97;
const VOLT: u8 = 0x06;
/// Between a symbol and its number
const BLANKS: usize = 2;
/// As its goggles name them; without a name it is taken for Betaflight's, as its own OSD is drawn
const LIKE_BETAFLIGHT: [&str; 4] = ["", "BTFL", "EMUF", "QUIC"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grid {
    pub cols: usize,
    /// Of another font page it is the same symbol in another colour
    cells: Vec<u8>,
    /// The flight controller's name, "BTFL"
    pub fc: String,
}

impl Grid {
    /// `None`: not a grid
    pub fn new(cols: usize, rows: usize, bytes: &[u8], fc: &str) -> Option<Self> {
        let fits = (1..=COLS).contains(&cols) && (1..=ROWS).contains(&rows) && bytes.len() >= cols * rows * 2;
        fits.then(|| Self { cols, cells: bytes[..cols * rows * 2].as_chunks::<2>().0.iter().map(|b| b[0]).collect(), fc: fc.into() })
    }

    /// The battery's
    pub fn volts(&self) -> Option<f32> {
        if !LIKE_BETAFLIGHT.contains(&&*self.fc) {
            return None;
        }
        // that of a cell stands beside that of the whole battery
        self.cells.chunks(self.cols).flat_map(|r| (0..r.len()).filter_map(|i| volts(&r[i..]))).reduce(f32::max)
    }
}

fn after_blanks(cells: &[u8]) -> &[u8] {
    let n = cells.iter().take(BLANKS).take_while(|c| matches!(c, 0 | b' ')).count();
    &cells[n..]
}

/// "15.83" and how many cells it has
fn digits(cells: &[u8]) -> (&str, usize) {
    let n = cells.iter().take_while(|c| c.is_ascii_digit() || **c == b'.').count();
    (std::str::from_utf8(&cells[..n]).unwrap_or_default(), n)
}

fn volts(cells: &[u8]) -> Option<f32> {
    let rest = after_blanks(cells.strip_prefix(&[*cells.first()?]).filter(|_| BATTERIES.contains(&cells[0]))?);
    let (text, n) = digits(rest);
    let volts: f32 = text.parse().ok().filter(|_| rest.get(n) == Some(&VOLT))?;
    (0.5..100.0).contains(&volts).then_some(volts)
}

/// The file of a receiver: "source=open_ofdm at=<ms, monotonic> cols=53 rows=20 fc=BTFL", then the letters. When, and what
pub fn parse(bytes: &[u8], source: &str) -> Option<(i64, Grid)> {
    let end = bytes.iter().take(LINE).position(|b| *b == b'\n')?;
    let line = std::str::from_utf8(&bytes[..end]).ok()?.replace(' ', "\n");
    let word = |key: &str| notes::field(&line, key);
    if word("source")? != source {
        return None;
    }
    let grid = Grid::new(word("cols")?.parse().ok()?, word("rows")?.parse().ok()?, &bytes[end + 1..], word("fc")?)?;
    Some((word("at")?.parse().ok()?, grid))
}

/// How many whole seconds ago letters came, both times in ms: noted as of then, or they would seem fresh for longer than they
/// were on the screen. `None`: they are old
pub fn since(then: i64, now: i64) -> Option<i64> {
    let ago = now - then;
    (0..OLD_MS).contains(&ago).then_some(ago / 1000)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn letters_are_noted_as_of_when_they_came() {
        let at = |ago: i64| since(50_000, 50_000 + ago);
        assert_eq!([0, 999, 1000, 2900].map(at), [Some(0), Some(0), Some(1), Some(2)]);
        assert_eq!([3000, 3100, 90_000, -1].map(at), [None; 4]);
        let header = include_str!("../../../mods/home/radio/osd_old.h");
        assert!(header.contains(&format!("#define OSD_OLD_MS   {OLD_MS}\n")), "the screen's, as it comes");
    }

    /// Each line a row; `{89}` is a symbol
    pub(crate) fn letters(cols: usize, lines: &[&str]) -> Vec<u8> {
        let mut out = Vec::new();
        for line in lines {
            let mut row = Vec::new();
            let mut rest = *line;
            while let Some(c) = rest.chars().next() {
                if c == '{' {
                    row.push(u8::from_str_radix(&rest[1..3], 16).unwrap());
                    rest = &rest[4..];
                } else {
                    row.push(c as u8);
                    rest = &rest[1..];
                }
            }
            row.resize(cols, 0);
            // the second byte: a font page
            out.extend(row.into_iter().flat_map(|c| [c, 1]));
        }
        out
    }

    fn says(lines: &[&str]) -> Option<f32> {
        Grid::new(40, lines.len(), &letters(40, lines), "BTFL").unwrap().volts()
    }

    #[test]
    fn the_battery() {
        assert_eq!(says(&["  {91}15.83{06}  {93} 3.95{06}"]), Some(15.83));
        for no in ["15.83{06}", "{91}15.83", "{91}   15.8{06}", "{91}1.5.8{06}", "{91}{06}", "{91}", "{91}--.-{06}", "{91}250.0{06}"] {
            assert_eq!(says(&[no]), None, "{no}");
        }
    }

    #[test]
    fn another_flight_controller_has_other_symbols() {
        let cells = letters(40, &["{91}15.83{06}"]);
        assert_eq!(Grid::new(40, 1, &cells, "INAV").unwrap().volts(), None);
        assert!(Grid::new(40, 1, &cells, "").unwrap().volts().is_some());
    }

    #[test]
    fn a_receivers_file() {
        let file = |head: &str| [head.as_bytes(), &letters(20, &["{91}15.8{06}", ""])[..]].concat();
        let good = file("source=fpvos at=1234 cols=20 rows=2 fc=\n");
        let (at, grid) = parse(&good, "fpvos").unwrap();
        assert_eq!((at, grid.volts()), (1234, Some(15.8)));
        assert!(parse(&good, "open_ofdm").is_none(), "another one's");
        assert!(parse(&good[..good.len() - 1], "fpvos").is_none(), "cut off");
        for no in ["", "\n", "source=fpvos at=1 cols=0 rows=2 fc=\n", "source=fpvos at=1 cols=54 rows=2 fc=\n", "source=fpvos cols=20 rows=2 fc=\n"] {
            assert!(parse(&file(no), "fpvos").is_none(), "{no}");
        }
    }
}
