use cernic_lab::representation::{layout::Layout, pointer::*, target::*};
use cernic_lab::{inspection::TypeView, *};
fn p(k: PointerKind, t: Type) -> Type {
    Type::Pointer {
        kind: k,
        referent: Box::new(t),
    }
}
#[test]
fn structural_categories_aliases_referents_and_bounds() {
    let mut c = Context::default();
    c.declare(
        "Byte".into(),
        Declaration::Alias(Type::Primitive(Primitive::U8)),
    )
    .unwrap();
    let kinds = [
        PointerKind::ReadReference,
        PointerKind::MutableReference,
        PointerKind::RawRead,
        PointerKind::RawMutable,
    ];
    for a in kinds {
        for b in kinds {
            assert_eq!(
                c.identical(
                    &p(a, Type::Alias("Byte".into())),
                    &p(b, Type::Primitive(Primitive::U8))
                )
                .unwrap(),
                a == b
            );
        }
    }
    assert!(!c
        .identical(
            &p(
                kinds[0],
                Type::Array(Box::new(Type::Primitive(Primitive::U8)), 4)
            ),
            &p(kinds[0], Type::Primitive(Primitive::U8))
        )
        .unwrap());
    let view = Type::SequenceView {
        kind: ViewKind::Read,
        element: Box::new(Type::Alias("Byte".into())),
    };
    assert!(matches!(
        c.canonicalize(&view).unwrap().inspect().view(),
        TypeView::SequenceView {
            kind: ViewKind::Read,
            ..
        }
    ));
    assert!(!c
        .identical(
            &view,
            &Type::SequenceView {
                kind: ViewKind::Mutable,
                element: Box::new(Type::Primitive(Primitive::U8))
            }
        )
        .unwrap());
    assert_eq!(
        c.canonicalize(&p(kinds[0], Type::Nominal("Unknown".into(), vec![])))
            .unwrap_err()
            .code(),
        "LAB001-E001"
    );
    assert!(c
        .canonicalize_with_limits(
            &view,
            Limits {
                max_depth: 0,
                max_nodes: 10
            }
        )
        .is_err());
    assert!(c
        .canonicalize_with_limits(
            &view,
            Limits {
                max_depth: 10,
                max_nodes: 1
            }
        )
        .is_err());
}
#[test]
fn complete_target_roundtrip_and_independent_facts() {
    for t in [
        TargetConfig::lab_le32().validate().unwrap(),
        TargetConfig::lab_le64().validate().unwrap(),
        TargetConfig::lab_be64().validate().unwrap(),
        CompleteTargetConfig::lab_wide64().validate().unwrap(),
    ] {
        let t = t
            .with_storage_limits(StorageLimitsConfig {
                max_object_extent: 1024,
                max_alignment: 256,
            })
            .unwrap();
        assert_eq!(t.complete_configuration().validate().unwrap(), t);
        assert_eq!(t.layout_limits().max_object_extent(), 1024);
    }
    let t = CompleteTargetConfig::lab_wide64().validate().unwrap();
    assert_eq!(pointer_layout(&t, PointerKind::RawRead).unwrap().size(), 16);
    assert_eq!(function_pointer_layout(&t).unwrap().size(), 8);
    assert_eq!(t.platform_bits(), 64);
    assert!(t.pointer_configuration().encoding.is_none());
    let mut cfg = t.complete_configuration();
    cfg.pointers.data = Layout {
        size: 0,
        alignment: 1,
    };
    assert_eq!(cfg.validate().unwrap_err().code(), "LAB007-E046");
    let mut cfg = t.complete_configuration();
    cfg.pointers.address_bits = 0;
    assert_eq!(cfg.validate().unwrap_err().code(), "LAB007-E046");
    let mut cfg = t.complete_configuration();
    cfg.pointers.encoding = Some(WordEncoding { null: 1 });
    assert_eq!(cfg.validate().unwrap_err().code(), "LAB007-E046");
    let mut cfg = t.complete_configuration();
    cfg.pointers.supported[0] = false;
    assert_eq!(
        pointer_layout(&cfg.validate().unwrap(), PointerKind::ReadReference)
            .unwrap_err()
            .code(),
        "LAB007-E047"
    );
}
