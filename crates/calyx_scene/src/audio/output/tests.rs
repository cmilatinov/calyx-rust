use super::*;

/// What a game chooses on a PC where each device opens but `unplugged`.
struct Game {
    choice: DeviceChoice,
    audio: AudioManager,
}

impl Game {
    fn new() -> Self {
        let choice = DeviceChoice {
            open: |device| match device.as_deref() {
                Some("unplugged") => Mixer::open(DeviceKind::System(device)),
                _ => Mixer::open(DeviceKind::Silent),
            },
            list: || Some(devices(&["speakers", "headset"])),
            ..DeviceChoice::new()
        };
        Self {
            choice,
            audio: AudioManager::default(),
        }
    }

    /// Goes on for `seconds` and until no thread works. Returns how many devices opened.
    fn go_on(&mut self, seconds: f32) -> usize {
        let mut opened = self.follow(false, seconds);
        while self.choice.opening.is_some() || self.choice.listing.is_some() {
            std::thread::sleep(Duration::from_millis(1));
            opened += self.follow(false, 0.0);
        }
        opened
    }

    fn follow(&mut self, was_lost: bool, seconds: f32) -> usize {
        let mixer = self.choice.follow(&mut self.audio, was_lost, seconds);
        usize::from(mixer.is_some())
    }

    fn choose(&mut self, device: &str) -> usize {
        self.audio.device = Some(device.into());
        self.go_on(0.0)
    }

    fn playing(&self) -> Option<&str> {
        self.choice.playing.as_deref()
    }
}

fn devices(ids: &[&str]) -> Vec<AudioDevice> {
    let device = |id: &&str| AudioDevice {
        id: (*id).into(),
        name: "Sound".into(),
    };
    ids.iter().map(device).collect()
}

#[test]
fn it_misses_only_a_chosen_device_that_is_not_there() {
    let mut choice = DeviceChoice::new();
    choice.check(&[]);
    assert_eq!(choice.wait, 0.0, "the default device is always there");
    choice.playing = Some("headset".into());
    choice.check(&devices(&["speakers", "headset"]));
    assert_eq!(choice.playing.as_deref(), Some("headset"));
    choice.check(&devices(&["speakers"]));
    assert_eq!(choice.playing, None);
    assert_eq!(choice.wait, LOOK_TIME);
}

#[test]
fn the_default_device_plays_while_the_chosen_one_does_not_open() {
    let mut game = Game::new();
    assert_eq!(game.choose("headset"), 1);
    assert_eq!(game.playing(), Some("headset"));
    assert_eq!(game.choose("unplugged"), 1);
    assert_eq!(game.playing(), None);
    // It tries again, and what plays goes on.
    assert_eq!(game.go_on(LOOK_TIME), 0);
    assert_eq!(game.playing(), None);
    assert_eq!(game.choose("headset"), 1);
    assert_eq!(game.playing(), Some("headset"));
}

#[test]
fn a_device_opens_once_although_the_last_one_is_lost_meanwhile() {
    let mut game = Game::new();
    game.choose("speakers");
    game.audio.device = Some("headset".into());
    let opened = game.follow(false, 0.0) + game.follow(true, 0.0) + game.go_on(0.0);
    assert_eq!(opened, 1);
    assert_eq!(game.playing(), Some("headset"));
    assert_eq!(game.go_on(LOOK_TIME), 0);
    assert_eq!(game.playing(), Some("headset"));
}

#[test]
fn a_lost_device_opens_again_after_a_while() {
    let mut game = Game::new();
    game.choose("headset");
    assert_eq!(game.follow(true, 0.0), 0);
    assert_eq!(game.playing(), None);
    assert_eq!(game.go_on(LOOK_TIME / 2.0), 0);
    assert_eq!(game.go_on(LOOK_TIME / 2.0), 1);
    assert_eq!(game.playing(), Some("headset"));
}

#[test]
fn the_default_device_opens_again_after_it_went_silent() {
    let mut game = Game::new();
    let mut opened = 0;
    let mut hear = |was_heard: bool, seconds: f32| {
        for _ in 0..(seconds / 0.05) as usize {
            game.choice.revive(was_heard, 0.05);
            opened += game.go_on(0.05);
        }
        opened
    };
    assert_eq!(hear(true, 10.0), 0);
    assert_eq!(hear(false, STALL_TIME / 2.0), 0);
    assert_eq!(hear(true, 1.0), 0);
    assert_eq!(hear(false, STALL_TIME * 1.5), 1);
    assert_eq!(hear(true, 10.0), 1);
    // It goes on trying while there is no device.
    assert!(hear(false, 3.0 * LOOK_TIME) > 2);
}

#[test]
fn a_device_that_opens_slowly_gets_time_to_play() {
    let mut game = Game::new();
    game.choice.open = |_| {
        std::thread::sleep(Duration::from_millis(50));
        Mixer::open(DeviceKind::Silent)
    };
    game.audio.device = Some("headset".into());
    assert_eq!(game.follow(false, 0.0), 0);
    for _ in 0..100 {
        game.choice.revive(false, 0.1);
    }
    assert_eq!(game.go_on(0.0), 1);
    game.choice.revive(false, 0.1);
    assert!(game.choice.opening.is_none());
    assert_eq!(game.playing(), Some("headset"));
}

#[test]
fn a_long_frame_is_no_silence() {
    let mut game = Game::new();
    game.choice.revive(false, 20.0);
    assert_eq!(game.go_on(0.0), 0);
}
