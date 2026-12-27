//! The vibe: style sheets, and what they decide for props and textures.

#[path = "support/painted.rs"]
mod painted;

use std::path::PathBuf;

use calyx_gen::concept::{concept, Studio};
use calyx_gen::correct::correct;
use calyx_gen::texture::texture;
use calyx_gen::vibe::Vibe;
use image::{Rgb, RgbImage};
use painted::{record, Game};

const VIBE: &str = include_str!("support/vibe.toml");

fn grey(_: u32, _: u32) -> [u8; 3] {
    [128; 3]
}

fn with(text: &str) -> String {
    format!("{VIBE}{text}")
}

/// `concept` without a reference of its own.
fn concepts(
    studio: &Studio,
    assets: &[PathBuf],
    out: &mut dyn std::io::Write,
) -> Result<(), String> {
    concept(studio, assets, None, out)
}

fn sheets(game: &Game, vibe: &str) -> Vec<calyx_gen::image::ImageRequest> {
    let file = game.asset("vibe.toml", vibe);
    game.run(concepts, &[file], &grey).unwrap()
}

#[test]
fn a_vibe_gives_four_sheets_with_the_same_props() {
    let game = Game::new("sheets");
    let requests = sheets(&game, VIBE);
    assert_eq!(requests.len(), 4);
    for (request, look) in requests
        .iter()
        .zip(["photo", "hand-painted", "clay", "ink"])
    {
        for words in [
            "a crate, a barrel, a chair, a lantern, a mug",
            look,
            "chunky",
            "worn",
        ] {
            assert!(request.prompt.contains(words), "{}", request.prompt);
        }
        // An image model draws what a prompt names, also what to avoid.
        assert!(!request.prompt.contains("monsters"));
    }
    let folder = game.output("vibe");
    assert!((1..=4).all(|n| folder.join(format!("sheet-{n}.png")).is_file()));
    assert_eq!(record(&folder)["images"][3]["file"], "sheet-4.png");
}

#[test]
fn the_chosen_sheet_and_its_words_go_into_every_concept() {
    let game = Game::new("chosen");
    let radio = [game.asset("radio.toml", "description = \"radio\"")];
    let make = |game: &Game| game.run(concepts, &radio, &grey);
    sheets(&game, VIBE);
    assert!(make(&game)
        .unwrap_err()
        .contains("no style sheet is chosen"));

    game.asset("vibe.toml", &with("sheet = 2"));
    let request = make(&game).unwrap().remove(0);
    let sheet = game.output("vibe/sheet-2-swatches.png");
    let reference = request.reference.unwrap();
    assert_eq!(reference.sha256, calyx_gen::hash::of_file(&sheet).unwrap());
    for words in [
        "A single radio, ",
        "in the same art style as the reference image, hand-painted, chunky shapes",
        "in the colors #8fa3ad #b0603a #e8eef0",
    ] {
        assert!(request.prompt.contains(words), "{}", request.prompt);
    }

    // The sheet no longer shows what the vibe says. What no image shows may
    // change.
    let other =
        |from: &str, to: &str| game.asset("vibe.toml", &with("sheet = 2").replace(from, to));
    other("chunky", "thin");
    assert!(make(&game)
        .unwrap_err()
        .contains("not what vibe.toml describes"));
    other("slow piano", "drums");
    make(&game).unwrap();
}

/// A person with blue hair, a red body and green arms.
fn person(x: u32, y: u32) -> [u8; 3] {
    match (x, y) {
        (470..570, 60..190) => [20, 20, 200],
        (420..620, 190..980) => [200, 20, 20],
        (60..960, 200..260) => [20, 200, 20],
        _ => [220; 3],
    }
}

#[test]
fn a_person_gets_a_body_and_a_head_but_no_style() {
    let game = Game::new("person");
    sheets(&game, VIBE);
    game.asset("vibe.toml", &with("sheet = 1"));
    let sailor = game.asset("sailor.toml", "description = \"sailor\"\nperson = true");
    let requests = game.run(concepts, &[sailor], &person).unwrap();
    let [whole, body, head] = &requests[..] else {
        panic!("{requests:?}");
    };
    assert!(whole.prompt.contains("one real sailor"));
    assert!(!whole.prompt.contains("chunky"), "{}", whole.prompt);
    assert!(whole.reference.is_none());

    let folder = game.output("sailor");
    let hash = |file: &str| calyx_gen::hash::of_file(&folder.join(file)).unwrap();
    let seen = |request: &calyx_gen::image::ImageRequest| {
        request.reference.as_ref().unwrap().sha256.clone()
    };
    // The body is the same photo with another head. The portrait sees the head alone.
    assert_eq!(seen(body), hash("concept-1.png"));
    assert_ne!(seen(head), seen(body));
    assert_eq!((head.width, head.height), (1024, 1024));
    let portrait = image::open(folder.join("concept-1-head.png")).unwrap();
    assert_eq!((portrait.width(), portrait.height()), (800, 800));

    let photos = &record(&folder)["images"][0]["photos"];
    assert_eq!(photos[0]["file"], "concept-1-body.png");
    assert_eq!(photos[1]["file"], "concept-1-head.png");
}

#[test]
fn the_reference_shows_every_prop_but_none_whole() {
    let game = Game::new("swatches");
    let file = game.asset("vibe.toml", VIBE);
    // Each prop has a color of its own, on white.
    let paint = |x: u32, y: u32| {
        let (prop, x) = (x / 204, x % 204);
        let inside = (50..150).contains(&x) && (200..300).contains(&y);
        if inside && prop < 5 {
            [40 * prop as u8, 0, 0]
        } else {
            [255; 3]
        }
    };
    game.run(concepts, &[file], &paint).unwrap();
    let swatches = game.output("vibe/sheet-1-swatches.png");
    let swatches = image::open(swatches).unwrap().to_rgb8();
    for row in 0..5 {
        let mut reds: Vec<u8> = (0..5)
            .map(|column| swatches[(column * 128 + 64, row * 128 + 64)][0])
            .collect();
        reds.sort();
        assert_eq!(reds, [0, 40, 80, 120, 160], "row {row}");
    }
}

#[test]
fn a_mistake_in_the_vibe_is_refused() {
    let game = Game::new("mistakes");
    for (from, to, message) in [
        ("feeling", "mood", "unknown field `mood`"),
        ("music = \"slow piano\"", "", "missing field `music`"),
        ("#8fa3ad", "grey", "no color like"),
        ("wear = 0.5", "wear = 5", "from 0 to 1"),
        ("[0.4, 0.8]", "[0.8, 0.4]", "rising"),
        ("= 512", "= 0", "texture_density"),
        ("\"a mug\"", "", "length 5"),
        ("wear = 0.5", "wear = 0.5\nsheet = 5", "from 1 to 4"),
    ] {
        let file = game.asset("vibe.toml", &VIBE.replace(from, to));
        let err = game.run(concepts, &[file], &grey).unwrap_err();
        assert!(err.contains(message), "{message} is not in: {err}");
    }
}

#[test]
fn a_texture_follows_the_vibe_and_repeats() {
    let game = Game::new("texture");
    sheets(&game, VIBE);
    game.asset("vibe.toml", &with("sheet = 1"));
    std::fs::create_dir_all(game.sources().join("walls")).unwrap();
    let file = game.asset(
        "walls/rust.toml",
        "description = \"rust\"\nmaterial = \"ice\"",
    );
    let requests = game.run(texture, &[file], &|_, _| [200, 60, 20]).unwrap();
    assert!(requests[0].prompt.ends_with(", photo, worn"));
    assert!(requests[0].reference.is_none());

    let folder = game.output("walls/rust");
    let open = |name: &str| image::open(folder.join(name)).unwrap().to_rgb8();
    // Ice has a roughness of 0.2, and it comes nearer to 0.4.
    let rough = f32::from(open("orm.png")[(9, 9)][1]) / 255.0;
    assert!((rough - 0.34).abs() < 0.01, "{rough}");
    assert!(open("color.png")[(9, 9)][0] < 195);
    let record = record(&folder);
    assert_eq!(record["meters"], 2.0);
    assert!(record["correction"]["color_moved"].as_f64().unwrap() > 0.01);

    let json = |name: &str| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(folder.join(name)).unwrap()).unwrap()
    };
    let color = json("color.meta");
    assert_eq!(color["main"]["name"], "calyx_gen/walls/rust/color");
    for map in ["color.meta", "normal.meta", "orm.meta", "height.meta"] {
        assert_eq!(json(map)["main"]["repeat"], true, "{map}");
    }
    let material = json("rust.cxmat");
    let texture = &material["variables"][0]["value"]["Texture2D"]["Asset"];
    assert_eq!(*texture, color["main"]["id"]);
}

fn vibe(wear: f32) -> Vibe {
    toml::from_str(&VIBE.replace("wear = 0.5", &format!("wear = {wear:?}"))).unwrap()
}

/// `image` corrected, with a roughness of 0.5.
fn corrected(image: &RgbImage, wear: f32) -> RgbImage {
    let mut color = image.clone();
    let mut orm = RgbImage::from_pixel(image.width(), image.height(), Rgb([255, 128, 0]));
    correct(&vibe(wear), &mut color, &mut orm, |_, _| true);
    assert_eq!(orm[(0, 0)][1], 128, "it is in the range");
    color
}

fn apart(a: Rgb<u8>, b: Rgb<u8>) -> f32 {
    let square = |channel: usize| (f32::from(a[channel]) - f32::from(b[channel])).powi(2);
    (0..3).map(square).sum::<f32>().sqrt()
}

#[test]
fn colors_move_to_the_palette_and_stay_apart() {
    // Green grass, red paint, brown wood, dark rubber and snow.
    let colors = [
        [60, 160, 50],
        [200, 30, 30],
        [120, 80, 45],
        [30, 30, 32],
        [245, 245, 250],
    ];
    let image = RgbImage::from_fn(500, 100, |x, _| Rgb(colors[(x / 100) as usize]));
    let result = corrected(&image, 0.5);
    let at = |image: &RgbImage, index: u32| image[(index * 100 + 50, 50)];
    // The green is in no palette color, and gets weaker.
    let green = at(&result, 0);
    assert!(green[1] - green[0] < 80, "{green:?}");
    for a in 0..5 {
        for b in 0..a {
            let before = apart(at(&image, a), at(&image, b));
            let after = apart(at(&result, a), at(&result, b));
            assert!(after > 0.5 * before, "{a} and {b}: {before} became {after}");
        }
    }
    // A color of the palette stays.
    let steel = RgbImage::from_pixel(64, 64, Rgb([0x8f, 0xa3, 0xad]));
    assert!(apart(corrected(&steel, 0.5)[(9, 9)], steel[(9, 9)]) < 3.0);
}

#[test]
fn the_edge_around_a_part_moves_with_it() {
    let mut color = RgbImage::from_pixel(256, 256, Rgb([60, 160, 220]));
    let mut orm = color.clone();
    correct(&vibe(0.5), &mut color, &mut orm, |x, _| x < 128);
    assert_ne!(color[(20, 128)], Rgb([60, 160, 220]));
    for (inside, outside) in color[(127, 128)].0.iter().zip(color[(129, 128)].0) {
        assert!(inside.abs_diff(outside) <= 2, "{inside} {outside}");
    }
}

#[test]
fn wear_changes_the_contrast_of_fine_detail_within_limits() {
    let image = RgbImage::from_fn(256, 256, |x, y| {
        Rgb([if (x / 2 + y / 2) % 2 == 0 { 120 } else { 150 }; 3])
    });
    let contrast = |image: &RgbImage| f32::from(image[(2, 0)][1].abs_diff(image[(0, 0)][1]));
    let (new, old) = (corrected(&image, 0.0), corrected(&image, 1.0));
    assert!(contrast(&new) < 29.0 && contrast(&old) > 34.0);
    assert!(contrast(&new) > 20.0 && contrast(&old) < 45.0);
    // Both greys go to the steel of the palette and not to the rust.
    assert!(old.pixels().all(|pixel| pixel[2] >= pixel[0]));
}
