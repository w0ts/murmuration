//! Another program shows its picture instead of DJI's (core.display's gui_hide), and which keys it wants to have: the lease's
//! line, `<pid> alpha=<n> keys=<code>,<code>...`.

use home_ui::contract::{FILE_GUI_HIDDEN, FILE_GUI_HIDE, FILE_POPUP_LOCK, FILE_UI_BUSY, PATH_RUN};
use home_ui::tg;

use crate::notes;

fn file(name: &str) -> String {
    format!("{PATH_RUN}/{name}")
}

pub fn is_held() -> bool {
    tg::is_held(&file(FILE_GUI_HIDE))
}

/// And core.display has done it: a program may ask while the camera view still closes, and DJI's screen is seen until then
pub fn has_screen() -> bool {
    is_held() && tg::path(&file(FILE_GUI_HIDDEN)).exists()
}

fn has(line: &str, code: u16) -> bool {
    let keys = line.split_once(" keys=").map_or("", |(_, keys)| keys);
    keys.split(',').map_while(|k| k.trim_end().parse::<u16>().ok()).any(|k| k == code)
}

/// This key is the picture's, and nothing of DJI's lies over it
pub fn claims(code: u16) -> bool {
    !tg::path(&file(FILE_UI_BUSY)).exists()
        && !tg::is_held(&file(FILE_POPUP_LOCK))
        && is_held()
        && notes::beginning(&tg::path(&file(FILE_GUI_HIDE)), 159).is_some_and(|line| has(&line, code))
}

#[cfg(test)]
mod tests {
    use super::has;

    #[test]
    fn keys_of_a_line() {
        assert!(has("4711 alpha=255 keys=108,103,105     \n", 103) && has("4711 alpha=000 keys=108,103,105\n", 105));
        assert!(!has("103 alpha=255 keys=108\n", 103) && !has("4711 alpha=255\n", 103) && !has("4711 alpha=255 keys=\n", 0));
        assert!(!has("4711 alpha=255 keys=1031,10\n", 103));
    }
}
