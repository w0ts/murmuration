use super::*;

const BODY: &str = "# version\nbatch start\n\ndefaults nosave\n\nset small_angle = 180\n\nsave";

fn fc(version: &str) -> Identity {
    Identity {
        uid: "ab12".into(),
        variant: "BTFL".into(),
        version: version.into(),
        api: (1, 46),
        board: "KAKUTEF7".into(),
    }
}

fn about(craft: &str) -> About {
    About::of(craft, &fc("4.5.1"), "2026-12-30 00:21".into())
}

#[test]
fn a_file_says_whose_it_is_and_is_read_again() {
    let text = file(&about("Kestrel"), BODY);
    for line in [
        "# Craft: Kestrel",
        "# Board: KAKUTEF7",
        "# Version: 4.5.1",
        "# Date: 2026-12-30 00:21",
    ] {
        assert!(text.lines().any(|l| l == line), "{line}");
    }
    // Configurator sends each line that is no comment
    let commands: Vec<_> = text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    assert_eq!(
        commands,
        [
            "batch start",
            "defaults nosave",
            "set small_angle = 180",
            "save"
        ]
    );
    let back = read(&text).unwrap();
    assert_eq!((back.about, back.diff.as_str()), (about("Kestrel"), BODY));
}

#[test]
fn a_file_that_was_cut_or_changed_is_refused() {
    let text = file(&about("Kestrel"), BODY);
    for cut in 0..text.len() {
        assert!(read(&text[..cut]).is_err(), "{cut}");
    }
    assert!(read(&text.replace("180", "18"))
        .unwrap_err()
        .contains("damaged"));
    assert!(read(&text.replace("Kestrel", "Merlin"))
        .unwrap_err()
        .contains("damaged"));
    let odd = file(
        &about("Kestrel"),
        &BODY.replace("set small_angle = 180", "motor 0 2000"),
    );
    assert_eq!(
        read(&odd).unwrap_err(),
        "Backup has an unknown command: motor"
    );
}

#[test]
fn names_are_good_for_every_card() {
    assert_eq!(
        about("Kestrel 5").file_name(),
        "Kestrel_5_KAKUTEF7_4.5.1_2026-12-30_00-21"
    );
    assert_eq!(
        about("").file_name(),
        "Drone_KAKUTEF7_4.5.1_2026-12-30_00-21"
    );
    for name in ["../../x", "a/b:c*?", "\n# x", ".hidden", "\u{e9}t\u{e9}"] {
        let name = about(name).file_name();
        assert!(
            !name.contains(['/', ':', '\n', '*']) && !name.starts_with('.'),
            "{name}"
        );
    }
}

#[test]
fn only_the_same_board_and_main_version() {
    let refuses = |version: &str| about("x").refuses(&fc(version));
    assert_eq!((refuses("4.5.1"), refuses("4.5.3")), (None, None));
    assert_eq!(
        refuses("4.4.1").unwrap(),
        "For Betaflight 4.5, connected: 4.4.1"
    );
    assert!(refuses("2025.12.5").is_some());
    let other = Identity {
        board: "F405".into(),
        ..fc("4.5.1")
    };
    assert_eq!(
        about("x").refuses(&other).unwrap(),
        "For board KAKUTEF7, connected: F405"
    );
}

/// Whoever wrote the file: what it says about itself goes to the page and into the log.
#[test]
fn a_head_has_only_plain_letters_and_an_end() {
    let long = "x".repeat(400);
    let head = |v: &str| {
        format!("{HEAD}\n# Craft: {v}\n# Board: {v}\n# Version: {v}\n# Date: {v}\n# Device: {v}\n")
    };
    for odd in [
        long.as_str(),
        "a\u{1b}[2Jb",
        "\u{202e}abc",
        "\u{e9}t\u{e9}",
        "a\tb\u{7f}",
    ] {
        let About {
            craft,
            board,
            version,
            date,
            uid,
        } = About::read(&head(odd)).unwrap();
        for (text, most) in [
            (craft, 16),
            (board, 32),
            (version, 16),
            (date, 16),
            (uid, 24),
        ] {
            let is_plain = text.chars().all(|c| c == ' ' || c.is_ascii_graphic());
            assert!(is_plain && text.len() <= most, "{text:?}");
        }
    }
    // a flight controller with a longer name than a file keeps still gets its own back
    let long = Identity {
        board: "B".repeat(60),
        ..fc("4.5.1")
    };
    let text = file(&About::of("Kestrel", &long, String::new()), BODY);
    assert_eq!(read(&text).unwrap().about.refuses(&long), None);
}
