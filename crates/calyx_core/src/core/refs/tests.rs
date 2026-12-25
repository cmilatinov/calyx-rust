use super::{ReadOnlyShared, Shared, WeakShared};
use crate as calyx_engine;
use crate::core::Resource;
use crate::utils::TypeUuid;

#[derive(Default, TypeUuid)]
#[uuid = "f13a97c5-8d80-42d0-ae95-f4f0bd42d390"]
struct DummyResource;

impl Resource for DummyResource {}

#[test]
fn read_write() {
    let r: Shared<i32> = Shared::new(42);
    assert_eq!(*r.read(), 42);
    *r.write() = 99;
    assert_eq!(*r.read(), 99);
}

#[test]
fn clone_shares_data() {
    let a: Shared<i32> = Shared::new(1);
    let b = a.clone();
    *a.write() = 7;
    assert_eq!(*b.read(), 7);
}

#[test]
fn weak_upgrade_and_drop() {
    let r: Shared<i32> = Shared::new(5);
    let weak: WeakShared<i32> = r.downgrade();
    assert!(weak.upgrade().is_some());
    drop(r);
    assert!(weak.upgrade().is_none());
}

#[test]
fn readonly_shared() {
    let r: Shared<i32> = Shared::new(10);
    let ro = r.readonly();
    assert_eq!(*ro.read(), 10);
}

#[test]
fn ptr_id_same_for_clones() {
    let a: Shared<i32> = Shared::new(0);
    let b = a.clone();
    assert_eq!(a.ptr_id(), b.ptr_id());
}

#[test]
fn wrapper_type_uuids_are_stable_and_distinct() {
    assert_ne!(
        DummyResource::type_uuid(),
        Shared::<DummyResource>::type_uuid()
    );
    assert_ne!(
        Shared::<DummyResource>::type_uuid(),
        ReadOnlyShared::<DummyResource>::type_uuid()
    );
    assert_eq!(
        Shared::<DummyResource>::type_uuid(),
        Shared::<DummyResource>::type_uuid()
    );
}

#[derive(Default, TypeUuid)]
#[uuid = "0b4c0c1e-6a52-4a53-9d2b-3d5fd6f8c7a1"]
struct OtherResource;

impl Resource for OtherResource {}

#[test]
fn wrapper_uuids_derive_from_pointee() {
    use crate::utils::TypeUuidDynamic;
    let a = Shared::new(DummyResource);
    let b = Shared::new(OtherResource);
    assert_eq!(
        TypeUuidDynamic::uuid(&a),
        Shared::<DummyResource>::type_uuid()
    );
    assert_ne!(TypeUuidDynamic::uuid(&a), TypeUuidDynamic::uuid(&b));
    let (ra, rb) = (a.readonly(), b.readonly());
    assert_eq!(
        TypeUuidDynamic::uuid(&ra),
        ReadOnlyShared::<DummyResource>::type_uuid()
    );
    assert_ne!(TypeUuidDynamic::uuid(&ra), TypeUuidDynamic::uuid(&rb));
}
