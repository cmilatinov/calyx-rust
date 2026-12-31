//! `doctor` with a small catalog and a web server on this PC.

use std::io::{BufRead, BufReader, Cursor, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use calyx_gen::catalog::Catalog;
use calyx_gen::doctor::doctor;
use calyx_gen::hash;
use zip::write::SimpleFileOptions;

const MODEL: &[u8] = b"the weights of a model";

fn tools_folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("doctor {name}"));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// A zip holding `sd-cli.exe`.
fn tool_zip() -> Vec<u8> {
    zip_of(&[("sd-cli.exe", "a program")])
}

fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, contents) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(contents.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Serves `/model` and `/tool` with these contents, and returns the address.
fn serve(model: &'static [u8], tool: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let request = lines.next().unwrap().unwrap();
            while lines.next().is_some_and(|line| !line.unwrap().is_empty()) {}
            let body = if request.contains("/model") {
                model
            } else {
                &tool
            };
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            stream.write_all(body).unwrap();
        }
    });
    address
}

fn catalog(address: &str) -> Catalog {
    let zip = tool_zip();
    Catalog::parse(&format!(
        r#"
        [[tool]]
        name = "painter"
        version = "v1.2"
        license = "MIT"
        unpack = "tools/painter"
        unpacked_bytes = 9
        [[tool.file]]
        path = "downloads/painter.zip"
        bytes = {}
        sha256 = "{}"
        url = "{address}/tool"

        [[tool]]
        name = "weights"
        version = "Q4"
        license = "Apache-2.0"
        [[tool.file]]
        path = "models/weights.gguf"
        bytes = {}
        sha256 = "{}"
        url = "{address}/model"
        "#,
        zip.len(),
        hash::of_bytes(&zip),
        MODEL.len(),
        hash::of_bytes(MODEL),
    ))
    .unwrap()
}

/// Runs `doctor`, answering `answer`, and returns its result and what it said.
fn run(catalog: &Catalog, root: &Path, answer: &str) -> (Result<(), String>, String) {
    run_for(catalog, root, false, answer)
}

/// The same, and installs what only some assets need too if `all`.
fn run_for(
    catalog: &Catalog,
    root: &Path,
    all: bool,
    answer: &str,
) -> (Result<(), String>, String) {
    let mut out = Vec::new();
    let result = doctor(catalog, root, all, &mut answer.as_bytes(), &mut out);
    (result, String::from_utf8(out).unwrap())
}

fn files_in(folder: &Path) -> usize {
    std::fs::read_dir(folder).unwrap().count()
}

#[test]
fn nothing_is_downloaded_without_a_yes() {
    let root = tools_folder("no approval");
    // Nobody listens here, so a download would fail with another error.
    let catalog = catalog("http://127.0.0.1:9");
    for answer in ["", "\n", "no\n", "y\n"] {
        let (result, said) = run(&catalog, &root, answer);
        assert!(result.unwrap_err().contains("nothing was downloaded"));
        for text in ["painter (v1.2)", "MIT", "weights (Q4)", "Apache-2.0"] {
            assert!(said.contains(text), "{text} is not in:\n{said}");
        }
        assert_eq!(said.matches("NOT INSTALLED").count(), 2, "{said}");
    }
    assert_eq!(files_in(&root), 0);
}

#[test]
fn what_runs_on_colab_is_listed_and_not_downloaded() {
    let root = tools_folder("colab");
    let catalog = Catalog::parse(
        "tool = []\n[[colab]]\nname = \"sculptor\"\nversion = \"4B\"\nlicense = \"MIT\"\n\
         [[colab.file]]\npath = \"models/big\"\nbytes = 9\nsha256 = \"\"\n\
         url = \"http://127.0.0.1:9\"\n",
    )
    .unwrap();
    let (result, said) = run(&catalog, &root, "");
    result.unwrap();
    assert!(said.contains("sculptor (4B)"), "{said}");
    assert!(said.contains("runs on Google Colab"), "{said}");
    assert_eq!(files_in(&root), 0);
}

#[test]
fn approved_downloads_are_installed_once() {
    let root = tools_folder("approved");
    let catalog = catalog(&serve(MODEL, tool_zip()));
    assert!(catalog.installed(&root, "painter").is_err());
    let (result, said) = run(&catalog, &root, "yes\n");
    result.unwrap();
    assert!(said.contains("Everything is installed"), "{said}");
    assert_eq!(
        std::fs::read(root.join("models/weights.gguf")).unwrap(),
        MODEL
    );
    assert_eq!(
        std::fs::read(root.join("tools/painter/sd-cli.exe")).unwrap(),
        b"a program"
    );
    assert!(catalog.installed(&root, "painter").is_ok());

    // The second run finds everything and asks nothing.
    let (result, said) = run(&catalog, &root, "");
    result.unwrap();
    assert_eq!(said.matches("state:      installed").count(), 2, "{said}");
}

#[test]
fn what_few_need_is_installed_only_with_everything() {
    let root = tools_folder("few need it");
    let address = serve(MODEL, tool_zip());
    let mut catalog = catalog(&address);
    catalog.tools[1].only_for = Some("some props".to_string());
    let (result, said) = run(&catalog, &root, "yes\n");
    result.unwrap();
    assert!(said.contains("needed for: only some props"), "{said}");
    assert!(!said.contains(&format!("{address}/model")), "{said}");
    assert!(said.contains("Everything is installed but weights"));
    let err = catalog.installed(&root, "weights").err().unwrap();
    assert!(err.contains("`calyx_gen doctor --all`"), "{err}");

    let (result, said) = run_for(&catalog, &root, true, "yes\n");
    result.unwrap();
    assert!(said.contains("Everything is installed."), "{said}");
    assert!(catalog.installed(&root, "weights").is_ok());

    // Once it is there, it needs no word.
    let (result, said) = run(&catalog, &root, "");
    result.unwrap();
    assert!(said.contains("Everything is installed."), "{said}");
}

#[test]
fn a_download_with_another_hash_is_refused() {
    let root = tools_folder("changed");
    let catalog = catalog(&serve(b"the weights of a MODEL", tool_zip()));
    let (result, _) = run(&catalog, &root, "yes\n");
    let err = result.unwrap_err();
    assert!(err.contains("refused") && err.contains("/model"), "{err}");
    assert_eq!(files_in(&root.join("models")), 0);
}

#[test]
fn a_damaged_file_is_replaced_and_an_intact_one_is_kept() {
    let root = tools_folder("damaged");
    let address = serve(MODEL, tool_zip());
    let catalog = catalog(&address);
    run(&catalog, &root, "yes\n").0.unwrap();
    // The same length, so only the hash tells.
    std::fs::write(root.join("models/weights.gguf"), b"THE weights of a model").unwrap();
    std::fs::remove_file(root.join("tools/painter/sd-cli.exe")).unwrap();
    let (result, said) = run(&catalog, &root, "yes\n");
    result.unwrap();
    assert!(said.contains("DAMAGED"), "{said}");
    assert!(said.contains("NOT UNPACKED"), "{said}");
    assert!(!said.contains(&format!("{address}/tool")), "{said}");
    assert_eq!(
        std::fs::read(root.join("models/weights.gguf")).unwrap(),
        MODEL
    );
    assert!(root.join("tools/painter/sd-cli.exe").is_file());
}

#[test]
fn a_tool_may_replace_files_with_those_of_another_download() {
    let root = tools_folder("replaced");
    let zip = zip_of(&[("fast.dll", "the good one"), ("b.dll", "another b")]);
    let (bytes, sha256) = (zip.len(), hash::of_bytes(&zip));
    let address = serve(MODEL, zip.clone());
    let own = zip_of(&[("fast.dll", "slow"), ("b.dll", "b")]);
    std::fs::create_dir_all(root.join("downloads")).unwrap();
    std::fs::write(root.join("downloads/own.zip"), &own).unwrap();
    let shared = format!(
        "[[tool.file]]\npath = \"downloads/shared.zip\"\nbytes = {bytes}\n\
         sha256 = \"{sha256}\"\nurl = \"{address}/tool\"\n"
    );
    let tool = |name: &str| {
        format!(
            "[[tool]]\nname = \"{name}\"\nversion = \"1\"\nlicense = \"MIT\"\n\
             unpack = \"tools/{name}\"\n"
        )
    };
    let catalog = Catalog::parse(&format!(
        "{}{shared}{}[[tool.file]]\npath = \"downloads/own.zip\"\nbytes = {}\n\
         sha256 = \"{}\"\nurl = \"\"\n{shared}unpack_only = [\"fast.dll\"]\n",
        tool("whole"),
        tool("mixed"),
        own.len(),
        hash::of_bytes(&own),
    ))
    .unwrap();
    let (result, said) = run(&catalog, &root, "yes\n");
    result.unwrap();
    assert_eq!(said.matches("Downloading").count(), 1, "{said}");
    let mixed = root.join("tools/mixed");
    assert_eq!(
        std::fs::read(mixed.join("fast.dll")).unwrap(),
        b"the good one"
    );
    assert_eq!(std::fs::read(mixed.join("b.dll")).unwrap(), b"b");
    assert!(catalog.installed(&root, "mixed").is_ok());
}

#[test]
fn the_built_in_catalog_has_the_programs_of_this_system() {
    let tools = Catalog::built_in().tools;
    let urls: Vec<_> = tools.iter().flat_map(|tool| &tool.files).collect();
    let named = |word: &str| urls.iter().any(|file| file.url.contains(word));
    assert_eq!(named("cuda"), cfg!(windows));
    assert_eq!(named("linux"), !cfg!(windows));
    // The models are the same everywhere.
    assert!(named("flux-2-klein-4b") && named("moss-soundeffect-2.0.gguf"));
}

#[test]
fn the_built_in_catalog_pins_every_file() {
    let catalog = Catalog::built_in();
    for tool in catalog.tools.into_iter().chain(catalog.on_colab) {
        assert!(!tool.license.is_empty() && !tool.files.is_empty());
        for file in tool.files {
            assert!(file.url.starts_with("https://"), "{}", file.url);
            assert_eq!(file.sha256.len(), 64, "{}", file.path);
        }
    }
}

/// Source code in a folder, beside a file that nobody needs.
fn source_zip() -> Vec<u8> {
    zip_of(&[("src/deep/main.c", "a program"), ("notes.txt", "")])
}

/// A tool that comes as source code, which `script` builds.
fn source_catalog(address: &str, script: &str) -> Catalog {
    let zip = source_zip();
    Catalog::parse(&format!(
        r#"
        [[tool]]
        name = "mover"
        version = "v1"
        license = "MIT"
        unpack = "tools/mover"
        [[tool.file]]
        path = "downloads/mover.zip"
        bytes = {}
        sha256 = "{}"
        url = "{address}/tool"
        unpack_only = ["src/"]
        [tool.build]
        makes = "bin/mover.exe"
        script = "{script}"
        "#,
        zip.len(),
        hash::of_bytes(&zip),
    ))
    .unwrap()
}

#[test]
fn a_tool_that_comes_as_source_code_is_built_once() {
    let root = tools_folder("source code");
    let address = serve(MODEL, source_zip());
    let program = root.join("tools/mover/bin/mover.exe");
    let log = root.join("tools/mover/log.txt");
    let script = if cfg!(windows) {
        r"@mkdir bin 2>nul\r\n@copy src\\deep\\main.c bin\\mover.exe\r\n@echo x>>log.txt"
    } else {
        r"mkdir -p bin\ncp src/deep/main.c bin/mover.exe\necho x >> log.txt"
    };
    let catalog = source_catalog(&address, script);
    let (result, said) = run(&catalog, &root, "yes\n");
    result.unwrap();
    assert!(said.contains("Building mover"), "{said}");
    assert!(program.is_file());
    assert!(!root.join("tools/mover/notes.txt").exists());
    assert!(catalog.installed(&root, "mover").is_ok());
    run(&catalog, &root, "").0.unwrap();
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), 1);

    // A new script builds again, and a program is never left from the old one.
    let script = if cfg!(windows) {
        "@echo no compiler & exit /b 1"
    } else {
        "echo no compiler; exit 1"
    };
    let broken = source_catalog(&address, script);
    let failed = run(&broken, &root, "").0.unwrap_err();
    assert!(failed.contains("no compiler"), "{failed}");
    assert!(!program.exists());
    assert!(broken.installed(&root, "mover").is_err());
}
