use super::*;
#[test]
fn checked_occupation_and_revision_exhaustion_do_not_wrap() {
    let mut d = Data {
        serial: u64::MAX,
        ..Data::default()
    };
    assert_eq!(d.fresh().unwrap_err().category, Category::IdentityExhausted);
    assert_eq!(d.serial, u64::MAX);
    let c = crate::Context::default();
    let r = StructRegistry::new(&c);
    let mut m = StorageModel::new(
        &r,
        crate::representation::target::TargetConfig::lab_le64()
            .validate()
            .unwrap(),
        PlacementPolicy::DeclarationOrder,
        SumPolicy::Explicit,
        Limits::default(),
    )
    .unwrap();
    let id = m.establish_storage(4096, 8, 8, Origin::Internal).unwrap();
    let ptr = m
        .universe
        .pointer(
            &id,
            4096,
            crate::PointerKind::RawMutable,
            Restriction::Mutable,
        )
        .unwrap();
    let p = m
        .establish_root(
            &ptr,
            &Type::Primitive(crate::Primitive::U32),
            &m.assume_root(&ptr).unwrap(),
            false,
        )
        .unwrap();
    m.data.places[p.index].revision = u64::MAX;
    let before = m.metrics();
    assert_eq!(
        m.initialize(
            &p,
            &m.assume(&p, Operation::Initialize).unwrap(),
            Evidence::Trusted("valid test fixture"),
            Lifecycle::default()
        )
        .unwrap_err()
        .category,
        Category::IdentityExhausted
    );
    assert_eq!(m.metrics(), before);
    assert_eq!(m.condition(&p).unwrap(), Condition::Vacant);
}
