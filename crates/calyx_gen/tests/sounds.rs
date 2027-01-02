//! `sfx` and `music` with fake tools that make tones and noise.

use std::cell::{Cell, RefCell};
use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::time::Duration;

use calyx_gen::audio::{Clip, RATE};
use calyx_gen::catalog::Catalog;
use calyx_gen::gpu::{Gpu, GpuLock, GpuProbe};
use calyx_gen::image::{Part, ToolInfo};
use calyx_gen::music::music;
use calyx_gen::music_tool::{MusicRequest, MusicTool};
use calyx_gen::project::Project;
use calyx_gen::recording::Booth;
use calyx_gen::sfx::sfx;
use calyx_gen::sound_tool::{SoundRequest, SoundTool};
use calyx_gen::stage::Stages;
use calyx_gen::{colab_music, colab_sound};
use serde_json::Value;

fn info() -> ToolInfo {
    ToolInfo {
        model: "whistler".into(),
        license: "Apache-2.0".into(),
        arguments: Vec::new(),
        parts: vec![Part {
            name: "whistle".into(),
            version: "v1".into(),
            license: "MIT".into(),
            sha256: vec!["hash of v1".into()],
        }],
    }
}

/// Short tones on two channels, one each second, each louder than the last.
fn whistles(request: &SoundRequest) -> Clip {
    let samples: Vec<f32> = (0..(request.seconds * RATE as f32) as usize)
        .map(|at| match (at / RATE, at % RATE) {
            (second, within) if (RATE / 4..RATE / 2).contains(&within) => {
                0.05 * (second + 1) as f32 * (at as f32 * 440.0 * TAU / RATE as f32).sin()
            }
            _ => 0.0,
        })
        .collect();
    Clip::new(vec![samples.clone(), samples])
}

/// One long tone on two channels between two silences.
fn hum(request: &SoundRequest) -> Clip {
    let length = (request.seconds * RATE as f32) as usize;
    let samples: Vec<f32> = (0..length)
        .map(|at| match at {
            at if at < RATE / 2 || at >= length - RATE / 2 => 0.0,
            at => 0.2 * (at as f32 * 440.0 * TAU / RATE as f32).sin(),
        })
        .collect();
    Clip::new(vec![samples.clone(), samples])
}

struct Whistler {
    info: ToolInfo,
    sound: fn(&SoundRequest) -> Clip,
    made: RefCell<Vec<u64>>,
}

impl Whistler {
    fn new(sound: fn(&SoundRequest) -> Clip) -> Self {
        Self {
            info: info(),
            sound,
            made: RefCell::default(),
        }
    }
}

impl SoundTool for Whistler {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn needs_mib(&self) -> u64 {
        4000
    }

    fn longest_seconds(&self) -> f32 {
        30.0
    }

    fn generate(&self, request: &SoundRequest, output: &Path, _: &GpuLock) -> Result<(), String> {
        self.made.borrow_mut().push(request.seed);
        (self.sound)(request).write(output)
    }
}

/// Plans differently every time, and plays a chord from the plan.
struct Pianist {
    info: ToolInfo,
    plans: Cell<u32>,
    played: Cell<u32>,
}

impl Pianist {
    fn new() -> Self {
        Self {
            info: info(),
            plans: Cell::new(0),
            played: Cell::new(0),
        }
    }
}

impl MusicTool for Pianist {
    fn info(&self) -> &ToolInfo {
        &self.info
    }

    fn needs_mib(&self) -> u64 {
        4000
    }

    fn plan(&self, request: &MusicRequest, output: &Path, _: &GpuLock) -> Result<(), String> {
        self.plans.set(self.plans.get() + 1);
        let hertz = 200 + 30 * self.plans.get();
        std::fs::write(output, format!("{} {hertz}", request.seconds)).unwrap();
        Ok(())
    }

    fn play(&self, plan: &Path, output: &Path, _: &GpuLock) -> Result<(), String> {
        self.played.set(self.played.get() + 1);
        let plan = std::fs::read_to_string(plan).unwrap();
        let (seconds, hertz) = plan.split_once(' ').unwrap();
        let (seconds, hertz): (f32, f32) = (seconds.parse().unwrap(), hertz.parse().unwrap());
        let side = |hertz: f32| {
            (0..(seconds * RATE as f32) as usize)
                .map(|at| 0.9 * (at as f32 * hertz * TAU / RATE as f32).sin())
                .collect()
        };
        Clip::new(vec![side(hertz), side(hertz * 1.5)]).write(output)
    }
}

struct Free;

impl GpuProbe for Free {
    fn free_mib(&self) -> Result<u64, String> {
        Ok(8000)
    }

    fn total_mib(&self) -> Result<u64, String> {
        Ok(8192)
    }

    fn programs(&self) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
}

/// A project and a tools folder of its own for each test.
struct Setup {
    root: PathBuf,
}

impl Setup {
    fn new(name: &str) -> Self {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("sounds {name}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("game/asset_sources/station")).unwrap();
        std::fs::write(root.join("game/project.toml"), "").unwrap();
        Self { root }
    }

    fn asset(&self, name: &str, text: &str) -> PathBuf {
        let path = self.root.join("game/asset_sources").join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    fn output(&self, name: &str) -> PathBuf {
        self.root.join("game/assets/calyx_gen").join(name)
    }

    fn record(&self, name: &str) -> Value {
        let text = std::fs::read(self.output(name).join("record.json")).unwrap();
        serde_json::from_slice(&text).unwrap()
    }

    fn with<Tool: ?Sized>(
        &self,
        tool: &Tool,
        run: impl FnOnce(&Booth<Tool>, &mut Vec<u8>) -> Result<(), String>,
    ) -> Result<String, String> {
        let mut out = Vec::new();
        let booth = Booth {
            project: &Project::open(&self.root.join("game"))?,
            tool: Ok(tool),
            gpu: &Gpu {
                probe: Box::new(Free),
                lock_file: self.root.join("gpu.lock"),
                poll: Duration::from_millis(1),
            },
            stages: &Stages::new(&self.root.join("tools")),
        };
        run(&booth, &mut out)?;
        Ok(String::from_utf8(out).unwrap())
    }

    fn sfx(&self, tool: &Whistler, asset: &Path) -> Result<String, String> {
        let colab = colab_sound::info(&Catalog::built_in()).unwrap();
        self.with::<dyn SoundTool>(tool, |booth, out| sfx(booth, &colab, &[asset.into()], out))
    }

    fn music(&self, tool: &Pianist, asset: &Path) -> Result<String, String> {
        let colab = colab_music::info(&Catalog::built_in()).unwrap();
        self.with::<dyn MusicTool>(tool, |booth, out| {
            music(booth, &colab, &[asset.into()], out)
        })
    }
}

#[test]
fn a_repeated_sound_gets_even_mono_variations() {
    let setup = Setup::new("variations");
    let tool = Whistler::new(whistles);
    let text = "description = \"a <short> whistle.\"\nseconds = 8\nseed = 3\n";
    let asset = setup.asset("station/whistle.toml", &format!("{text}variations = 4"));
    setup.sfx(&tool, &asset).unwrap();

    let folder = setup.output("station/whistle");
    for number in 1..=4 {
        let clip = Clip::read(&folder.join(format!("sound-{number}.wav"))).unwrap();
        assert_eq!(clip.channels().len(), 1);
        assert!((clip.seconds() - 0.25).abs() < 0.03, "{}", clip.seconds());
        assert!((clip.loudest_moment() + 20.0).abs() < 0.1);
        assert!(clip.peak() < 0.9);
    }
    let record = setup.record("station/whistle");
    assert_eq!(record["asset"], "station/whistle");
    assert_eq!(record["license"], "Apache-2.0");
    assert_eq!(record["parts"][0]["version"], "v1");
    assert_eq!(record["request"]["prompt"], "a <short> whistle");
    assert_eq!(record["request"]["seed"], 3);
    assert_eq!(record["sounds"][3]["file"], "sound-4.wav");

    // Fewer are cut from what is stored, and the others go away.
    let asset = setup.asset("station/whistle.toml", &format!("{text}variations = 2"));
    setup.sfx(&tool, &asset).unwrap();
    assert_eq!(tool.made.take(), [3]);
    assert!(folder.join("sound-2.wav").is_file());
    assert!(!folder.join("sound-3.wav").exists());

    let asset = setup.asset("station/whistle.toml", &format!("{text}variations = 9"));
    let err = setup.sfx(&tool, &asset).unwrap_err();
    assert!(err.contains("has 8 separate sounds instead of 9"), "{err}");
}

#[test]
fn a_sound_with_high_peaks_stays_below_full_volume() {
    let setup = Setup::new("peaks");
    // Clicks are much louder at their peaks than over 0.4 s.
    let tool = Whistler::new(|_| {
        let mut clicks = vec![0.0; 4 * RATE];
        for (second, gain) in [(1, 0.2), (2, 0.4)] {
            for at in 0..80 {
                clicks[second * RATE + at] = gain * (at as f32 * 0.3).sin();
            }
        }
        Clip::new(vec![clicks])
    });
    let asset = setup.asset(
        "click.toml",
        "description = \"click\"\nseconds = 4\nvariations = 2",
    );
    let said = setup.sfx(&tool, &asset).unwrap();
    assert!(said.contains("dB quieter than other sounds"), "{said}");
    let clip = |number| Clip::read(&setup.output("click").join(format!("sound-{number}.wav")));
    let (one, two) = (clip(1).unwrap(), clip(2).unwrap());
    assert!((one.peak().max(two.peak()) - 0.891).abs() < 0.002);
    assert!((one.loudest_moment() - two.loudest_moment()).abs() < 0.05);
}

#[test]
fn ambience_becomes_a_loop() {
    let setup = Setup::new("ambience");
    let tool = Whistler::new(hum);
    let asset = setup.asset(
        "hum.toml",
        "description = \"hum\"\nseconds = 8\nloop = true\nseed = 5",
    );
    setup.sfx(&tool, &asset).unwrap();
    let clip = Clip::read(&setup.output("hum/sound-1.wav")).unwrap();
    assert!((6.8..=9.2).contains(&clip.seconds()), "{}", clip.seconds());
    let seam = &setup.record("hum")["sounds"][0]["seam"];
    assert!(seam["step"].as_f64().unwrap() <= 1.01, "{seam}");
    assert!(
        seam["level_change_db"].as_f64().unwrap().abs() < 0.1,
        "{seam}"
    );
}

#[test]
fn an_unusable_sound_is_refused() {
    let setup = Setup::new("unusable");
    let asset = |text: &str| setup.asset("a.toml", &format!("description = \"a\"\n{text}"));
    let silent = Whistler::new(|_| Clip::new(vec![vec![0.0; RATE]]));
    let err = setup.sfx(&silent, &asset("seconds = 1")).unwrap_err();
    assert!(err.contains("a: the generated sound is silent"), "{err}");
    let loud = Whistler::new(|request| {
        let mut clip = hum(request);
        clip.amplify(100.0);
        clip
    });
    let err = setup.sfx(&loud, &asset("seconds = 2")).unwrap_err();
    assert!(err.contains("distorted"), "{err}");
    let long = Whistler::new(hum);
    for bad in [
        "seconds = 0.1",
        "seconds = 31",
        "seconds = 25\nloop = true",
        "seconds = 2\nloop = true",
    ] {
        let err = setup.sfx(&long, &asset(bad)).unwrap_err();
        assert!(
            err.contains("30 for a sound, and from 3 to 22 for a loop"),
            "{err}"
        );
    }
    let err = setup.sfx(&long, &asset("seconds = 9\nloop = true\nvariations = 2"));
    assert!(err.unwrap_err().contains("a loop has no variations"));
    assert!(long.made.take().is_empty());
}

#[test]
fn the_same_asset_file_gives_the_same_music_again() {
    let setup = Setup::new("music");
    let tool = Pianist::new();
    let text = "description = \"calm piano\"\nseconds = 12\nbpm = 70\nkey = \"D minor\"";
    let asset = setup.asset("theme.toml", text);
    setup.music(&tool, &asset).unwrap();
    let file = setup.output("theme/music.wav");
    let first = std::fs::read(&file).unwrap();
    let clip = Clip::read(&file).unwrap();
    assert_eq!(clip.channels().len(), 2);
    assert!((10.2..=13.8).contains(&clip.seconds()));
    assert!((clip.loudness() + 20.0).abs() < 0.1);
    let record = setup.record("theme");
    assert_eq!(record["request"]["key"], "D minor");
    assert!(record["sounds"][0]["seam"]["step"].as_f64().unwrap() <= 1.01);

    // The tool would plan something else now, so the stored plan is used, also
    // when the music itself is gone.
    std::fs::remove_file(&file).unwrap();
    setup.music(&tool, &asset).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), first);
    assert_eq!((tool.plans.get(), tool.played.get()), (1, 1));
    std::fs::remove_dir_all(setup.root.join("tools/stages/music")).unwrap();
    setup.music(&tool, &asset).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), first);
    assert_eq!((tool.plans.get(), tool.played.get()), (1, 2));

    let asset = setup.asset("theme.toml", &format!("{text}\nseed = 2"));
    setup.music(&tool, &asset).unwrap();
    assert_ne!(std::fs::read(&file).unwrap(), first);
}

#[test]
fn the_page_plays_and_names_every_sound() {
    let setup = Setup::new("page");
    let whistler = Whistler::new(whistles);
    let text = "description = \"a <short> whistle\"\nseconds = 4\nseed = 3\nvariations = 2";
    let whistle = setup.asset("station/a whistle.toml", text);
    let theme = setup.asset("theme.toml", "description = \"piano\"\nseconds = 10");
    setup.sfx(&whistler, &whistle).unwrap();
    // Assets that are no sounds have a record too.
    std::fs::create_dir_all(setup.output("crate")).unwrap();
    std::fs::write(setup.output("crate/record.json"), "{\"asset\": \"crate\"}").unwrap();
    let said = setup.music(&Pianist::new(), &theme).unwrap();
    assert!(said.contains("listen.html"), "{said}");

    let page = std::fs::read_to_string(setup.output("listen.html")).unwrap();
    for text in [
        "<b>station/a whistle/sound-1.wav</b>",
        "src=\"station/a%20whistle/sound-1.wav\"",
        "src=\"station/a%20whistle/sound-2.wav\"",
        "a &lt;short&gt; whistle (seed 3)",
        "<audio controls loop src=\"theme/music.wav\"",
        "src=\"data:audio/wav;base64,UklGR",
    ] {
        assert!(page.contains(text), "{text} is not in the page");
    }
    assert!(!page.contains("crate"));

    // A deleted sound leaves the others on the page.
    std::fs::remove_file(setup.output("theme/music.wav")).unwrap();
    setup.sfx(&whistler, &whistle).unwrap();
    let page = std::fs::read_to_string(setup.output("listen.html")).unwrap();
    assert!(page.contains("sound-2.wav") && !page.contains("music.wav"));
}
