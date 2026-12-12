pub use cernic_lab::{
    initialization::*,
    representation::{
        aggregate::*,
        provenance::{Origin, Restriction, StorageId},
        target::TargetConfig,
        validity::RawRepresentation,
    },
    Context, PointerKind, Primitive, Type,
};
pub fn model<'a, 's>(r: &'a StructRegistry<'s>) -> StorageModel<'a, 's> {
    StorageModel::new(
        r,
        TargetConfig::lab_le64().validate().unwrap(),
        PlacementPolicy::AlignmentDescending,
        SumPolicy::Explicit,
        Limits::default(),
    )
    .unwrap()
}
pub fn root(m: &mut StorageModel<'_, '_>, ty: &Type) -> (PlaceId, StorageId) {
    let base = 0x10000 + (m.metrics().storage as u64) * 0x10000;
    let id = m
        .establish_storage(base, 4096, 16, Origin::Internal)
        .unwrap();
    let p = m
        .universe()
        .pointer(&id, base, PointerKind::RawMutable, Restriction::Mutable)
        .unwrap();
    let a = m.assume_root(&p).unwrap();
    (m.establish_root(&p, ty, &a, true).unwrap(), id)
}
pub fn initialize(m: &mut StorageModel<'_, '_>, p: &PlaceId, resource: bool) -> ValueId {
    m.initialize(
        p,
        &m.assume(p, Operation::Initialize).unwrap(),
        Evidence::Trusted("fixture validity, dependencies and ownership"),
        Lifecycle {
            resource,
            ..Lifecycle::default()
        },
    )
    .unwrap()
}
pub fn begin(m: &mut StorageModel<'_, '_>, p: &PlaceId, variant: Option<usize>) -> ConstructionId {
    m.begin(
        p,
        &m.assume(p, Operation::Begin).unwrap(),
        variant,
        Lifecycle::default(),
    )
    .unwrap()
}
pub fn commit(m: &mut StorageModel<'_, '_>, p: &PlaceId, c: &ConstructionId) -> ValueId {
    m.commit(
        c,
        &m.assume(p, Operation::Commit).unwrap(),
        "fixture complete invariant",
    )
    .unwrap()
}
pub fn destroy(m: &mut StorageModel<'_, '_>, p: &PlaceId, v: &ValueId) {
    m.destroy(v, &m.assume(p, Operation::Destroy).unwrap())
        .unwrap()
}
pub fn scalar() -> Type {
    Type::Primitive(Primitive::U32)
}
