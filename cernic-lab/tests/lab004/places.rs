use cernic_lab::{
    initialization::*,
    representation::{aggregate::*, provenance::*, target::TargetConfig},
    Context, PointerKind, Primitive, Type,
};
fn model<'a, 's>(r: &'a StructRegistry<'s>) -> StorageModel<'a, 's> {
    StorageModel::new(
        r,
        TargetConfig::lab_le64().validate().unwrap(),
        PlacementPolicy::DeclarationOrder,
        SumPolicy::Explicit,
        Limits::default(),
    )
    .unwrap()
}
#[test]
fn managed_roots_current_provenance_overlap_and_cross_model() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut m = model(&r);
    let id = m
        .establish_storage(0x1000, 16, 8, Origin::Internal)
        .unwrap();
    let p = m
        .universe()
        .pointer(&id, 0x1000, PointerKind::RawMutable, Restriction::Mutable)
        .unwrap();
    let a = m.assume_root(&p).unwrap();
    let root = m
        .establish_root(&p, &Type::Primitive(Primitive::U64), &a, false)
        .unwrap();
    assert_eq!(m.condition(&root).unwrap(), Condition::Vacant);
    assert_eq!(
        m.establish_root(&p, &Type::Primitive(Primitive::U32), &a, false)
            .unwrap_err()
            .category,
        Category::ConflictingRoot
    );
    let other = model(&r);
    assert_eq!(
        other.condition(&root).unwrap_err().category,
        Category::UnknownPlace
    );
    let number = m
        .universe()
        .address_only(0x1000, PointerKind::RawMutable)
        .unwrap();
    assert!(m
        .establish_root(&number, &Type::Primitive(Primitive::U32), &a, false)
        .is_err());
    let read = m
        .universe()
        .pointer(&id, 0x1000, PointerKind::RawRead, Restriction::Read)
        .unwrap();
    assert!(m.assume_root(&read).is_err());
    m.release_storage(&id).unwrap();
    assert!(m.condition(&root).is_err());
    let next = m
        .establish_storage(0x1000, 16, 8, Origin::Internal)
        .unwrap();
    assert_ne!(id, next);
    assert!(m
        .establish_root(&p, &Type::Primitive(Primitive::U32), &a, false)
        .is_err());
}
#[test]
fn controlled_empty_storage_and_root_resource_limit() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut m = model(&r);
    let id = m.establish_storage(0x2000, 0, 1, Origin::Internal).unwrap();
    let p = m
        .universe()
        .pointer(&id, 0x2000, PointerKind::RawMutable, Restriction::Mutable)
        .unwrap();
    let a = m.assume_root(&p).unwrap();
    assert!(m
        .establish_root(&p, &Type::Primitive(Primitive::Unit), &a, false)
        .is_err());
    m.establish_root(&p, &Type::Primitive(Primitive::Unit), &a, true)
        .unwrap();
    assert_eq!(m.metrics().places, 1);
}
