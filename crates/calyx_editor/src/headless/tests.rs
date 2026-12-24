use std::fs;
use std::io::Write;
use std::net::{TcpListener, TcpStream};

use calyx_engine::test_support::{test_render_context, TestAssets};
use calyx_remote_protocol::response::{GetObjectResponse, InfoResponse, ListObjectsResponse};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use uuid::Uuid;

use super::*;
use crate::app_state::tests::{answer, test_state};
use crate::asset_open::tests::AssetRoot;
use crate::scene_file::SceneAutosave;

const VIEW: (u32, u32) = (64, 48);

/// A headless editor and a client of its remote control.
pub(crate) struct Client {
    editor: HeadlessEditor,
    port: u16,
    /// Whether the editor ended.
    ended: bool,
}

impl Client {
    pub(crate) fn new(state: Box<EditorAppState>) -> Self {
        Self::of(HeadlessEditor::new(state, VIEW))
    }

    fn of(editor: HeadlessEditor) -> Self {
        let remote = editor.state.remote.as_ref().expect("remote control is on");
        Self {
            port: remote.runtime.server.bound_port(),
            editor,
            ended: false,
        }
    }

    fn turn(&mut self) {
        self.ended |= !self.editor.turn();
    }

    fn send(&mut self, mut request: Value) -> Value {
        request["id"] = 1.into();
        answer(self.port, &request, || self.turn())
    }

    /// The data of the answer to `request`, which must succeed.
    pub(crate) fn ok(&mut self, request: Value) -> Value {
        let response = self.send(request.clone());
        assert_eq!(response["status"], "ok", "{request} answered {response}");
        response["data"].clone()
    }

    fn read<T: DeserializeOwned>(&mut self, request: Value) -> T {
        serde_json::from_value(self.ok(request)).unwrap()
    }

    /// The message of the error that refuses `request`.
    fn refusal(&mut self, request: Value) -> String {
        let response = self.send(request.clone());
        assert_eq!(response["status"], "error", "{request} answered {response}");
        response["message"].as_str().unwrap().to_string()
    }

    pub(crate) fn info(&mut self) -> InfoResponse {
        self.read(json!({"cmd": "info"}))
    }

    fn names(&mut self) -> Vec<String> {
        let list: ListObjectsResponse = self.read(json!({"cmd": "list_objects"}));
        let mut names: Vec<_> = list.objects.into_iter().map(|object| object.name).collect();
        names.sort();
        names
    }

    fn create(&mut self, name: &str) {
        self.ok(json!({"cmd": "create_object", "name": name}));
    }
}

/// A headless editor on a project whose assets are [`AssetRoot`]'s.
struct Project {
    client: Client,
    root: AssetRoot,
    _engine_assets: TestAssets,
}

impl Project {
    /// The editor with `first.cxscene` open.
    fn new() -> Self {
        Self::with(AssetRoot::new())
    }

    fn with(root: AssetRoot) -> Self {
        let engine_assets = TestAssets::engine();
        let asset_roots = vec![engine_assets.engine_root().to_path_buf(), root.0.clone()];
        let mut client = Client::new(test_state(&root.0, asset_roots, true));
        client.ok(json!({"cmd": "load_scene", "path": root.file("first.cxscene")}));
        Self {
            client,
            root,
            _engine_assets: engine_assets,
        }
    }

    fn open_asset(&self, name: &str) -> Value {
        json!({"cmd": "open_asset", "path": self.root.file(name)})
    }
}

#[test]
fn edits_are_undo_steps_and_are_saved_with_the_scene() {
    let mut project = Project::new();
    let saved = project.root.file("saved.cxscene");
    let prefab = project.root.file("crate.cxprefab");
    let client = &mut project.client;

    client.create("Lamp");
    let transform = json!({
        "cmd": "set_transform", "object": "Lamp", "position": [1.0, 2.0, 3.0],
    });
    client.ok(transform);
    let lamp: GetObjectResponse = client.read(json!({"cmd": "get_object", "object": "Lamp"}));
    assert_eq!(lamp.world_transform.position, [1.0, 2.0, 3.0]);
    let light = json!({"object": "Lamp", "component": "ComponentPointLight"});
    let command = |name: &str| {
        let mut command = light.clone();
        command["cmd"] = name.into();
        command
    };
    client.ok(command("add_component"));
    let mut value = client.ok(command("get_component"));
    value["radius"] = json!(7.5);
    let mut set = command("set_component");
    set["value"] = value;
    client.ok(set);
    assert_eq!(client.ok(command("get_component"))["radius"], 7.5);
    client.ok(json!({"cmd": "instantiate_prefab", "path": prefab, "parent": "Lamp"}));
    client.ok(json!({"cmd": "select", "objects": ["First"]}));
    client.ok(json!({"cmd": "delete_object", "object": "First"}));
    assert_eq!(client.names(), ["Crate", "Lamp"]);

    client.ok(json!({"cmd": "save_scene", "path": saved}));
    client.ok(json!({"cmd": "load_scene", "path": project.root.file("second.cxscene")}));
    assert_eq!(client.names(), ["Other", "Second"]);
    client.ok(json!({"cmd": "load_scene", "path": saved}));
    assert_eq!(client.names(), ["Crate", "Lamp"]);
    assert_eq!(client.ok(command("get_component"))["radius"], 7.5);

    client.create("Added");
    client.ok(json!({"cmd": "delete_object", "object": "Lamp"}));
    assert_eq!(client.names(), ["Added"]);
    // The protocol has no undo.
    client.editor.state.session.undo_scene_edit();
    assert_eq!(client.names(), ["Added", "Crate", "Lamp"]);
    client.editor.state.session.undo_scene_edit();
    assert_eq!(client.names(), ["Crate", "Lamp"]);
    assert!(!client.editor.state.session.can_undo_scene_edit());
}

#[test]
fn a_prefab_is_edited_apart_from_the_scene() {
    let mut project = Project::new();
    let open = json!({"cmd": "open_prefab", "path": project.root.file("crate.cxprefab")});
    let client = &mut project.client;
    client.ok(open.clone());
    client.ok(json!({"cmd": "create_object", "name": "Lid", "parent": "Crate"}));
    client.ok(json!({"cmd": "save_prefab"}));
    client.ok(json!({"cmd": "close_prefab", "discard": false}));
    assert_eq!(client.names(), ["First"]);
    client.ok(open);
    assert_eq!(client.names(), ["Crate", "Lid"]);
}

#[test]
fn a_frame_runs_only_while_a_command_waits_for_one() {
    let mut project = Project::new();
    let client = &mut project.client;
    let start = client.info().frame_index;
    client.create("Lamp");
    client.ok(json!({"cmd": "select", "objects": ["Lamp"]}));
    for _ in 0..20 {
        client.turn();
    }
    assert_eq!(client.info().frame_index, start);

    client.ok(json!({"cmd": "delete_object", "object": "Lamp"}));
    assert_eq!(client.info().frame_index, start + 1);
    client.ok(json!({"cmd": "wait_frames", "frames": 5}));
    assert_eq!(client.info().frame_index, start + 6);
    let time = client.editor.state.session.game.resources.time.time();
    let expected = (start + 6) as f64 / 60.0;
    assert!((time - expected).abs() < 1e-9, "{time} is not {expected}");
}

#[test]
fn a_delete_happens_after_its_client_disconnects() {
    let mut project = Project::new();
    let client = &mut project.client;
    client.create("Lamp");
    let mut stream = TcpStream::connect(("127.0.0.1", client.port)).unwrap();
    let delete = json!({"id": 1, "cmd": "delete_object", "object": "Lamp"});
    writeln!(stream, "{delete}").unwrap();
    drop(stream);
    // Lets the command and the disconnect arrive in the same turn.
    std::thread::sleep(Duration::from_millis(200));
    for _ in 0..3 {
        client.turn();
    }
    assert_eq!(client.names(), ["First"]);
}

#[test]
fn a_finished_package_answers_while_no_frame_runs() {
    let mut project = Project::new();
    let client = &mut project.client;
    let start = client.info().frame_index;
    // The project has no `project.toml` on disk, so packaging it fails.
    let message = client.refusal(json!({"cmd": "package"}));
    assert!(message.contains("project.toml"), "{message}");
    assert_eq!(client.info().frame_index, start);
}

#[test]
fn a_scene_opens_over_unsaved_changes_only_with_an_answer() {
    let mut project = Project::new();
    let mut open = project.open_asset("second.cxscene");
    let client = &mut project.client;
    client.create("Lamp");

    let message = client.refusal(open.clone());
    assert!(message.contains("unsaved changes"), "{message}");
    assert!(message.contains("--unsaved"), "{message}");
    assert_eq!(client.names(), ["First", "Lamp"]);
    assert!(client.editor.state.session.scene_switch.pending().is_none());

    open["unsaved_scene"] = "save".into();
    client.ok(open);
    assert_eq!(client.names(), ["Other", "Second"]);
    client.ok(json!({"cmd": "load_scene", "path": project.root.file("first.cxscene")}));
    assert_eq!(client.names(), ["First", "Lamp"]);
}

#[test]
fn what_needs_the_desktop_or_a_person_is_refused() {
    let root = AssetRoot::new();
    fs::write(root.file("glow.wgsl"), "").unwrap();
    let mut project = Project::with(root);
    let shader = project.open_asset("glow.wgsl");
    let [first, other] = ["crate.cxprefab", "barrel.cxprefab"].map(|name| project.open_asset(name));
    let shot = project.root.file("shot.png");
    let client = &mut project.client;

    let message = client.refusal(shader);
    assert!(message.contains("default app"), "{message}");
    let message = client.refusal(json!({"cmd": "screenshot", "target": "window", "path": shot}));
    assert!(message.contains("windowed editor"), "{message}");

    client.ok(first);
    client.ok(json!({"cmd": "create_object", "name": "Lid", "parent": "Crate"}));
    let message = client.refusal(other.clone());
    assert!(message.contains("save or close it first"), "{message}");
    assert_eq!(client.names(), ["Crate", "Lid"]);
    client.ok(json!({"cmd": "close_prefab", "discard": true}));
    client.ok(other);
}

#[test]
fn recovery_files_are_left_alone() {
    let root = AssetRoot::new();
    let storage = SceneAutosave::new(&root.0);
    let recovery = |name: &str| storage.path_for_scene(&root.file(name));
    let (first, second) = (recovery("first.cxscene"), recovery("second.cxscene"));
    let folder = first.parent().unwrap().to_path_buf();
    // A windowed editor left this behind for the first scene.
    fs::create_dir_all(&folder).unwrap();
    fs::write(&first, "recovery").unwrap();
    let mut project = Project::with(root);
    let client = &mut project.client;
    assert_eq!(client.names(), ["First"]);

    // The windowed editor writes one after two seconds, before it leaves a
    // scene with unsaved changes and when it ends, and removes it on a save.
    client.create("Lamp");
    std::thread::sleep(Duration::from_millis(2100));
    client.ok(json!({"cmd": "wait_frames", "frames": 3}));
    client.ok(json!({"cmd": "load_scene", "path": project.root.file("second.cxscene")}));
    client.create("Lamp");
    client.ok(json!({"cmd": "load_scene", "path": project.root.file("first.cxscene")}));
    assert_eq!(client.names(), ["First"], "unsaved edits are dropped");
    client.create("Lamp");
    client.ok(json!({"cmd": "save_scene"}));
    client.create("Lamp");
    client.ok(json!({"cmd": "shutdown"}));
    drop(project);

    let kept = fs::read_to_string(&first);
    let written = second.exists();
    let _ = fs::remove_dir_all(&folder);
    assert_eq!(kept.unwrap(), "recovery");
    assert!(!written, "{}", second.display());
}

/// A project folder with a `project.toml`, removed on drop.
struct ProjectFolder(PathBuf);

impl ProjectFolder {
    fn new() -> Self {
        let folder = std::env::temp_dir().join(format!("calyx-headless-test-{}", Uuid::new_v4()));
        fs::create_dir_all(folder.join("assets")).unwrap();
        let manifest = "name = \"headless-test\"\ncreation_date = \"2026-01-01T00:00:00Z\"\n";
        fs::write(folder.join("project.toml"), manifest).unwrap();
        Self(folder)
    }

    fn discovery(&self) -> PathBuf {
        RemoteHost::HeadlessEditor.discovery_path(&self.0)
    }

    fn remote(&self, port: u16) -> Option<RemoteConfig> {
        Some(RemoteConfig {
            port,
            discovery_path: self.discovery(),
        })
    }

    /// Opens the folder on the GPU every test shares. A device of its own, opened
    /// while other tests draw, can hang the graphics driver.
    fn open(&self, remote: Option<RemoteConfig>) -> Result<HeadlessEditor, String> {
        HeadlessEditor::open(self.0.clone(), remote, test_render_context())
            .map_err(|error| error.to_string())
    }
}

impl Drop for ProjectFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_project_opens_beside_a_windowed_editor_until_a_client_shuts_it_down() {
    let folder = ProjectFolder::new();
    let windowed = RemoteHost::Editor.discovery_path(&folder.0);
    fs::create_dir_all(windowed.parent().unwrap()).unwrap();
    fs::write(&windowed, "windowed").unwrap();

    let editor = folder.open(folder.remote(0));
    let mut client = Client::of(editor.unwrap());
    let discovery = fs::read_to_string(folder.discovery()).unwrap();
    let discovery: Value = serde_json::from_str(&discovery).unwrap();
    assert_eq!(discovery["port"], client.port);
    client.ok(json!({"cmd": "ping"}));
    assert!(!client.ended);
    client.ok(json!({"cmd": "shutdown"}));
    assert!(client.ended);
    drop(client);

    assert!(!folder.discovery().exists());
    assert_eq!(fs::read_to_string(&windowed).unwrap(), "windowed");
}

#[test]
fn what_a_headless_editor_cannot_run_without_is_named() {
    let folder = ProjectFolder::new();
    let error = folder.open(None).err().unwrap();
    assert!(error.contains("CALYX_REMOTE_PORT"), "{error}");

    let taken = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = taken.local_addr().unwrap().port();
    let error = folder.open(folder.remote(port)).err().unwrap();
    assert!(error.contains("remote control did not start"), "{error}");
}
