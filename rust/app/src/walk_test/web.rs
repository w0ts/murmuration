//! The goggles' web page asks for Settings, over the socket.

use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;

use super::*;

/// Controls, as in the page's address
const CONTROLS: i32 = Place::Controls as i32;

/// As the web server does, and Home goes on meanwhile
pub(super) fn ask(w: &World, app: &mut App, what: &str) -> String {
    let mut line = UnixStream::connect(w.0.join("run/home/web.sock")).unwrap();
    line.write_all(what.as_bytes()).unwrap();
    line.shutdown(Shutdown::Write).unwrap();
    line.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
    for _ in 0..3 {
        app.web_step();
    }
    let mut got = String::new();
    line.read_to_string(&mut got).unwrap();
    got
}

/// The words that press this row, as it is now
fn row(page: &str, label: &str) -> String {
    let at = page.find(&format!("\"label\":\"{label}\"")).unwrap_or_else(|| panic!("no {label} in {page}"));
    let id = page[..at].rsplit("\"id\":").next().unwrap().trim_end_matches(',');
    let value = page[at..].split("\"value\":\"").nth(1).unwrap().split('"').next().unwrap();
    format!("{id}\n{label}\n{value}")
}

pub(super) fn from_the_browser(w: &World) {
    let mut app = w.calm(Air::Nothing);
    let mark = w.0.join("run/home/secret");
    let was = app.place;
    app.secret_step();
    assert!(!mark.exists());
    app.go(Place::System, 0);
    app.draw();
    assert!(mark.exists(), "before the user name is in the picture");
    app.go(was, 0);
    app.draw();
    assert!(mark.exists(), "the picture before is still on its way");
    app.now += 2000;
    app.secret_step();
    assert!(!mark.exists());
    let place = app.place;
    let all = ask(w, &mut app, &format!("change\npage\n{CONTROLS}\n0"));
    let hold = row(&all, "Hold Back: stop receiver");
    let (before, press) = (app.fleet.hold, format!("right\n{CONTROLS}\n0\n{hold}"));
    let after = ask(w, &mut app, &format!("change\n{press}"));
    assert!(app.fleet.hold != before && row(&after, "Hold Back: stop receiver") != hold, "{after}");
    assert_eq!(home_pages::fleet::load(&app.places.fleet()).hold, app.fleet.hold, "it is kept");
    let now = app.fleet.hold;
    assert!(ask(w, &mut app, &format!("change\n{press}")).contains("Changed meanwhile"));
    let fresh = format!("right\n{CONTROLS}\n0\n{}", row(&after, "Hold Back: stop receiver"));
    assert!(ask(w, &mut app, &format!("read\n{fresh}")).contains("Not now"));
    assert_eq!((app.fleet.hold, app.place), (now, place), "nothing else, and Home stays where it is");
    assert_eq!(ask(w, &mut app, "nonsense"), "{}");
    assert!(ask(w, &mut app, "read\nlog\n0\n0\n").contains("\"logs\":[\"All logs\""));
    let list = ask(w, &mut app, "change\nclips");
    let n = app.recordings.clips.list.len();
    assert!(n > 0 && list.matches("\"who\"").count() == n && list.contains("100MEDIA/DJI_0101.MOV"), "{list}");
    for _ in 0..n {
        ask(w, &mut app, "change\nclips");
    }
    let last = ask(w, &mut app, "change\nclips");
    assert!(last.contains("\"more\":false") && last.contains("\"long\":"), "{last}");
    assert_eq!(app.place, place);
    // what is open here keeps its place in the list
    let new = w.0.join("DCIM/100MEDIA/DJI_0999.MOV");
    fs::copy(w.0.join("DCIM/100MEDIA/DJI_0101.MOV"), &new).unwrap();
    app.place = Place::ClipDelete;
    ask(w, &mut app, "change\nclips");
    assert_eq!(app.recordings.clips.list.len(), n);
    app.place = place;
    ask(w, &mut app, "change\nclips");
    assert_eq!(app.recordings.clips.list.len(), n + 1);
    fs::remove_file(new).unwrap();
    drop(app);

    let mut app = w.calm(Air::Lost);
    let before = app.fleet.hold;
    let page = ask(w, &mut app, &format!("change\npage\n{CONTROLS}\n0"));
    let press = format!("sure\nright\n{CONTROLS}\n0\n{}", row(&page, "Hold Back: stop receiver"));
    assert!(ask(w, &mut app, &press).contains("Not now"), "a drone may be in the air");
    assert_eq!(app.fleet.hold, before);
}
