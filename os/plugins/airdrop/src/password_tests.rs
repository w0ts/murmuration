//! The right password counts as a login for the change that it came with: on the ground, beside a receiver and with
//! a drone. Nothing that a page says of itself does.

use super::*;

const PRESS: &str = "ok\n25\n0\n1\nRestart\n";
const RECEIVER: &str = "data/tinkerglass/run/fpvos/radio";

/// What Home was asked, or why it was not.
fn told(b: &Bench, ask: impl FnOnce() -> Got) -> Result<String, String> {
    let socket = b.all.path("data/tinkerglass/run/home/web.sock");
    let _ = fs::remove_file(&socket);
    let asked = home(&b.all, "{\"rows\":[]}");
    let got = ask();
    if got.status() != "200" {
        // nobody else comes to that door
        let nobody = UnixStream::connect(&socket).unwrap();
        nobody.shutdown(std::net::Shutdown::Write).unwrap();
        assert_eq!(asked.join().unwrap(), "");
        return Err(got.body());
    }
    let asked = asked.join().unwrap();
    // nothing of it is shown to Home
    assert!(!asked.contains("made up"), "{asked}");
    let with_reason = got.body().contains("\"beside\":true");
    assert_eq!(
        with_reason,
        asked.starts_with("beside") || asked.starts_with("read")
    );
    Ok(asked.trim_end_matches(PRESS).replace('\n', " "))
}

fn linked(b: &Bench, linked: i32, armed: i32, lost: i32) {
    let text = format!("boot=this-start\npid=5\nlinked={linked}\narmed={armed}\nlost={lost}\naloft={lost}\nat=100000\n");
    b.all
        .write("data/tinkerglass/run/radio/dji", text.as_bytes());
}

#[test]
fn it_counts_as_a_login_for_that_change() {
    let b = trusting("password", |c| c.look = Duration::from_millis(100));
    let key = token(&b);
    let over_the_cable = |words: &str| {
        let head = format!("X-Goggles: {key}\r\nContent-Length: {}\r\n", words.len());
        over_cable_with(&b, ASK, BY_ADB, &head, words)
    };
    let cases: [(&dyn Fn(), &str, &str); 5] = [
        (&|| (), "change", ""),
        (
            &|| b.all.write(RECEIVER, b"this-start\n"),
            "beside",
            "beside ",
        ),
        (
            &|| fs::remove_file(b.all.path(RECEIVER)).unwrap(),
            "change",
            "",
        ),
        (&|| linked(&b, 1, 1, 0), "read", "beside "),
        (&|| linked(&b, 0, 0, 1), "read", "beside "),
    ];
    for (comes, none, beside) in cases {
        comes();
        std::thread::sleep(Duration::from_millis(400));
        let guest = |words: &str| told(&b, || as_guest(&b, &key, &format!("{words}{PRESS}")));
        let without = Ok(format!("{none} guest "));
        assert_eq!(guest("\n"), without);
        assert_eq!(guest("made up:1\n"), Ok(format!("{beside}proven guest ")));
        assert_eq!(
            guest("made up:1\nkept\n"),
            Ok(format!("{beside}kept guest "))
        );
        assert_eq!(guest("made up:2\n"), Err("Wrong password".into()));
        assert_eq!(guest("\n"), without, "it counted once");
        // a login in the browser, and the cable: without it, and with it
        for known in [&|words: &str| b.post(&key, words) as Got, &over_the_cable]
            as [&dyn Fn(&str) -> Got; 2]
        {
            let ask = |words: &str| told(&b, || known(&format!("{words}{PRESS}")));
            assert_eq!(ask("\n"), Ok(format!("{beside}sure ")));
            assert_eq!(ask("made up:1\n"), Ok(format!("{beside}proven ")));
            assert_eq!(ask("made up:2\n"), Err("Wrong password".into()));
            assert_eq!(ask("made up:1\n"), Ok(format!("{beside}proven ")));
        }
    }
}

/// How sure we are of somebody is ours to say, whatever stands in the request.
#[test]
fn a_page_says_nothing_of_itself() {
    let b = trusting("says", |_| {});
    let key = token(&b);
    for words in [
        "proven\n",
        "sure\n",
        "beside proven\n",
        "kept\nproven\n",
        "kept\n",
    ] {
        let asked = told(&b, || as_guest(&b, &key, &format!("\n{words}page\n25\n0"))).unwrap();
        assert!(asked.starts_with("change guest "), "{words:?}: {asked}");
    }
    for words in [
        "\nkept\nguest\npage\n25\n0",
        "made up:1\nkept\nguest\npage\n25\n0",
        "\nkept\nphoto\n1\n",
    ] {
        assert_eq!(as_guest(&b, &key, words).status(), "400", "{words:?}");
    }
    // the buttons of the goggles' screen stay closed, with the password, too
    for words in [
        "made up:1\nkeys\n7\n1\nok",
        "made up:1\nkept\nkeys\n7\n1\nok",
    ] {
        assert_eq!(
            as_guest(&b, &key, words).body(),
            "Remote control: Password needed"
        );
    }
    // another site's page has not our token, and may not send it
    let words = format!("made up:1\n{PRESS}");
    assert_eq!(as_guest(&b, "1", &words).body(), "Page expired. Reload");
    let head = format!("X-Goggles: {key}\r\nOrigin: http://other.example\r\nContent-Length: 0\r\n");
    assert_eq!(b.as_guest(ASK, &head).status(), "403");
}

/// A change, a viewer's end and a photo: one count for all three.
#[test]
fn guesses_wait_wherever_they_are_made() {
    let b = trusting("guesses", |_| {});
    let key = token(&b);
    let ask = |words: &str| as_guest(&b, &key, words).body();
    assert_eq!(ask(&format!("made up:2\n{PRESS}")), "Wrong password");
    assert_eq!(ask("made up:3\nend\n1"), "Wrong password");
    let photo = |password: &str| photo::begun(&b, &format!("X-Password: {password}\r\n"), &key);
    assert_eq!(photo("78"), "Wrong password", "before the photo is there");
    // the right one is not looked at now
    let wait = "Too many attempts. Wait ";
    assert!(ask(&format!("made up:1\n{PRESS}")).starts_with(wait));
    assert!(ask("made up:1\nend\n1").starts_with(wait));
    assert!(photo(photo::PASSWORD).starts_with(wait));
    // without one it is as before
    assert_eq!(ask("\nend\n1"), "Log in to change");
}
