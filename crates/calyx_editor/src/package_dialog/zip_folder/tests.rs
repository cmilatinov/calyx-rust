use std::io::Read;

use zip::ZipArchive;

use super::*;

/// A folder holding a package in `game-release`, removed on drop.
struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("calyx-zip-{}", Uuid::new_v4()));
        let fixture = Self(root);
        fixture.write("game-release/Game.exe", "player");
        fixture.write("game-release/assets/scenes/main.cxscene", "scene");
        fixture
    }

    fn package(&self) -> PathBuf {
        self.0.join("game-release")
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn entries(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(&self.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The names in `zip`, sorted, with the text of each file.
fn contents(zip: &Path) -> Vec<(String, String)> {
    let mut archive = ZipArchive::new(File::open(zip).unwrap()).unwrap();
    let mut contents: Vec<_> = (0..archive.len())
        .map(|index| {
            let mut file = archive.by_index(index).unwrap();
            let mut text = String::new();
            file.read_to_string(&mut text).unwrap();
            (file.name().to_owned(), text)
        })
        .collect();
    contents.sort();
    contents
}

fn names(zip: &Path) -> Vec<String> {
    contents(zip).into_iter().map(|(name, _)| name).collect()
}

#[test]
fn the_zip_holds_the_folder_itself_beside_it() {
    let fixture = Fixture::new();
    fs::create_dir(fixture.package().join("assets/empty")).unwrap();

    let zip = zip_package(&fixture.package()).unwrap();

    assert_eq!(zip, fixture.0.join("game-release.zip"));
    let entry = |name: &str, text: &str| (name.to_owned(), text.to_owned());
    assert_eq!(
        contents(&zip),
        [
            entry("game-release/Game.exe", "player"),
            entry("game-release/assets/", ""),
            entry("game-release/assets/empty/", ""),
            entry("game-release/assets/scenes/", ""),
            entry("game-release/assets/scenes/main.cxscene", "scene"),
        ]
    );
    assert_eq!(fixture.entries(), ["game-release", "game-release.zip"]);
}

#[test]
fn only_the_logs_of_the_player_stay_out() {
    let fixture = Fixture::new();
    fixture.write("game-release/logs/player.log", "log");
    fixture.write("game-release/assets/logs/pine.cxprefab", "tree");

    let names = names(&zip_package(&fixture.package()).unwrap());

    assert!(!names.iter().any(|name| name.contains("player.log")));
    assert!(names.contains(&"game-release/assets/logs/pine.cxprefab".to_owned()));
}

#[test]
fn a_new_zip_replaces_the_previous_one() {
    let fixture = Fixture::new();
    fixture.write("game-release/old.txt", "old");
    zip_package(&fixture.package()).unwrap();
    fs::remove_file(fixture.package().join("old.txt")).unwrap();

    let zip = zip_package(&fixture.package()).unwrap();

    assert!(!names(&zip).contains(&"game-release/old.txt".to_owned()));
    assert_eq!(fixture.entries(), ["game-release", "game-release.zip"]);
}

#[test]
fn a_failure_while_writing_keeps_the_previous_zip() {
    let fixture = Fixture::new();
    fixture.write("game-release.zip", "previous");
    fs::remove_dir_all(fixture.package()).unwrap();

    let error = zip_package(&fixture.package()).unwrap_err();

    assert!(error.contains("game-release.zip"), "{error}");
    assert_eq!(fixture.entries(), ["game-release.zip"]);
    let kept = fs::read_to_string(fixture.0.join("game-release.zip")).unwrap();
    assert_eq!(kept, "previous");
}

#[test]
fn a_zip_that_cannot_be_replaced_leaves_no_partial_file() {
    let fixture = Fixture::new();
    fixture.write("game-release.zip/taken.txt", "a folder has the zip's name");

    zip_package(&fixture.package()).unwrap_err();

    assert_eq!(fixture.entries(), ["game-release", "game-release.zip"]);
}
