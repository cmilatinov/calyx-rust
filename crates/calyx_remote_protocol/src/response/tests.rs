use serde::de::DeserializeOwned;
use serde_json::json;

use super::*;

/// `response` serializes to `expected`, the JSON the editor sent before the
/// responses were typed, and reads back unchanged.
fn round_trips<T>(response: T, expected: serde_json::Value)
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let value = serde_json::to_value(&response).unwrap();
    assert_eq!(value, expected);
    assert_eq!(serde_json::from_value::<T>(value).unwrap(), response);
}

fn transform() -> TransformData {
    TransformData {
        position: [1.0, 2.0, 3.0],
        rotation_quat: [0.0, 0.5, 0.0, 0.5],
        rotation_euler_deg: [0.0, 90.0, 0.0],
        scale: [1.0, 1.0, 2.0],
    }
}

fn transform_json() -> serde_json::Value {
    json!({
        "position": [1.0, 2.0, 3.0],
        "rotation_quat": [0.0, 0.5, 0.0, 0.5],
        "rotation_euler_deg": [0.0, 90.0, 0.0],
        "scale": [1.0, 1.0, 2.0],
    })
}

fn prefab() -> PrefabState {
    PrefabState {
        asset_path: "props/crate".into(),
        file: "C:/project/assets/props/crate.cxprefab".into(),
        dirty: true,
    }
}

fn prefab_json() -> serde_json::Value {
    json!({
        "asset_path": "props/crate",
        "file": "C:/project/assets/props/crate.cxprefab",
        "dirty": true,
    })
}

fn rect() -> PanelRect {
    PanelRect {
        min: [10.0, 20.0],
        max: [110.0, 70.0],
        size: [100.0, 50.0],
    }
}

fn rect_json() -> serde_json::Value {
    json!({ "min": [10.0, 20.0], "max": [110.0, 70.0], "size": [100.0, 50.0] })
}

#[test]
fn info_round_trips() {
    round_trips(
        InfoResponse {
            input_debug: InputDebug {
                game_focused: false,
                keys_down: vec!["W".into()],
                pointer_pos: Some([4.0, 8.0]),
                game_rect_known: true,
            },
            version: "0.1.0".into(),
            project_path: "C:/project".into(),
            assemblies_loaded: true,
            is_simulating: false,
            has_simulation_scene: true,
            frame_index: 42,
            scene_file: Some("C:/project/assets/arena.cxscene".into()),
            scene_name: None,
            object_count: 7,
            loaded_assets: 12,
            prefab: Some(prefab()),
            port: 5000,
        },
        json!({
            "input_debug": {
                "game_focused": false,
                "keys_down": ["W"],
                "pointer_pos": [4.0, 8.0],
                "game_rect_known": true,
            },
            "version": "0.1.0",
            "project_path": "C:/project",
            "assemblies_loaded": true,
            "is_simulating": false,
            "has_simulation_scene": true,
            "frame_index": 42,
            "scene_file": "C:/project/assets/arena.cxscene",
            "scene_name": null,
            "object_count": 7,
            "loaded_assets": 12,
            "prefab": prefab_json(),
            "port": 5000,
        }),
    );
}

#[test]
fn prefab_state_is_null_outside_prefab_mode() {
    round_trips(Some(prefab()), prefab_json());
    round_trips(None::<PrefabState>, serde_json::Value::Null);
}

#[test]
fn scene_responses_round_trip() {
    round_trips(
        LoadSceneResponse {
            scene_file: Some("arena.cxscene".into()),
            object_count: 3,
        },
        json!({ "scene_file": "arena.cxscene", "object_count": 3 }),
    );
    round_trips(
        SaveSceneResponse {
            scene_file: "arena.cxscene".into(),
        },
        json!({ "scene_file": "arena.cxscene" }),
    );
}

#[test]
fn prefab_update_round_trips() {
    round_trips(
        UpdatePrefabInstancesResponse {
            instances: 2,
            added: 1,
            removed: 0,
            unlinked: 3,
            kept_overrides: 4,
            dropped_components: 5,
        },
        json!({
            "instances": 2,
            "added": 1,
            "removed": 0,
            "unlinked": 3,
            "kept_overrides": 4,
            "dropped_components": 5,
        }),
    );
}

#[test]
fn asset_responses_round_trip() {
    for (outcome, name) in [
        (OpenAssetOutcome::Opened, "opened"),
        (OpenAssetOutcome::Selected, "selected"),
        (OpenAssetOutcome::Prompted, "prompted"),
    ] {
        round_trips(
            OpenAssetResponse {
                outcome,
                asset_id: "a".into(),
                selection: Some("a".into()),
                scene_file: None,
                scene_dirty: false,
                prefab: None,
            },
            json!({
                "outcome": name,
                "asset_id": "a",
                "selection": "a",
                "scene_file": null,
                "scene_dirty": false,
                "prefab": null,
            }),
        );
    }
    round_trips(
        SaveAssetResponse {
            asset_id: "a".into(),
        },
        json!({ "asset_id": "a" }),
    );
    round_trips(
        CreatePostProcessProfileResponse {
            id: "p".into(),
            path: "assets/look.cxpostfx".into(),
        },
        json!({ "id": "p", "path": "assets/look.cxpostfx" }),
    );
}

#[test]
fn object_responses_round_trip() {
    round_trips(
        ListObjectsResponse {
            objects: vec![ObjectSummary {
                id: "o".into(),
                name: "Tank".into(),
                parent: None,
                components: vec!["ComponentID".into()],
            }],
        },
        json!({ "objects": [{
            "id": "o",
            "name": "Tank",
            "parent": null,
            "components": ["ComponentID"],
        }] }),
    );
    round_trips(
        GetObjectResponse {
            id: "o".into(),
            name: "Tank".into(),
            parent: Some("r".into()),
            local_transform: transform(),
            world_transform: transform(),
            components: vec!["ComponentID".into(), "ComponentCamera".into()],
            disabled_components: vec!["ComponentCamera".into()],
            prefab_link: Some(PrefabLinkData {
                prefab: "p".into(),
                object: "q".into(),
            }),
        },
        json!({
            "id": "o",
            "name": "Tank",
            "parent": "r",
            "local_transform": transform_json(),
            "world_transform": transform_json(),
            "components": ["ComponentID", "ComponentCamera"],
            "disabled_components": ["ComponentCamera"],
            "prefab_link": { "prefab": "p", "object": "q" },
        }),
    );
    round_trips(
        ObjectPlacement {
            id: "o".into(),
            parent: Some("r".into()),
            local_transform: transform(),
            world_transform: transform(),
        },
        json!({
            "id": "o",
            "parent": "r",
            "local_transform": transform_json(),
            "world_transform": transform_json(),
        }),
    );
    round_trips(transform(), transform_json());
    round_trips(
        CreateObjectResponse { id: "o".into() },
        json!({ "id": "o" }),
    );
}

#[test]
fn component_responses_round_trip() {
    round_trips(
        ListComponentTypesResponse {
            component_types: vec![ComponentTypeEntry {
                uuid: "u".into(),
                name: "calyx_engine::component::ComponentID".into(),
            }],
        },
        json!({ "component_types": [{
            "uuid": "u",
            "name": "calyx_engine::component::ComponentID",
        }] }),
    );
    round_trips(
        ComponentEnabledResponse { enabled: false },
        json!({ "enabled": false }),
    );
}

#[test]
fn editor_view_responses_round_trip() {
    round_trips(
        SelectionResponse {
            selection_type: "GameObject".into(),
            objects: vec!["o".into()],
        },
        json!({ "type": "GameObject", "objects": ["o"] }),
    );
    round_trips(
        QueryPanelsResponse {
            pixels_per_point: 1.5,
            window_inner_rect: Some(rect()),
            panels: PanelRects {
                game: Some(rect()),
                viewport: None,
            },
            frame_index: 9,
        },
        json!({
            "pixels_per_point": 1.5,
            "window_inner_rect": rect_json(),
            "panels": { "Game": rect_json(), "Viewport": null },
            "frame_index": 9,
        }),
    );
    round_trips(
        PickResponse {
            object: Some("o".into()),
            name: Some("Tank".into()),
            pixel: [3, 4],
        },
        json!({ "object": "o", "name": "Tank", "pixel": [3, 4] }),
    );
    round_trips(
        SetSceneViewResponse {
            view: SceneView::Normals,
        },
        json!({ "view": "normals" }),
    );
    round_trips(
        ViewportCameraResponse {
            position: [0.0, 5.0, -10.0],
            forward: [0.0, 0.0, 1.0],
        },
        json!({ "position": [0.0, 5.0, -10.0], "forward": [0.0, 0.0, 1.0] }),
    );
    round_trips(
        ScreenshotResponse {
            path: "C:/shot.png".into(),
            width: 1920,
            height: 1080,
        },
        json!({ "path": "C:/shot.png", "width": 1920, "height": 1080 }),
    );
    round_trips(
        PackageResponse {
            path: "C:/game/dist/Game-release".into(),
        },
        json!({ "path": "C:/game/dist/Game-release" }),
    );
    round_trips(
        SetProfilerCaptureResponse { capturing: true },
        json!({ "capturing": true }),
    );
}

/// A response the editor sends inside the envelope reads back as its type.
#[test]
fn a_typed_response_reads_back_from_the_envelope() {
    let line = r#"{"id":3,"status":"ok","data":{"enabled":true}}"#;
    let envelope: crate::ResponseEnvelope = serde_json::from_str(line).unwrap();
    let crate::ResponsePayload::Ok { data } = envelope.payload else {
        panic!("expected ok");
    };
    assert_eq!(
        serde_json::from_value::<ComponentEnabledResponse>(data).unwrap(),
        ComponentEnabledResponse { enabled: true }
    );
}
