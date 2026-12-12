use crate::support004::*;
#[test]
fn lifecycle_order_nested_failure_and_stale_constructions() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut m = model(&r);
    let ty = Type::Tuple(vec![scalar(), scalar(), scalar()]);
    let (p, id) = root(&mut m, &ty);
    let con = m
        .begin(
            &p,
            &m.assume(&p, Operation::Begin).unwrap(),
            None,
            Lifecycle {
                custom_destructor: true,
                ..Lifecycle::default()
            },
        )
        .unwrap();
    let c2 = m.component(&p, 2).unwrap();
    initialize(&mut m, &c2, true);
    let c0 = m.component(&p, 0).unwrap();
    initialize(&mut m, &c0, true);
    let start = m.events().len();
    m.fail(&con, &m.assume(&p, Operation::Fail).unwrap())
        .unwrap();
    let destroyed: Vec<_> = m.events()[start..]
        .iter()
        .filter(|e| e.kind == EventKind::Destroy)
        .map(|e| e.place.clone())
        .collect();
    assert_eq!(destroyed, vec![c0.clone(), c2.clone()]);
    assert!(!m.events()[start..]
        .iter()
        .any(|e| e.kind == EventKind::CustomDestroy));
    let newer = begin(&mut m, &p, None);
    assert!(m
        .commit(&con, &m.assume(&p, Operation::Commit).unwrap(), "stale")
        .is_err());
    for j in [2, 0, 1] {
        let ch = m.component(&p, j).unwrap();
        initialize(&mut m, &ch, true);
    }
    let v = commit(&mut m, &p, &newer);
    let start = m.events().len();
    destroy(&mut m, &p, &v);
    let destroyed: Vec<_> = m.events()[start..]
        .iter()
        .filter(|e| e.kind == EventKind::Destroy)
        .map(|e| e.place.clone())
        .collect();
    assert_eq!(destroyed[0], c2);
    assert_eq!(destroyed[2], c0);
    assert_eq!(destroyed[3], p);
    assert!(m
        .destroy(&v, &m.assume(&p, Operation::Destroy).unwrap())
        .is_err());
    m.check_invariants().unwrap();
    m.release_storage(&id).unwrap();

    let mut m = model(&r);
    let ty = Type::Tuple(vec![scalar(), Type::Tuple(vec![scalar(), scalar()])]);
    let (p, _) = root(&mut m, &ty);
    let outer = begin(&mut m, &p, None);
    let a = m.component(&p, 0).unwrap();
    initialize(&mut m, &a, true);
    let inner = m.component(&p, 1).unwrap();
    begin(&mut m, &inner, None);
    let b = m.component(&inner, 0).unwrap();
    initialize(&mut m, &b, true);
    let start = m.events().len();
    m.fail(&outer, &m.assume(&p, Operation::Fail).unwrap())
        .unwrap();
    let ds: Vec<_> = m.events()[start..]
        .iter()
        .filter(|e| e.kind == EventKind::Destroy)
        .map(|e| e.place.clone())
        .collect();
    assert_eq!(ds, vec![b, a]);
    m.check_invariants().unwrap();
}
#[test]
fn transfer_partial_parent_and_exactly_once_resource_cleanup() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut m = model(&r);
    let (p, _) = root(&mut m, &Type::Tuple(vec![scalar(), scalar()]));
    let (dst, _) = root(&mut m, &scalar());
    let con = m
        .begin(
            &p,
            &m.assume(&p, Operation::Begin).unwrap(),
            None,
            Lifecycle {
                partial_transfer: true,
                ..Lifecycle::default()
            },
        )
        .unwrap();
    let a = m.component(&p, 0).unwrap();
    let va = initialize(&mut m, &a, true);
    let b = m.component(&p, 1).unwrap();
    initialize(&mut m, &b, true);
    let whole = commit(&mut m, &p, &con);
    let v = m
        .transfer(
            &va,
            &dst,
            &m.assume(&a, Operation::Transfer).unwrap(),
            &m.assume(&dst, Operation::Transfer).unwrap(),
        )
        .unwrap();
    assert!(m.validate_value(&va).is_err());
    assert!(m.validate_value(&whole).is_err());
    assert!(m.observe(&p).is_err());
    assert_eq!(m.condition(&b).unwrap(), Condition::Initialized);
    assert_eq!(m.metrics().outstanding, 2);
    m.destroy_partial(&p, &m.assume(&p, Operation::Destroy).unwrap())
        .unwrap();
    assert_eq!(m.metrics().outstanding, 1);
    destroy(&mut m, &dst, &v);
    assert_eq!(m.metrics().outstanding, 0);
    m.check_invariants().unwrap();
}
#[test]
fn replacement_reserves_destination_and_destroys_before_installing() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut m = model(&r);
    let (p, id) = root(&mut m, &scalar());
    let (t, tid) = root(&mut m, &scalar());
    let v = initialize(&mut m, &p, true);
    let prep = m
        .reserve_replacement(&v, &t, &m.assume(&p, Operation::Replace).unwrap())
        .unwrap();
    assert!(m.release_storage(&tid).is_err());
    assert!(m
        .mutate(
            &v,
            &m.assume(&p, Operation::Mutate).unwrap(),
            RawRepresentation::Bits(1)
        )
        .is_err());
    assert!(m
        .destroy(&v, &m.assume(&p, Operation::Destroy).unwrap())
        .is_err());
    let temp = initialize(&mut m, &t, true);
    m.fail_replacement(&prep).unwrap();
    m.validate_value(&v).unwrap();
    assert!(m.validate_value(&temp).is_err());
    let prep = m
        .reserve_replacement(&v, &t, &m.assume(&p, Operation::Replace).unwrap())
        .unwrap();
    initialize(&mut m, &t, true);
    let start = m.events().len();
    let newer = m.commit_replacement(&prep).unwrap();
    assert_ne!(v, newer);
    assert!(m.validate_value(&v).is_err());
    let trace: Vec<_> = m.events()[start..].iter().map(|e| e.kind).collect();
    assert_eq!(
        trace,
        vec![
            EventKind::Prepared,
            EventKind::Activate,
            EventKind::Discharge,
            EventKind::Destroy,
            EventKind::TransferOut,
            EventKind::TransferIn,
            EventKind::Install
        ]
    );
    assert!(m.commit_replacement(&prep).is_err());
    assert!(m.fail_replacement(&prep).is_err());
    m.mutate(
        &newer,
        &m.assume(&p, Operation::Mutate).unwrap(),
        RawRepresentation::Bits(9),
    )
    .unwrap();
    m.validate_value(&newer).unwrap();
    assert_eq!(m.observe(&p).unwrap(), newer);
    destroy(&mut m, &p, &newer);
    m.release_storage(&id).unwrap();
    m.release_storage(&tid).unwrap();
    m.check_invariants().unwrap();
    println!("LAB004_TRACE replacement={trace:?}");
}
#[test]
fn resource_exhaustion_rejects_before_cleanup_or_replacement_commit() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    for max in [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] {
        let mut m = StorageModel::new(
            &r,
            TargetConfig::lab_le64().validate().unwrap(),
            PlacementPolicy::DeclarationOrder,
            SumPolicy::Explicit,
            Limits {
                events: max,
                ..Limits::default()
            },
        )
        .unwrap();
        let (p, _) = root(&mut m, &scalar());
        let (t, _) = root(&mut m, &scalar());
        let v = initialize(&mut m, &p, true);
        let prep = m
            .reserve_replacement(&v, &t, &m.assume(&p, Operation::Replace).unwrap())
            .unwrap();
        if m.initialize(
            &t,
            &m.assume(&t, Operation::Initialize).unwrap(),
            Evidence::Trusted("valid fixture"),
            Lifecycle {
                resource: true,
                ..Lifecycle::default()
            },
        )
        .is_err()
        {
            continue;
        }
        let before = m.metrics();
        let result = m.commit_replacement(&prep);
        if result.is_err() {
            assert_eq!(m.metrics(), before);
            m.validate_value(&v).unwrap();
            assert_eq!(m.metrics().outstanding, 2);
        }
        m.check_invariants().unwrap();
    }
    let mut m = StorageModel::new(
        &r,
        TargetConfig::lab_le64().validate().unwrap(),
        PlacementPolicy::DeclarationOrder,
        SumPolicy::Explicit,
        Limits {
            events: 1,
            ..Limits::default()
        },
    )
    .unwrap();
    let (p, id) = root(&mut m, &scalar());
    let v = initialize(&mut m, &p, true);
    let before = m.metrics();
    assert!(m
        .destroy(&v, &m.assume(&p, Operation::Destroy).unwrap())
        .is_err());
    assert_eq!(m.metrics(), before);
    assert!(m.release_storage(&id).is_err());
    m.validate_value(&v).unwrap();
}
