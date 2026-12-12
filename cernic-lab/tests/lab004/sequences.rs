use crate::support004::*;
#[test]
fn prefixes_large_capacity_zst_and_resource_container() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut m = model(&r);
    let id = m
        .establish_storage(4096, 4_000_000_000, 8, Origin::Internal)
        .unwrap();
    let p = m
        .universe()
        .pointer(&id, 4096, PointerKind::RawMutable, Restriction::Mutable)
        .unwrap();
    let before = m.metrics();
    let seq = m
        .establish_prefix(&p, &scalar(), 1_000_000_000, &m.assume_root(&p).unwrap())
        .unwrap();
    assert_eq!(m.metrics().places, before.places);
    let reserved = m.metrics();
    assert_eq!(m.membership(&seq, 999_999_999).unwrap(), Membership::Vacant);
    assert_eq!(
        m.membership(&seq, 1_000_000_000).unwrap(),
        Membership::Ending
    );
    assert!(m.prefix_value(&seq, 0).is_err());
    m.append(
        &seq,
        &m.assume_sequence(&seq, SequenceOperation::Append).unwrap(),
        Evidence::Primitive(RawRepresentation::Bits(7)),
        Lifecycle {
            resource: true,
            ..Lifecycle::default()
        },
    )
    .unwrap();
    assert_eq!(m.metrics().places, 1);
    let appended = m.metrics();
    assert!(m.release_storage(&id).is_err());
    m.cleanup_prefix(
        &seq,
        &m.assume_sequence(&seq, SequenceOperation::Cleanup).unwrap(),
    )
    .unwrap();
    assert_eq!(m.metrics().outstanding, 0);
    m.release_storage(&id).unwrap();
    println!("LAB004_METRIC large_capacity=1000000000 places_before=0 places_established=0 places_after_append=1");
    println!("LAB004_STATS {{\"domain\":\"large_sequence_metadata\",\"capacity\":1000000000,\"storage_records\":{},\"root_records\":{},\"places_before\":{},\"places_reserved\":{},\"places_appended\":{},\"construction_records\":{},\"obligation_records\":{},\"events_after_append\":{},\"events_after_cleanup\":{},\"maximum_path_depth\":{},\"maximum_charged_work\":{}}}",appended.storage,appended.roots,before.places,reserved.places,appended.places,appended.constructions,appended.obligations,appended.events,m.metrics().events,m.metrics().maximum_depth,m.metrics().maximum_work);

    let mut m = model(&r);
    let id = m.establish_storage(8192, 0, 1, Origin::Internal).unwrap();
    let p = m
        .universe()
        .pointer(&id, 8192, PointerKind::RawMutable, Restriction::Mutable)
        .unwrap();
    let seq = m
        .establish_prefix(
            &p,
            &Type::Primitive(Primitive::Unit),
            3,
            &m.assume_root(&p).unwrap(),
        )
        .unwrap();
    let a = m.assume_sequence(&seq, SequenceOperation::Append).unwrap();
    let v = m
        .append(
            &seq,
            &a,
            Evidence::Primitive(RawRepresentation::Empty),
            Lifecycle {
                resource: true,
                ..Lifecycle::default()
            },
        )
        .unwrap();
    assert!(m
        .append(
            &seq,
            &a,
            Evidence::Primitive(RawRepresentation::Empty),
            Lifecycle::default()
        )
        .is_err());
    assert_eq!(m.membership(&seq, 1).unwrap(), Membership::Vacant);
    assert_eq!(
        m.prefix_pointer(&seq, 0).unwrap().address(),
        m.prefix_pointer(&seq, 1).unwrap().address()
    );
    m.pop(
        &seq,
        &m.assume_sequence(&seq, SequenceOperation::Pop).unwrap(),
    )
    .unwrap();
    let v2 = m
        .append(
            &seq,
            &m.assume_sequence(&seq, SequenceOperation::Append).unwrap(),
            Evidence::Primitive(RawRepresentation::Empty),
            Lifecycle {
                resource: true,
                ..Lifecycle::default()
            },
        )
        .unwrap();
    assert_ne!(v, v2);
    assert!(m.validate_value(&v).is_err());
    m.cleanup_prefix(
        &seq,
        &m.assume_sequence(&seq, SequenceOperation::Cleanup).unwrap(),
    )
    .unwrap();
    m.check_invariants().unwrap();
    m.release_storage(&id).unwrap();
}
