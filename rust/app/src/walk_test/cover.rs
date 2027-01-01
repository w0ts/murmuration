//! Home's program over DJI's small picture, while the camera view closes for a receiver.

use super::*;
use crate::room::tests as room;

/// The page of a start covers DJI's small picture until the view has closed. A DJI drone that comes, was armed when it was lost, or is armed has the
/// screen at once
pub fn gives_way(w: &World) {
    let ready = w.0.join("cover.ready");
    let script = format!("trap '' USR2; trap 'exit 3' TERM; echo > '{}'; while :; do sleep 0.02; done", ready.display());
    let cases: [(&str, fn(&mut App)); 3] = [
        ("linked", |app| app.receive.dji.linked = Some(true)),
        ("lost", |app| (app.receive.dji.lost, app.receive.dji.aloft) = (Some(99), Some(99))),
        ("armed", |app| app.receive.dji.armed = Some(true)),
    ];
    for (what, comes) in cases {
        let craft = Craft { source: Source::Analog, channel: "R5".into(), ..Craft::default() };
        let (mut app, _lock) = w.receives(w.fresh(Air::Nothing), craft, "analog", "data/analog/service.lock");
        let _ = fs::remove_file(&ready);
        room::covered(&mut app.room, Command::new("/bin/sh").args(["-c", &script]).spawn().unwrap());
        while !ready.exists() {
            std::thread::sleep(Duration::from_millis(2));
        }
        for _ in 0..3 {
            app.room_step();
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(room::is_covered(&mut app.room), "{what}: it does not wait for the view");
        comes(&mut app);
        app.room_step();
        room::has_ended(&mut app.room);
    }
}
