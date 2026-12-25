use super::*;
use uuid::Uuid;

const SHADER: &str = "fn main() {} // main main main main main main main main";
const BUFFER: [u8; 5] = [1, 2, 3, 4, 5];
const LEFT_OUT: Uuid = Uuid::from_u128(0x776);

/// A folder deleted when the test ends.
struct TestFolder(PathBuf);

impl TestFolder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("calyx-archive-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        Self(dunce::canonicalize(path).unwrap())
    }

    /// Writes `bytes` to the file every test opens and opens it.
    fn open(&self, bytes: &[u8]) -> Result<ArchiveSource, BoxedError> {
        let path = self.0.join("game.cxassets");
        std::fs::write(&path, bytes).unwrap();
        ArchiveSource::open(&path)
    }

    /// The error opening `bytes` gives, which must name the file.
    fn open_error(&self, bytes: &[u8]) -> String {
        let error = self.open(bytes).err().expect("it does not open");
        let error = error.to_string();
        assert!(error.contains("game.cxassets"), "{error}");
        error
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A `.cxassets` file with a shader of the engine's and a buffer and an empty
/// file of the project's, which says that it left an asset out.
fn small_archive(folder: &TestFolder) -> Vec<u8> {
    let mut writer = ArchiveWriter::new().unwrap();
    let mut add = |root, path: &str, bytes: &[u8]| {
        writer
            .add(root, path.into(), None, &[bytes.to_vec()])
            .unwrap();
    };
    add(ArchiveRoot::Engine, "engine/Main.wgsl", SHADER.as_bytes());
    add(ArchiveRoot::Project, "models/a.bin", &BUFFER);
    add(ArchiveRoot::Project, "empty.bin", &[]);
    let path = folder.0.join("written.cxassets");
    let left_out = vec![(LEFT_OUT, "engine/dragon".into())];
    writer.finish(&path, left_out).unwrap();
    std::fs::read(path).unwrap()
}

/// A `.cxassets` file with `index`, whatever it says, and `contents`.
fn archive_with_index(index: &[u8], contents: &[u8]) -> Vec<u8> {
    let mut compressor = Compressor::new(1).unwrap();
    let index = compressor.compress(index).unwrap();
    let size = (index.len() as u64).to_le_bytes();
    [&MAGIC[..], &FORMAT.to_le_bytes(), &size, &index, contents].concat()
}

fn index_entry(path: &str) -> IndexEntry {
    IndexEntry {
        root: ArchiveRoot::Project,
        path: path.into(),
        meta: None,
        packed_size: 0,
        size: 0,
    }
}

/// The packed index of `files`, as text.
fn index_of(files: Vec<IndexEntry>) -> Vec<u8> {
    let left_out = Vec::new();
    serde_json::to_vec(&Index { files, left_out }).unwrap()
}

#[test]
fn files_are_found_and_read_by_their_paths() {
    let folder = TestFolder::new();
    let archive = folder.open(&small_archive(&folder)).unwrap();
    let project = archive.root(ArchiveRoot::Project);
    let engine = archive.root(ArchiveRoot::Engine);

    let shader = engine.join("engine/Main.wgsl");
    assert_eq!(archive.read(&shader).unwrap(), SHADER.as_bytes());
    let buffer = project.join("models/a.bin");
    assert_eq!(archive.read(&buffer).unwrap(), BUFFER);
    assert!(archive.read(&project.join("empty.bin")).unwrap().is_empty());
    assert_eq!(archive.paths(&engine).unwrap().len(), 1);
    assert_eq!(archive.paths(&project).unwrap().len(), 2);

    let indirect = project.join("textures/../models/./a.bin");
    assert_eq!(archive.resolve(&indirect), Some(buffer));
    assert_eq!(archive.read(&indirect).unwrap(), BUFFER);
    let other_case = engine.join("engine/main.WGSL");
    let found = cfg!(windows).then_some(shader);
    assert_eq!(archive.resolve(&other_case), found);

    let missing = project.join("models/b.bin");
    assert_eq!(archive.resolve(&missing), None);
    let error = archive.read(&missing).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert_eq!(archive.left_out(), [(LEFT_OUT, "engine/dragon".into())]);
}

#[test]
fn a_file_of_another_kind_or_format_does_not_open() {
    let folder = TestFolder::new();
    let error = folder.open_error(b"{ \"name\": \"some other file, long enough\" }");
    assert!(error.contains("not a .cxassets file"), "{error}");
    let error = folder.open_error(b"");
    assert!(error.contains("too short"), "{error}");

    let mut newer = small_archive(&folder);
    newer[8] = FORMAT as u8 + 1;
    let error = folder.open_error(&newer);
    assert!(error.contains(&format!("format {}", FORMAT + 1)), "{error}");

    let missing = ArchiveSource::open(&folder.0.join("missing.cxassets"));
    let error = missing.err().unwrap().to_string();
    assert!(error.contains("missing.cxassets"), "{error}");
}

#[test]
fn a_file_cut_short_anywhere_or_with_bytes_added_does_not_open() {
    let folder = TestFolder::new();
    let whole = small_archive(&folder);
    for length in 0..whole.len() {
        folder.open_error(&whole[..length]);
    }
    folder.open_error(&[&whole[..], &[0]].concat());
}

#[test]
fn a_changed_byte_never_gives_other_content() {
    let folder = TestFolder::new();
    let whole = small_archive(&folder);
    let intact = folder.open(&whole).unwrap();
    let paths: Vec<PathBuf> = intact.files.iter().map(|file| file.path.clone()).collect();
    let contents: Vec<_> = paths
        .iter()
        .map(|path| intact.read(path).unwrap())
        .collect();
    let mut undetected = 0;
    for position in 0..whole.len() {
        for change in [0x01, 0x10, 0x80, 0xff] {
            let mut damaged = whole.clone();
            damaged[position] ^= change;
            let archive = match folder.open(&damaged) {
                Ok(archive) => archive,
                Err(error) => {
                    assert!(error.to_string().contains("game.cxassets"), "{error}");
                    continue;
                }
            };
            let mut errors = 0;
            for (path, content) in paths.iter().zip(&contents) {
                match archive.read(path) {
                    Ok(read) => assert_eq!(read, *content, "byte {position}"),
                    Err(error) => {
                        assert!(error.to_string().contains("game.cxassets"), "{error}");
                        errors += 1;
                    }
                }
            }
            undetected += usize::from(errors == 0);
        }
    }
    // zstd ignores a few bits, such as one in each frame's header.
    assert!(undetected < 10, "{undetected} changes went undetected");
}

#[test]
fn sizes_and_paths_the_file_cannot_hold_do_not_open() {
    let folder = TestFolder::new();
    let mut huge_index = small_archive(&folder);
    huge_index[12..20].copy_from_slice(&u64::MAX.to_le_bytes());
    folder.open_error(&huge_index);
    let zeros = vec![0; MAX_INDEX_SIZE as usize + 1];
    let error = folder.open_error(&archive_with_index(&zeros, &[]));
    assert!(error.contains("longer than it should be"), "{error}");

    let open_error = |entries| folder.open_error(&archive_with_index(&index_of(entries), &[]));
    let huge = |path| IndexEntry {
        packed_size: u64::MAX,
        ..index_entry(path)
    };
    open_error(vec![huge("a")]);
    open_error(vec![huge("a"), huge("b")]);
    open_error(vec![index_entry("a"), index_entry("a")]);
    for outside in ["../a", "a/../../../b", "", "."] {
        open_error(vec![index_entry(outside)]);
    }
}

#[test]
fn content_of_another_size_than_the_index_says_does_not_read() {
    let folder = TestFolder::new();
    let packed = Compressor::new(1).unwrap().compress(&BUFFER).unwrap();
    for size in [0, 4, 6, u64::MAX] {
        let index = index_of(vec![IndexEntry {
            packed_size: packed.len() as u64,
            size,
            ..index_entry("a.bin")
        }]);
        let archive = archive_with_index(&index, &packed);
        let archive = folder.open(&archive).unwrap();
        let path = archive.root(ArchiveRoot::Project).join("a.bin");
        let error = archive.read(&path).unwrap_err().to_string();
        assert!(error.contains("game.cxassets"), "{error}");
    }
}

#[test]
fn the_form_that_packs_smallest_is_stored() {
    let folder = TestFolder::new();
    let mixed: Vec<u8> = (0..100u8).map(|byte| byte.wrapping_mul(97)).collect();
    let even = vec![7; 200];
    let mut writer = ArchiveWriter::new().unwrap();
    for (path, forms) in [
        ("first", [even.clone(), mixed.clone()]),
        ("last", [mixed, even.clone()]),
    ] {
        let root = ArchiveRoot::Project;
        writer.add(root, path.into(), None, &forms).unwrap();
    }
    let path = folder.0.join("game.cxassets");
    writer.finish(&path, Vec::new()).unwrap();

    let archive = ArchiveSource::open(&path).unwrap();
    let root = archive.root(ArchiveRoot::Project);
    for path in ["first", "last"] {
        assert_eq!(archive.read(&root.join(path)).unwrap(), even);
    }
}
