//! tg_theme.h from Home's theme.rs, for theme.sh.   theme_h < theme.rs > tg_theme.h

use std::io::{read_to_string, stdin, stdout, Error, Write};

fn main() -> Result<(), Error> {
    stdout().write_all(home_flock::theme_h::header(&read_to_string(stdin())?).as_bytes())
}
