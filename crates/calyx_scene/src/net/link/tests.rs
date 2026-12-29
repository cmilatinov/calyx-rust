use super::*;

const FRAME: f32 = 0.05;

fn good() -> LinkState {
    LinkState {
        ping: 0.048,
        loss: 0.0,
        received: 6000.0,
        sent: 11_200.0,
        silent: 0.03,
        quality: None,
    }
}

/// The lines that `watch` writes in `seconds` of `state`, with their times.
fn lines(watch: &mut LinkWatch, seconds: f32, state: LinkState) -> Vec<(f32, String)> {
    let mut lines = Vec::new();
    for frame in 1..=(seconds / FRAME).round() as usize {
        if let Some(LinkLine { trouble, state }) = watch.update(FRAME, state) {
            let trouble = trouble.map_or("fine".into(), |trouble| trouble.to_string());
            lines.push((frame as f32 * FRAME, format!("{trouble}: {state}")));
        }
    }
    lines
}

#[test]
fn a_line_says_what_the_connection_is_like() {
    assert_eq!(
        good().to_string(),
        "ping 48 ms, loss 0 %, in 6.0 kB/s, out 11.2 kB/s, heard 0.03 s ago"
    );
    let over_steam = LinkState {
        quality: Some((0.99, 0.875)),
        ..good()
    };
    let line = over_steam.to_string();
    assert!(
        line.ends_with(", quality 99 % here and 88 % there"),
        "{line}"
    );
}

#[test]
fn a_good_connection_has_a_line_every_ten_seconds() {
    let lines = lines(&mut LinkWatch::default(), 35.0, good());
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines.iter().all(|(_, line)| line.starts_with("fine")));
    assert!((lines[1].0 - lines[0].0 - 10.0).abs() < 0.1);
}

#[test]
fn trouble_has_a_line_at_once_and_only_one() {
    let bad = [
        (
            "slow",
            LinkState {
                ping: 0.3,
                ..good()
            },
        ),
        (
            "losing packets",
            LinkState {
                loss: 0.07,
                ..good()
            },
        ),
        (
            "silent",
            LinkState {
                silent: 2.1,
                ..good()
            },
        ),
        // It doubled, and is still far from the limit.
        (
            "slow",
            LinkState {
                ping: 0.11,
                ..good()
            },
        ),
    ];
    for (trouble, state) in bad {
        let mut watch = LinkWatch::default();
        lines(&mut watch, 12.0, good());
        let told = lines(&mut watch, 8.0, state);
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].0 <= 2.0 * FRAME, "{told:?}");
        assert!(told[0].1.starts_with(trouble), "{told:?}");
        // Once it was well, it is news again.
        lines(&mut watch, 11.0, good());
        assert_eq!(lines(&mut watch, 5.0, state).len(), 1);
    }
}

#[test]
fn a_ping_that_doubles_in_the_same_house_is_no_news() {
    let mut watch = LinkWatch::default();
    let near = |ping| LinkState { ping, ..good() };
    lines(&mut watch, 11.0, near(0.002));
    assert_eq!(lines(&mut watch, 8.0, near(0.009)), []);
}

#[test]
fn lines_come_at_most_once_a_second() {
    let mut watch = LinkWatch::default();
    lines(&mut watch, 11.0, good());
    let mut times = Vec::new();
    for frame in 0..400 {
        // Another trouble every frame, and well again every tenth.
        let state = match frame % 10 {
            0..=2 => LinkState {
                ping: 0.4,
                ..good()
            },
            3..=5 => LinkState {
                loss: 0.5,
                ..good()
            },
            6..=8 => LinkState {
                silent: 9.0,
                ..good()
            },
            _ => good(),
        };
        if watch.update(FRAME, state).is_some() {
            times.push(frame as f32 * FRAME);
        }
    }
    assert!(times.len() > 10, "{times:?}");
    let apart = times.windows(2).map(|pair| pair[1] - pair[0]);
    assert!(apart.fold(f32::MAX, f32::min) > 0.99, "{times:?}");
}

#[test]
fn it_remembers_the_last_thirty_seconds() {
    let mut watch = LinkWatch::default();
    lines(&mut watch, 40.0, good());
    let gone = LinkState {
        silent: 5.0,
        ..good()
    };
    lines(&mut watch, 5.0, gone);
    let history = watch.history("Player 2");
    assert_eq!(history.len(), 30);
    assert!(history[0].starts_with("Player 2, 30 s before: ping 48 ms"));
    assert!(history[24].ends_with("heard 0.03 s ago"), "{history:?}");
    assert!(history[29].starts_with("Player 2, 1 s before: "));
    assert!(history[29].ends_with("heard 5.00 s ago"), "{history:?}");
}
