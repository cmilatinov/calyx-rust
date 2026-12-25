use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{deserialize_remapped, IdRemap};
use crate::scene::GameObjectRef;

#[derive(Default, Serialize, Deserialize)]
struct Slot {
    target: GameObjectRef,
}

#[derive(Default, Serialize, Deserialize)]
struct Pair(f32, GameObjectRef);

#[derive(Default, Serialize, Deserialize)]
enum Choice {
    #[default]
    Empty,
    Newtype(GameObjectRef),
    Named {
        target: GameObjectRef,
    },
}

/// Holds references in every shape serde reaches.
#[derive(Default, Serialize, Deserialize)]
struct Shapes {
    direct: GameObjectRef,
    slot: Slot,
    pair: Pair,
    newtype: Choice,
    named: Choice,
    list: Vec<GameObjectRef>,
    optional: Option<GameObjectRef>,
    by_name: BTreeMap<String, GameObjectRef>,
    #[serde(skip)]
    skipped: GameObjectRef,
}

fn shapes(id: Uuid) -> Shapes {
    let r = GameObjectRef::new(id);
    Shapes {
        direct: r,
        slot: Slot { target: r },
        pair: Pair(1.0, r),
        newtype: Choice::Newtype(r),
        named: Choice::Named { target: r },
        list: vec![r, r],
        optional: Some(r),
        by_name: [("a".to_string(), r)].into_iter().collect(),
        skipped: r,
    }
}

/// Every id the shapes hold, in field order, the skipped one last.
fn ids(shapes: &Shapes) -> Vec<Uuid> {
    let variant = |choice: &Choice| match choice {
        Choice::Empty => Uuid::nil(),
        Choice::Newtype(target) | Choice::Named { target } => target.id(),
    };
    let mut ids = vec![
        shapes.direct.id(),
        shapes.slot.target.id(),
        shapes.pair.1.id(),
        variant(&shapes.newtype),
        variant(&shapes.named),
    ];
    ids.extend(shapes.list.iter().map(GameObjectRef::id));
    ids.extend(shapes.optional.map(|r| r.id()));
    ids.extend(shapes.by_name.values().map(GameObjectRef::id));
    ids.push(shapes.skipped.id());
    ids
}

#[test]
fn remaps_references_in_every_shape() {
    let (old, new) = (Uuid::new_v4(), Uuid::new_v4());
    let remap: IdRemap = [(old, new)].into_iter().collect();
    let value = serde_json::to_value(shapes(old)).unwrap();

    let remapped: Shapes = deserialize_remapped(&value, &remap).unwrap();

    let mut expected = vec![new; 9];
    expected.push(Uuid::nil());
    assert_eq!(ids(&remapped), expected);
}

#[test]
fn leaves_nil_and_unknown_ids_unchanged() {
    let unknown = Uuid::new_v4();
    let remap: IdRemap = [(Uuid::new_v4(), Uuid::new_v4())].into_iter().collect();
    let value =
        serde_json::to_value(vec![GameObjectRef::default(), GameObjectRef::new(unknown)]).unwrap();

    let remapped: Vec<GameObjectRef> = deserialize_remapped(&value, &remap).unwrap();

    assert_eq!(remapped[0].id(), Uuid::nil());
    assert_eq!(remapped[1].id(), unknown);
}

#[test]
fn a_plain_serde_json_load_leaves_ids_unchanged() {
    let id = Uuid::new_v4();
    let value = serde_json::to_value(shapes(id)).unwrap();
    assert_eq!(value["direct"], serde_json::json!(id.to_string()));

    let loaded: Shapes = serde_json::from_value(value.clone()).unwrap();
    let from_str: Shapes = serde_json::from_str(&value.to_string()).unwrap();

    let mut expected = vec![id; 9];
    expected.push(Uuid::nil());
    assert_eq!(ids(&loaded), expected);
    assert_eq!(ids(&from_str), expected);
}

#[test]
fn reports_the_inner_error_for_a_malformed_reference() {
    let value = serde_json::json!({ "target": 5 });

    let result = deserialize_remapped::<Slot>(&value, &IdRemap::new());

    assert!(result.is_err());
}
