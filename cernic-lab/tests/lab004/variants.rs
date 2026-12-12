use crate::support004::*;
use cernic_lab::{DeclId, Declaration};
#[test]
fn selected_optional_result_and_bytes_do_not_imply_construction() {
    let mut c = Context::default();
    let id = DeclId::from("Choice");
    c.declare(id.clone(), Declaration::Nominal { parameters: vec![] })
        .unwrap();
    let mut r = StructRegistry::new(&c);
    r.insert_enum(EnumDefinition {
        declaration: id.clone(),
        variants: vec![
            VariantDefinition {
                name: "None".into(),
                payload: VariantPayload::Empty,
            },
            VariantDefinition {
                name: "Some".into(),
                payload: VariantPayload::Positional(vec![FieldTypeExpr::Concrete(
                    Type::Primitive(Primitive::Bool),
                )]),
            },
            VariantDefinition {
                name: "Error".into(),
                payload: VariantPayload::Positional(vec![FieldTypeExpr::Concrete(scalar())]),
            },
        ],
    })
    .unwrap();
    let ty = Type::Nominal(id, vec![]);
    for policy in [SumPolicy::Explicit, SumPolicy::NicheAware] {
        let mut m = StorageModel::new(
            &r,
            TargetConfig::lab_le64().validate().unwrap(),
            PlacementPolicy::DeclarationOrder,
            policy,
            Limits::default(),
        )
        .unwrap();
        let (p, id) = root(&mut m, &ty);
        let mut bytes = ByteEvidence::new(8).unwrap();
        bytes.zero();
        assert!(m.observe(&p).is_err());
        let c = begin(&mut m, &p, Some(0));
        let none = commit(&mut m, &p, &c);
        assert!(m.component(&p, 0).is_err());
        destroy(&mut m, &p, &none);
        let c = begin(&mut m, &p, Some(1));
        let child = m.component(&p, 0).unwrap();
        m.initialize(
            &child,
            &m.assume(&child, Operation::Initialize).unwrap(),
            Evidence::Primitive(RawRepresentation::Bits(1)),
            Lifecycle {
                resource: true,
                ..Lifecycle::default()
            },
        )
        .unwrap();
        m.fail(&c, &m.assume(&p, Operation::Fail).unwrap()).unwrap();
        assert_eq!(m.metrics().outstanding, 0);
        let c = begin(&mut m, &p, Some(2));
        assert!(m.condition(&child).is_err());
        let error = m.component(&p, 0).unwrap();
        initialize(&mut m, &error, true);
        let v = commit(&mut m, &p, &c);
        assert_eq!(m.selected_variant(&p).unwrap(), Some(2));
        destroy(&mut m, &p, &v);
        m.check_invariants().unwrap();
        m.release_storage(&id).unwrap();
    }
}
#[test]
fn primitive_byte_evidence_boundaries_and_streaming_record() {
    use cernic_lab::representation::encoding::ByteOrder;
    let c = Context::default();
    let r = StructRegistry::new(&c);
    let mut m = model(&r);
    let ty = Type::Tuple(vec![
        Type::Primitive(Primitive::Bool),
        Type::Primitive(Primitive::Char),
    ]);
    let (p, _) = root(&mut m, &ty);
    let con = begin(&mut m, &p, None);
    let b = m.component(&p, 0).unwrap();
    let ch = m.component(&p, 1).unwrap();
    let mut bytes = ByteEvidence::new(1).unwrap();
    bytes.write(0, &[2]).unwrap();
    assert!(bytes
        .primitive(
            m.canonical_type(&b).unwrap(),
            m.universe().target(),
            ByteOrder::Little
        )
        .is_err());
    bytes.zero();
    let ev = bytes
        .primitive(
            m.canonical_type(&b).unwrap(),
            m.universe().target(),
            ByteOrder::Little,
        )
        .unwrap();
    assert_eq!(m.condition(&b).unwrap(), Condition::Vacant);
    m.initialize(
        &b,
        &m.assume(&b, Operation::Initialize).unwrap(),
        ev,
        Lifecycle::default(),
    )
    .unwrap();
    let mut bytes = ByteEvidence::new(4).unwrap();
    bytes.write(0, &[0, 1]).unwrap();
    assert!(bytes
        .primitive(
            m.canonical_type(&ch).unwrap(),
            m.universe().target(),
            ByteOrder::Big
        )
        .is_err());
    bytes.write(2, &[0xF6, 0]).unwrap();
    let ev = bytes
        .primitive(
            m.canonical_type(&ch).unwrap(),
            m.universe().target(),
            ByteOrder::Big,
        )
        .unwrap();
    m.initialize(
        &ch,
        &m.assume(&ch, Operation::Initialize).unwrap(),
        ev,
        Lifecycle::default(),
    )
    .unwrap();
    commit(&mut m, &p, &con);
    assert!(!bytes.native_readability_established());
}
#[test]
fn optional_replacement_agrees_under_actual_explicit_and_niche_layouts() {
    let mut c = Context::default();
    let id = DeclId::from("OptionalBool");
    c.declare(id.clone(), Declaration::Nominal { parameters: vec![] })
        .unwrap();
    let mut r = StructRegistry::new(&c);
    r.insert_enum(EnumDefinition {
        declaration: id.clone(),
        variants: vec![
            VariantDefinition {
                name: "None".into(),
                payload: VariantPayload::Empty,
            },
            VariantDefinition {
                name: "Some".into(),
                payload: VariantPayload::Positional(vec![FieldTypeExpr::Concrete(
                    Type::Primitive(Primitive::Bool),
                )]),
            },
        ],
    })
    .unwrap();
    let ty = Type::Nominal(id, vec![]);
    let target = TargetConfig::lab_le64().validate().unwrap();
    let mut semantic_traces = vec![];
    for policy in [SumPolicy::Explicit, SumPolicy::NicheAware] {
        let analysis = Resolver::new(
            &r,
            &target,
            PlacementPolicy::DeclarationOrder,
            AnalysisLimits::default(),
        )
        .unwrap()
        .with_sum_policy(policy)
        .analyze(&ty)
        .unwrap();
        let Representation::Sum(sum) = analysis.root().representation() else {
            panic!("sum")
        };
        assert_eq!(
            matches!(sum.encoding(), SumEncoding::Niche { .. }),
            policy == SumPolicy::NicheAware
        );
        let mut m = StorageModel::new(
            &r,
            target.clone(),
            PlacementPolicy::DeclarationOrder,
            policy,
            Limits::default(),
        )
        .unwrap();
        let (p, _) = root(&mut m, &ty);
        let (t, _) = root(&mut m, &ty);
        let con = begin(&mut m, &p, Some(1));
        let child = m.component(&p, 0).unwrap();
        initialize(&mut m, &child, true);
        let v = commit(&mut m, &p, &con);
        let prep = m
            .reserve_replacement(&v, &t, &m.assume(&p, Operation::Replace).unwrap())
            .unwrap();
        let con = begin(&mut m, &t, Some(0));
        commit(&mut m, &t, &con);
        let next = m.commit_replacement(&prep).unwrap();
        assert_eq!(m.selected_variant(&p).unwrap(), Some(0));
        assert!(m.condition(&child).is_err());
        assert_eq!(m.metrics().outstanding, 0);
        destroy(&mut m, &p, &next);
        m.check_invariants().unwrap();
        semantic_traces.push(m.events().iter().map(|e| e.kind).collect::<Vec<_>>());
    }
    assert_eq!(semantic_traces[0], semantic_traces[1]);
}
