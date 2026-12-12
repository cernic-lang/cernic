mod support00705;
use cernic_lab::representation::{aggregate::*, pointer::*, provenance::*, target::*};
use cernic_lab::{PointerKind::*, Primitive::*, *};
use support00705::*;

#[test]
fn mutual_pointer_value_cycles_generic_node_and_query_barriers() {
    let mut c = context();
    for n in ["Left", "Right", "ValueLeft", "ValueRight"] {
        c.declare(n.into(), Declaration::Nominal { parameters: vec![] })
            .unwrap();
    }
    c.declare(
        "GenericNode".into(),
        Declaration::Nominal {
            parameters: vec![Parameter::Type],
        },
    )
    .unwrap();
    let mut r = registry(&c);
    for (name, next, indirect) in [
        ("Left", "Right", true),
        ("Right", "Left", true),
        ("ValueLeft", "ValueRight", false),
        ("ValueRight", "ValueLeft", false),
    ] {
        let t = nominal(next, vec![]);
        r.insert(StructDefinition {
            declaration: name.into(),
            fields: vec![FieldDefinition {
                name: "next".into(),
                ty: FieldTypeExpr::Concrete(if indirect { pointer(RawRead, t) } else { t }),
            }],
        })
        .unwrap();
    }
    r.insert(StructDefinition {
        declaration: "GenericNode".into(),
        fields: vec![
            FieldDefinition {
                name: "value".into(),
                ty: FieldTypeExpr::TypeParameter(0),
            },
            FieldDefinition {
                name: "next".into(),
                ty: FieldTypeExpr::Pointer {
                    kind: RawRead,
                    referent: Box::new(FieldTypeExpr::Nominal {
                        declaration: "GenericNode".into(),
                        arguments: vec![FieldArgumentExpr::Type(FieldTypeExpr::TypeParameter(0))],
                    }),
                },
            },
        ],
    })
    .unwrap();
    let t = target();
    let q = resolver(&r, &t, SumPolicy::Explicit);
    for n in ["Left", "Right"] {
        assert_eq!(
            q.analyze(&nominal(n, vec![]))
                .unwrap()
                .root()
                .layout()
                .size(),
            8
        );
    }
    for n in ["ValueLeft", "ValueRight"] {
        assert_eq!(
            q.analyze(&nominal(n, vec![])).unwrap_err().code(),
            "LAB007-E027"
        );
    }
    let a = q
        .analyze(&nominal("GenericNode", vec![Type::Primitive(U32)]))
        .unwrap();
    assert_eq!(a.root().layout().size(), 16);
    let p = a.query(&[QueryStep::Field("next".into())]).unwrap();
    if let Representation::Pointer { referent, .. } = p.node.representation() {
        assert_eq!(
            referent.as_ref(),
            &c.canonicalize(&nominal("GenericNode", vec![Type::Primitive(U32)]))
                .unwrap()
        );
    } else {
        panic!()
    }
    assert_eq!(
        a.query(&[
            QueryStep::Field("next".into()),
            QueryStep::Field("value".into())
        ])
        .unwrap_err()
        .code(),
        "LAB007-E033"
    );
    assert!(!c
        .identical(
            &pointer(RawRead, nominal("Left", vec![])),
            &pointer(RawRead, nominal("Right", vec![]))
        )
        .unwrap());
    assert!(!c
        .identical(
            &pointer(RawRead, nominal("GenericNode", vec![Type::Primitive(U32)])),
            &pointer(RawRead, nominal("GenericNode", vec![Type::Primitive(U64)]))
        )
        .unwrap());
}
#[test]
fn target_invariants_survive_builders_and_reference_alignment_is_separate() {
    let wide = CompleteTargetConfig::lab_wide64().validate().unwrap();
    assert!(wide
        .with_storage_limits(StorageLimitsConfig {
            max_object_extent: 8,
            max_alignment: 8
        })
        .is_err());
    let mut cfg = target().complete_configuration();
    cfg.pointers.data = cernic_lab::representation::layout::Layout {
        size: 16,
        alignment: 8,
    };
    cfg.pointers.encoding = None;
    // Target pointer alignment 8 does not grant referent alignment 16.
    let t = cfg.validate().unwrap();
    let mut u = Universe::new(t, ProvenanceLimits::default()).unwrap();
    let id = u.establish(72, 32, 8, Origin::Internal).unwrap();
    let p = u
        .pointer(&id, 72, ReadReference, Restriction::Read)
        .unwrap();
    assert_eq!(
        u.numerical_prerequisites(&p, layout(16, 16))
            .unwrap_err()
            .code(),
        "LAB007-E062"
    );
}
#[test]
fn sequence_isolation_bounds_and_empty_storage_are_not_elements() {
    let mut u = universe();
    let id = u.establish(64, 16, 8, Origin::Internal).unwrap();
    let p = u.pointer(&id, 64, RawRead, Restriction::Read).unwrap();
    let s = u.establish_sequence(&p, layout(4, 4), 4).unwrap();
    let q = u.move_elements(&s, 1).unwrap();
    assert_eq!(
        u.derive_with_address(&s, 68).unwrap().logical_position(),
        Some(1)
    );
    assert_eq!(
        u.derive_with_address(&s, 65).unwrap_err().code(),
        "LAB007-E067"
    );
    assert_eq!(
        u.numerical_prerequisites(&q, layout(8, 4))
            .unwrap_err()
            .code(),
        "LAB007-E056"
    );
    let narrowed = u
        .derive(&s, Range::new(64, 68).unwrap(), 64, Restriction::Read)
        .unwrap();
    assert_eq!(
        u.move_elements(&narrowed, 2).unwrap_err().code(),
        "LAB007-E056"
    );
    let mut v = universe();
    let foreign = v.establish(64, 16, 8, Origin::Internal).unwrap();
    let fp = v.pointer(&foreign, 64, RawRead, Restriction::Read).unwrap();
    let fs = v.establish_sequence(&fp, layout(4, 4), 4).unwrap();
    assert_eq!(u.distance(&s, &fs).unwrap_err().code(), "LAB007-E052");
    let empty = u.establish(96, 0, 1, Origin::Internal).unwrap();
    let ep = u.pointer(&empty, 96, RawRead, Restriction::Read).unwrap();
    assert_eq!(
        u.numerical_prerequisites(&ep, layout(0, 1))
            .unwrap_err()
            .code(),
        "LAB007-E060"
    );
    let zs = u.establish_sequence(&ep, layout(0, 1), 3).unwrap();
    assert!(u.numerical_prerequisites(&zs, layout(0, 1)).is_ok());
}
#[test]
fn transient_invalidity_never_becomes_representation_niche() {
    let t = target();
    let before = null_niche(&t, ReadReference).unwrap();
    assert!(before.is_some());
    assert!(null_niche(&t, RawRead).unwrap().is_none());
    let mut u = universe();
    let id = u.establish(64, 8, 8, Origin::Internal).unwrap();
    let p = u.pointer(&id, 64, RawRead, Restriction::Read).unwrap();
    u.end(&id).unwrap();
    assert!(u.numerical_prerequisites(&p, layout(1, 1)).is_err());
    assert_eq!(null_niche(&t, ReadReference).unwrap(), before);
    assert!(null_niche(&t, RawRead).unwrap().is_none());
    let c = context();
    let r = registry(&c);
    let a = resolver(&r, &t, SumPolicy::NicheAware)
        .analyze(&nominal(
            "Opt",
            vec![pointer(ReadReference, Type::Primitive(Never))],
        ))
        .unwrap();
    let Representation::Sum(s) = a.root().representation() else {
        panic!()
    };
    assert_eq!(
        s.variants()[1].inhabitedness(),
        InhabitednessEvidence::Unknown
    );
}

#[test]
fn independent_function_facts_and_configuration_failures_preserve_causes() {
    let mut cfg = target().complete_configuration();
    cfg.pointers.function = cernic_lab::representation::layout::Layout {
        size: 16,
        alignment: 16,
    };
    cfg.pointers.supported = [false, true, true, false];
    cfg.storage.max_object_extent = 64;
    cfg.storage.max_alignment = 32;
    let t = cfg.clone().validate().unwrap();
    assert_eq!(t.complete_configuration(), cfg);
    assert_eq!(function_pointer_layout(&t).unwrap().size(), 16);
    assert_eq!(pointer_layout(&t, RawRead).unwrap().size(), 8);
    let mut invalid = cfg;
    invalid.storage.max_alignment = 8;
    assert!(matches!(
        invalid.validate(),
        Err(PointerError::TargetLayout {
            field: "function",
            ..
        })
    ));
    let mut invalid = TargetConfig::lab_le32()
        .validate()
        .unwrap()
        .complete_configuration();
    invalid.pointers.encoding = Some(WordEncoding { null: u64::MAX });
    assert_eq!(invalid.validate().unwrap_err().code(), "LAB007-E046");
}
