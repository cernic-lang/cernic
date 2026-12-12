use cernic_lab::representation::{aggregate::*, pointer::*, target::*};
use cernic_lab::{Primitive::*, *};
fn ptr(t: Type) -> Type {
    Type::Pointer {
        kind: PointerKind::RawRead,
        referent: Box::new(t),
    }
}
fn nom(s: &str) -> Type {
    Type::Nominal(s.into(), vec![])
}
fn setup() -> Context {
    let mut c = Context::default();
    for n in ["Node", "Bad", "Generic", "Opt", "Maybe"] {
        c.declare(
            n.into(),
            Declaration::Nominal {
                parameters: if matches!(n, "Generic" | "Opt") {
                    vec![Parameter::Type]
                } else {
                    vec![]
                },
            },
        )
        .unwrap();
    }
    c
}
fn field(name: &str, ty: FieldTypeExpr) -> FieldDefinition {
    FieldDefinition {
        name: name.into(),
        ty,
    }
}
#[test]
fn thin_views_and_recursive_nodes_have_independent_layouts() {
    let c = setup();
    let mut r = StructRegistry::new(&c);
    r.insert(StructDefinition {
        declaration: "Node".into(),
        fields: vec![
            field("value", FieldTypeExpr::Concrete(Type::Primitive(U32))),
            field("next", FieldTypeExpr::Concrete(ptr(nom("Node")))),
        ],
    })
    .unwrap();
    r.insert(StructDefinition {
        declaration: "Bad".into(),
        fields: vec![field("next", FieldTypeExpr::Concrete(nom("Bad")))],
    })
    .unwrap();
    for (t, ps, vs, ns) in [
        (TargetConfig::lab_le32().validate().unwrap(), 4, 8, 8),
        (TargetConfig::lab_le64().validate().unwrap(), 8, 16, 16),
        (TargetConfig::lab_be64().validate().unwrap(), 8, 16, 16),
        (
            CompleteTargetConfig::lab_wide64().validate().unwrap(),
            16,
            32,
            32,
        ),
    ] {
        let q = Resolver::new(
            &r,
            &t,
            PlacementPolicy::DeclarationOrder,
            AnalysisLimits::default(),
        )
        .unwrap();
        for referent in [
            Type::Primitive(Never),
            nom("Bad"),
            nom("Node"),
            Type::Array(Box::new(Type::Primitive(U64)), u64::MAX),
        ] {
            let a = q.analyze(&ptr(referent)).unwrap();
            assert_eq!(a.root().layout().size(), ps);
            assert_eq!(a.node_count(), 1);
        }
        let a = q
            .analyze(&Type::SequenceView {
                kind: ViewKind::Read,
                element: Box::new(nom("Bad")),
            })
            .unwrap();
        assert_eq!(a.root().layout().size(), vs);
        if let Representation::SequenceView { placement, .. } = a.root().representation() {
            assert_eq!(placement.field(1).unwrap().offset(), ps);
        } else {
            panic!()
        }
        assert_eq!(q.analyze(&nom("Node")).unwrap().root().layout().size(), ns);
        assert_eq!(q.analyze(&nom("Bad")).unwrap_err().code(), "LAB007-E027");
        assert_eq!(
            q.analyze(&ptr(nom("missing"))).unwrap_err().code(),
            "LAB001-E001"
        );
        assert_eq!(
            q.analyze(&ptr(nom("Generic"))).unwrap_err().code(),
            "LAB001-E004"
        );
    }
}
#[test]
fn pointer_generic_substitution_and_optional_indirection() {
    let c = setup();
    let mut r = StructRegistry::new(&c);
    r.insert(StructDefinition {
        declaration: "Generic".into(),
        fields: vec![
            field(
                "p",
                FieldTypeExpr::Pointer {
                    kind: PointerKind::MutableReference,
                    referent: Box::new(FieldTypeExpr::TypeParameter(0)),
                },
            ),
            field(
                "v",
                FieldTypeExpr::SequenceView {
                    kind: ViewKind::Mutable,
                    element: Box::new(FieldTypeExpr::TypeParameter(0)),
                },
            ),
        ],
    })
    .unwrap();
    r.insert_enum(EnumDefinition {
        declaration: "Opt".into(),
        variants: vec![
            VariantDefinition {
                name: "None".into(),
                payload: VariantPayload::Empty,
            },
            VariantDefinition {
                name: "Some".into(),
                payload: VariantPayload::Positional(vec![FieldTypeExpr::TypeParameter(0)]),
            },
        ],
    })
    .unwrap();
    r.insert(StructDefinition {
        declaration: "Maybe".into(),
        fields: vec![field(
            "next",
            FieldTypeExpr::Concrete(Type::Nominal(
                "Opt".into(),
                vec![Argument::Type(ptr(nom("Maybe")))],
            )),
        )],
    })
    .unwrap();
    r.insert(StructDefinition {
        declaration: "Bad".into(),
        fields: vec![field(
            "next",
            FieldTypeExpr::Concrete(Type::Nominal(
                "Opt".into(),
                vec![Argument::Type(nom("Bad"))],
            )),
        )],
    })
    .unwrap();
    let t = TargetConfig::lab_le64().validate().unwrap();
    let q = Resolver::new(
        &r,
        &t,
        PlacementPolicy::DeclarationOrder,
        AnalysisLimits::default(),
    )
    .unwrap();
    assert_eq!(
        q.analyze(&Type::Nominal(
            "Generic".into(),
            vec![Argument::Type(Type::Primitive(Never))]
        ))
        .unwrap()
        .root()
        .layout()
        .size(),
        24
    );
    assert_eq!(q.analyze(&nom("Maybe")).unwrap().root().layout().size(), 16);
    assert_eq!(q.analyze(&nom("Bad")).unwrap_err().code(), "LAB007-E027");
}
