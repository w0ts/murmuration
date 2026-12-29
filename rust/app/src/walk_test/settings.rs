//! What the User has chosen counts from Home's first picture on, not only after a page or a button has looked at it.

use super::*;
use home_pages::parts::HOME;

const KEPT: &str = "data/tinkerglass/config/home.conf";

pub(super) fn are_there_from_the_start(w: &World) {
    fs::create_dir_all(w.0.join("data/tinkerglass/config")).unwrap();
    let before = fs::read_to_string(w.0.join(KEPT)).ok();
    let app = w.fresh(Air::Nothing);
    let given = app.own_setting("background").to_owned();
    assert_ne!(given, "Stars", "the test needs a choice that is not the delivered one");
    let kept = "background=Stars\nup_down=Swapped in menus\nvolume=20\n";
    w.put(KEPT, kept);
    let mut app = w.fresh(Air::Nothing);
    let now = |app: &App| ["background", "up_down", "volume"].map(|key| app.own_setting(key).to_owned());
    assert_eq!(now(&app), ["Stars", "Swapped in menus", "20"], "from the start");
    // a button looks at them again and writes its own one, as the front camera's does: nothing else changes, on the screen and in the file
    let own = app.parts.place(HOME).unwrap();
    app.parts.list[own].look_at_settings();
    assert!(app.set(own, "all", "on"));
    assert_eq!(now(&app), ["Stars", "Swapped in menus", "20"], "after a button");
    assert_eq!(fs::read_to_string(w.0.join(KEPT)).unwrap(), format!("{kept}all=1\n"));
    match before {
        Some(text) => w.put(KEPT, &text),
        None => w.away(KEPT),
    }
}
