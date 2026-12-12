use crate::support004::*;
use cernic_lab::{DeclId, Declaration};
#[test]
fn reordered_fields_and_residual_bytes_preserve_semantic_lifecycle() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let target = TargetConfig::lab_le64().validate().unwrap();
    let ty = Type::Tuple(vec![
        Type::Primitive(Primitive::U8),
        Type::Primitive(Primitive::U64),
    ]);
    let analysis = Resolver::new(
        &r,
        &target,
        PlacementPolicy::AlignmentDescending,
        AnalysisLimits::default(),
    )
    .unwrap()
    .analyze(&ty)
    .unwrap();
    assert_eq!(
        analysis
            .sum_query(&[SumQueryStep::Position(0)])
            .unwrap()
            .offset,
        8
    );
    assert_eq!(
        analysis
            .sum_query(&[SumQueryStep::Position(1)])
            .unwrap()
            .offset,
        0
    );
    let mut m = model(&r);
    let (p, _) = root(&mut m, &ty);
    let con = begin(&mut m, &p, None);
    let a = m.component(&p, 0).unwrap();
    let b = m.component(&p, 1).unwrap();
    initialize(&mut m, &a, true);
    initialize(&mut m, &b, true);
    let start = m.events().len();
    m.fail(&con, &m.assume(&p, Operation::Fail).unwrap())
        .unwrap();
    let destroyed: Vec<_> = m.events()[start..]
        .iter()
        .filter(|e| e.kind == EventKind::Destroy)
        .map(|e| e.place.clone())
        .collect();
    assert_eq!(destroyed, vec![b, a]);
    let (src, _) = root(&mut m, &scalar());
    let (dst, _) = root(&mut m, &scalar());
    let mut bytes = ByteEvidence::new(4).unwrap();
    bytes.zero();
    let evidence = bytes
        .primitive(
            m.canonical_type(&src).unwrap(),
            m.universe().target(),
            cernic_lab::representation::encoding::ByteOrder::Native,
        )
        .unwrap();
    let v = m
        .initialize(
            &src,
            &m.assume(&src, Operation::Initialize).unwrap(),
            evidence,
            Lifecycle::default(),
        )
        .unwrap();
    m.transfer(
        &v,
        &dst,
        &m.assume(&src, Operation::Transfer).unwrap(),
        &m.assume(&dst, Operation::Transfer).unwrap(),
    )
    .unwrap();
    assert_eq!(bytes.written(), 4);
    assert_eq!(m.condition(&src).unwrap(), Condition::Vacant);
    assert!(m.observe(&src).is_err());
    m.check_invariants().unwrap();
}
#[test]
fn arrays_empty_nested_and_complete_custom_destruction() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut m = model(&r);
    for n in [0, 1, 4] {
        let ty = Type::Array(
            Box::new(Type::Array(Box::new(Type::Primitive(Primitive::Unit)), 2)),
            n,
        );
        let (p, _) = root(&mut m, &ty);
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
        assert!(m.component(&p, n as usize).is_err());
        for i in (0..n).rev() {
            let ch = m.component(&p, i as usize).unwrap();
            let cc = begin(&mut m, &ch, None);
            for j in (0..2).rev() {
                let elem = m.component(&ch, j).unwrap();
                initialize(&mut m, &elem, true);
            }
            commit(&mut m, &ch, &cc);
        }
        let v = commit(&mut m, &p, &con);
        let start = m.events().len();
        destroy(&mut m, &p, &v);
        assert_eq!(m.events()[start].kind, EventKind::CustomDestroy);
        assert_eq!(m.metrics().outstanding, 0);
        m.check_invariants().unwrap();
    }
}
#[test]
fn whole_aggregate_transfer_replacement_and_prefix_transfer() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut m = model(&r);
    let ty = Type::Tuple(vec![scalar(), Type::Tuple(vec![scalar()])]);
    let (src, _) = root(&mut m, &ty);
    let (dst, _) = root(&mut m, &ty);
    let (temp, _) = root(&mut m, &ty);
    let make = |m: &mut StorageModel<'_, '_>, p: &PlaceId| {
        let con = begin(m, p, None);
        let f = m.component(p, 0).unwrap();
        initialize(m, &f, true);
        let nested = m.component(p, 1).unwrap();
        let cc = begin(m, &nested, None);
        let f = m.component(&nested, 0).unwrap();
        initialize(m, &f, true);
        commit(m, &nested, &cc);
        commit(m, p, &con)
    };
    let old = make(&mut m, &src);
    let v = m
        .transfer(
            &old,
            &dst,
            &m.assume(&src, Operation::Transfer).unwrap(),
            &m.assume(&dst, Operation::Transfer).unwrap(),
        )
        .unwrap();
    assert!(m.validate_value(&old).is_err());
    assert_eq!(m.metrics().outstanding, 2);
    m.check_invariants().unwrap();
    let prep = m
        .reserve_replacement(&v, &temp, &m.assume(&dst, Operation::Replace).unwrap())
        .unwrap();
    make(&mut m, &temp);
    let new = m.commit_replacement(&prep).unwrap();
    assert_eq!(m.metrics().outstanding, 2);
    m.check_invariants().unwrap();
    destroy(&mut m, &dst, &new);
    assert_eq!(m.metrics().outstanding, 0);
    let (out, _) = root(&mut m, &scalar());
    let id = m
        .establish_storage(0x90000, 16, 8, Origin::Internal)
        .unwrap();
    let ptr = m
        .universe()
        .pointer(&id, 0x90000, PointerKind::RawMutable, Restriction::Mutable)
        .unwrap();
    let seq = m
        .establish_prefix(&ptr, &scalar(), 4, &m.assume_root(&ptr).unwrap())
        .unwrap();
    let v = m
        .append(
            &seq,
            &m.assume_sequence(&seq, SequenceOperation::Append).unwrap(),
            Evidence::Trusted("owned resource"),
            Lifecycle {
                resource: true,
                ..Lifecycle::default()
            },
        )
        .unwrap();
    let next = m
        .transfer_last(
            &seq,
            &m.assume_sequence(&seq, SequenceOperation::Transfer)
                .unwrap(),
            &out,
            &m.assume(&out, Operation::Transfer).unwrap(),
        )
        .unwrap();
    assert_eq!(m.prefix_len(&seq).unwrap(), 0);
    assert!(m.validate_value(&v).is_err());
    destroy(&mut m, &out, &next);
    m.release_storage(&id).unwrap();
    m.check_invariants().unwrap();
}
#[test]
fn all_configured_metadata_limits_preserve_state_on_rejection() {
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let configs = [
        Limits {
            roots: 0,
            ..Limits::default()
        },
        Limits {
            places: 0,
            ..Limits::default()
        },
        Limits {
            work: 0,
            ..Limits::default()
        },
    ];
    for limits in configs {
        let mut m = StorageModel::new(
            &r,
            TargetConfig::lab_le64().validate().unwrap(),
            PlacementPolicy::DeclarationOrder,
            SumPolicy::Explicit,
            limits,
        )
        .unwrap();
        let id = m.establish_storage(4096, 16, 8, Origin::Internal).unwrap();
        let ptr = m
            .universe()
            .pointer(&id, 4096, PointerKind::RawMutable, Restriction::Mutable)
            .unwrap();
        let before = m.metrics();
        assert_eq!(
            m.establish_root(&ptr, &scalar(), &m.assume_root(&ptr).unwrap(), false)
                .unwrap_err()
                .category,
            Category::Resource
        );
        assert_eq!(m.metrics(), before);
    }
    for limits in [
        Limits {
            constructions: 0,
            ..Limits::default()
        },
        Limits {
            array_elements: 1,
            ..Limits::default()
        },
    ] {
        let mut m = StorageModel::new(
            &r,
            TargetConfig::lab_le64().validate().unwrap(),
            PlacementPolicy::DeclarationOrder,
            SumPolicy::Explicit,
            limits,
        )
        .unwrap();
        let (p, _) = root(&mut m, &Type::Array(Box::new(scalar()), 2));
        let before = m.metrics();
        assert_eq!(
            m.begin(
                &p,
                &m.assume(&p, Operation::Begin).unwrap(),
                None,
                Lifecycle::default()
            )
            .unwrap_err()
            .category,
            Category::Resource
        );
        assert_eq!(m.metrics(), before);
    }
    let mut m = StorageModel::new(
        &r,
        TargetConfig::lab_le64().validate().unwrap(),
        PlacementPolicy::DeclarationOrder,
        SumPolicy::Explicit,
        Limits {
            obligations: 1,
            depth: 1,
            byte_extent: 2,
            ..Limits::default()
        },
    )
    .unwrap();
    assert!(m.byte_evidence(3).is_err());
    assert!(ByteEvidence::new(4097).is_err());
    let (p, id) = root(&mut m, &Type::Tuple(vec![scalar()]));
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
    let ch = m.component(&p, 0).unwrap();
    initialize(&mut m, &ch, true);
    let before = m.metrics();
    assert_eq!(
        m.commit(&con, &m.assume(&p, Operation::Commit).unwrap(), "complete")
            .unwrap_err()
            .category,
        Category::Resource
    );
    assert_eq!(m.metrics(), before);
    assert_eq!(m.metrics().outstanding, 1);
    m.fail(&con, &m.assume(&p, Operation::Fail).unwrap())
        .unwrap();
    m.release_storage(&id).unwrap();
    let (p, _) = root(&mut m, &Type::Tuple(vec![Type::Tuple(vec![scalar()])]));
    begin(&mut m, &p, None);
    let ch = m.component(&p, 0).unwrap();
    begin(&mut m, &ch, None);
    let before = m.metrics();
    assert_eq!(
        m.component(&ch, 0).unwrap_err().category,
        Category::Resource
    );
    assert_eq!(m.metrics(), before);
    println!("LAB004_LIMITS roots places work constructions array_elements obligations depth byte_extent: rejection snapshots preserved; event limit covered in lifecycle fixture");
}
#[test]
fn variants_uninhabited_alias_normalization_and_cross_model_evidence() {
    let mut c = Context::default();
    c.declare(DeclId::from("Word"), Declaration::Alias(scalar()))
        .unwrap();
    let id = DeclId::from("MaybeNever");
    c.declare(id.clone(), Declaration::Nominal { parameters: vec![] })
        .unwrap();
    let mut r = StructRegistry::new(&c);
    r.insert_enum(EnumDefinition {
        declaration: id.clone(),
        variants: vec![
            VariantDefinition {
                name: "Empty".into(),
                payload: VariantPayload::Empty,
            },
            VariantDefinition {
                name: "Impossible".into(),
                payload: VariantPayload::Positional(vec![FieldTypeExpr::Concrete(
                    Type::Primitive(Primitive::Never),
                )]),
            },
        ],
    })
    .unwrap();
    let mut m = model(&r);
    let (p, _) = root(&mut m, &Type::Nominal(id, vec![]));
    assert_eq!(
        m.begin(
            &p,
            &m.assume(&p, Operation::Begin).unwrap(),
            Some(1),
            Lifecycle::default()
        )
        .unwrap_err()
        .category,
        Category::Uninhabited
    );
    let (a, _) = root(&mut m, &Type::Alias(DeclId::from("Word")));
    let (b, _) = root(&mut m, &scalar());
    assert_eq!(m.canonical_type(&a).unwrap(), m.canonical_type(&b).unwrap());
    let v = initialize(&mut m, &a, false);
    let other = model(&r);
    assert!(other.validate_value(&v).is_err());
    assert!(other.assume(&a, Operation::Destroy).is_err());
    let con = begin(&mut m, &p, Some(0));
    let mut other = model(&r);
    assert!(other
        .commit(&con, &m.assume(&p, Operation::Commit).unwrap(), "foreign")
        .is_err());
    let (bad, _) = root(
        &mut m,
        &Type::Pointer {
            kind: PointerKind::ReadReference,
            referent: Box::new(scalar()),
        },
    );
    assert!(m
        .initialize(
            &bad,
            &m.assume(&bad, Operation::Initialize).unwrap(),
            Evidence::Primitive(RawRepresentation::Bits(4096)),
            Lifecycle::default()
        )
        .is_err());
}
