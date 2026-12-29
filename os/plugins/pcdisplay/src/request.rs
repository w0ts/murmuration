//! What a PC, or the user, wants from the program: its options. They come as a row of the page, the only thing that the
//! core's channel can carry to a plugin.

const START: &str = "start";
/// Back ends it. Always there.
const BACK: &str = "-b";
/// What a PC may ask for: one session, no head tracking, no video.
const KNOWN: [&str; 4] = [BACK, "-1", "-H", "-V"];

#[derive(Clone, Debug, PartialEq)]
pub struct Request(Vec<&'static str>);

impl Request {
    /// The waiting picture, for one PC after another.
    pub fn waiting() -> Self {
        Request(vec![BACK])
    }

    /// The options that the program was called with. An unknown one is refused, not left out: the PC counts on it.
    pub fn new<'a>(args: impl IntoIterator<Item = &'a str>) -> Result<Self, String> {
        let mut all = vec![BACK];
        for arg in args {
            let known = KNOWN.iter().find(|k| **k == arg);
            let known = known.ok_or(format!("PC display does not take {arg} from a PC"))?;
            if !all.contains(known) {
                all.push(known);
            }
        }
        Ok(Request(all))
    }

    pub fn to_row(&self) -> String {
        format!("{START} {}", self.0.join(" "))
    }

    pub fn from_row(row: &str) -> Option<Self> {
        let mut words = row.split(' ');
        (words.next() == Some(START))
            .then(|| Self::new(words).ok())
            .flatten()
    }

    pub fn args(&self) -> &[&'static str] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_go_there_and_back() {
        for (args, row) in [
            (vec![], "start -b"),
            (vec!["-1"], "start -b -1"),
            (vec!["-b", "-1", "-H", "-1"], "start -b -1 -H"),
        ] {
            let request = Request::new(args).unwrap();
            assert_eq!(request.to_row(), row);
            assert_eq!(Request::from_row(row), Some(request));
        }
    }

    #[test]
    fn what_a_pc_may_not_ask_for_is_refused() {
        for bad in ["-p", "-A", "-l/data/x", ""] {
            assert!(Request::new([bad]).is_err());
            assert_eq!(Request::from_row(&format!("start -b {bad}")), None);
        }
        assert_eq!(Request::from_row("vouch"), None);
    }
}
