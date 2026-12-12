use cernic_lab::{
    initialization::*,
    representation::{
        aggregate::*, provenance::*, target::TargetConfig, validity::RawRepresentation,
    },
    Context, PointerKind, Primitive, Type,
};
#[test]
fn construction_commit_aliases_nested_and_current_assumptions() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut m = StorageModel::new(
        &r,
        TargetConfig::lab_le64().validate().unwrap(),
        PlacementPolicy::AlignmentDescending,
        SumPolicy::Explicit,
        Limits::default(),
    )
    .unwrap();
    let id = m.establish_storage(4096, 64, 8, Origin::Internal).unwrap();
    let p = m
        .universe()
        .pointer(&id, 4096, PointerKind::RawMutable, Restriction::Mutable)
        .unwrap();
    let ty = Type::Tuple(vec![
        Type::Primitive(Primitive::Bool),
        Type::Tuple(vec![Type::Primitive(Primitive::U64)]),
    ]);
    let root = m
        .establish_root(&p, &ty, &m.assume_root(&p).unwrap(), false)
        .unwrap();
    let c1 = m
        .begin(
            &root,
            &m.assume(&root, Operation::Begin).unwrap(),
            None,
            Lifecycle::default(),
        )
        .unwrap();
    assert!(m.release_storage(&id).is_err());
    assert!(m
        .commit(
            &c1,
            &m.assume(&root, Operation::Commit).unwrap(),
            "complete invariant"
        )
        .is_err());
    let b = m.component(&root, 0).unwrap();
    assert_eq!(b, m.component(&root, 0).unwrap());
    let a = m.assume(&b, Operation::Initialize).unwrap();
    let before = m.metrics();
    assert!(m
        .initialize(
            &b,
            &a,
            Evidence::Primitive(RawRepresentation::Bits(2)),
            Lifecycle::default()
        )
        .is_err());
    assert_eq!(m.metrics(), before);
    let v = m
        .initialize(
            &b,
            &a,
            Evidence::Primitive(RawRepresentation::Bits(1)),
            Lifecycle::default(),
        )
        .unwrap();
    assert!(m
        .initialize(
            &b,
            &a,
            Evidence::Primitive(RawRepresentation::Bits(0)),
            Lifecycle::default()
        )
        .is_err());
    m.validate_value(&v).unwrap();
    let inner = m.component(&root, 1).unwrap();
    let ci = m
        .begin(
            &inner,
            &m.assume(&inner, Operation::Begin).unwrap(),
            None,
            Lifecycle::default(),
        )
        .unwrap();
    assert!(m
        .commit(
            &c1,
            &m.assume(&root, Operation::Commit).unwrap(),
            "invariant"
        )
        .is_err());
    let n = m.component(&inner, 0).unwrap();
    m.initialize(
        &n,
        &m.assume(&n, Operation::Initialize).unwrap(),
        Evidence::Primitive(RawRepresentation::Bits(3)),
        Lifecycle::default(),
    )
    .unwrap();
    m.commit(
        &ci,
        &m.assume(&inner, Operation::Commit).unwrap(),
        "invariant",
    )
    .unwrap();
    m.commit(
        &c1,
        &m.assume(&root, Operation::Commit).unwrap(),
        "invariant",
    )
    .unwrap();
    assert_eq!(m.condition(&root).unwrap(), Condition::Initialized);
    assert!(m
        .commit(
            &c1,
            &m.assume(&root, Operation::Commit).unwrap(),
            "invariant"
        )
        .is_err());
}
