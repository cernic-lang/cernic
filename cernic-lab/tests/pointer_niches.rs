use cernic_lab::representation::{
    aggregate::*, capability, pointer::*, target::*, Capability, CapabilityResult,
};
use cernic_lab::{PointerKind::*, Primitive::*, *};
fn ptr(k: PointerKind) -> Type {
    Type::Pointer {
        kind: k,
        referent: Box::new(Type::Primitive(U32)),
    }
}
fn nom(s: &str, t: Type) -> Type {
    Type::Nominal(s.into(), vec![Argument::Type(t)])
}
fn ctx() -> Context {
    let mut c = Context::default();
    for n in ["Opt", "Rev", "Three", "One", "UnitResult"] {
        c.declare(
            n.into(),
            Declaration::Nominal {
                parameters: vec![Parameter::Type],
            },
        )
        .unwrap();
    }
    c
}
fn registry(c: &Context) -> StructRegistry<'_> {
    let mut r = StructRegistry::new(c);
    for n in ["Opt", "Rev", "Three", "One", "UnitResult"] {
        let none = VariantDefinition {
            name: "None".into(),
            payload: if n == "UnitResult" {
                VariantPayload::Positional(vec![FieldTypeExpr::Concrete(Type::Primitive(Unit))])
            } else {
                VariantPayload::Empty
            },
        };
        let some = VariantDefinition {
            name: "Some".into(),
            payload: VariantPayload::Positional(vec![FieldTypeExpr::TypeParameter(0)]),
        };
        let variants = match n {
            "Rev" => vec![some, none],
            "Three" => vec![
                none,
                some,
                VariantDefinition {
                    name: "Other".into(),
                    payload: VariantPayload::Empty,
                },
            ],
            "One" => vec![some],
            _ => vec![none, some],
        };
        r.insert_enum(EnumDefinition {
            declaration: n.into(),
            variants,
        })
        .unwrap();
    }
    r
}
fn analyze(r: &StructRegistry<'_>, t: &Target, ty: &Type, p: SumPolicy) -> Analysis {
    Resolver::new(
        r,
        t,
        PlacementPolicy::DeclarationOrder,
        AnalysisLimits::default(),
    )
    .unwrap()
    .with_sum_policy(p)
    .analyze(ty)
    .unwrap()
}
fn input(bits: u64) -> EncodingInput {
    EncodingInput {
        scalar: Some(bits),
        ..Default::default()
    }
}
fn sum(a: &Analysis) -> &SumRepresentation {
    if let Representation::Sum(s) = a.root().representation() {
        s
    } else {
        panic!()
    }
}
#[test]
fn reference_niches_nullable_raw_fallback_and_nested_consumption() {
    let c = ctx();
    let r = registry(&c);
    let t = TargetConfig::lab_le64().validate().unwrap();
    for (ty, explicit, niche) in [
        (ptr(ReadReference), 8, 8),
        (nom("Opt", ptr(ReadReference)), 16, 8),
        (nom("Opt", ptr(RawRead)), 16, 16),
        (nom("UnitResult", ptr(MutableReference)), 16, 8),
        (nom("Opt", nom("Opt", ptr(ReadReference))), 24, 16),
    ] {
        assert_eq!(
            analyze(&r, &t, &ty, SumPolicy::Explicit)
                .root()
                .layout()
                .size(),
            explicit
        );
        assert_eq!(
            analyze(&r, &t, &ty, SumPolicy::NicheAware)
                .root()
                .layout()
                .size(),
            niche
        );
    }
    for (name, none, some) in [("Opt", 0, 1), ("Rev", 1, 0)] {
        let a = analyze(
            &r,
            &t,
            &nom(name, ptr(ReadReference)),
            SumPolicy::NicheAware,
        );
        assert_eq!(a.interpret(&input(0)).unwrap().variants, vec![none]);
        let carrier = a.interpret(&input(64)).unwrap();
        assert_eq!(carrier.variants, vec![some]);
        assert_eq!(
            carrier.evidence,
            InterpretationEvidence::AdditionalValidationRequired
        );
        if let SumEncoding::Niche { remaining, .. } = sum(&a).encoding() {
            assert_eq!(remaining.capacity(), 0);
            assert!(matches!(
                remaining,
                NicheEvidence::PointerNull {
                    available: false,
                    ..
                }
            ));
            assert!(remaining.ranges().is_empty());
        } else {
            panic!()
        }
    }
    assert!(matches!(
        sum(&analyze(
            &r,
            &t,
            &nom("Three", ptr(ReadReference)),
            SumPolicy::NicheAware
        ))
        .encoding(),
        SumEncoding::Explicit { fallback: true, .. }
    ));
    let inner = analyze(
        &r,
        &t,
        &nom("Opt", ptr(ReadReference)),
        SumPolicy::NicheAware,
    );
    let outer = analyze(
        &r,
        &t,
        &nom("Opt", nom("Opt", ptr(ReadReference))),
        SumPolicy::NicheAware,
    );
    assert!(matches!(
        sum(&outer).encoding(),
        SumEncoding::Explicit { fallback: true, .. }
    ));
    let i = EncodingInput {
        tag: Some(1),
        payload: Some(Box::new(input(0))),
        ..Default::default()
    };
    assert_eq!(outer.interpret(&i).unwrap().variants, vec![1, 0]);
    assert_eq!(inner.interpret(&input(0)).unwrap().variants, vec![0]);
}
#[test]
fn target_specific_null_wide_encoding_and_independent_parent_evidence() {
    let c = ctx();
    let r = registry(&c);
    for null in [0, 255, u64::MAX] {
        let mut cfg = TargetConfig::lab_le64()
            .validate()
            .unwrap()
            .complete_configuration();
        cfg.pointers.encoding = Some(WordEncoding { null });
        let t = cfg.validate().unwrap();
        let a = analyze(
            &r,
            &t,
            &nom("Opt", ptr(ReadReference)),
            SumPolicy::NicheAware,
        );
        let b = analyze(
            &r,
            &t,
            &nom("Rev", ptr(ReadReference)),
            SumPolicy::NicheAware,
        );
        assert_eq!(a.interpret(&input(null)).unwrap().variants, vec![0]);
        assert_eq!(b.interpret(&input(null)).unwrap().variants, vec![1]);
        assert_eq!(
            interpret_pointer(&t, ReadReference, null)
                .unwrap_err()
                .code(),
            "LAB007-E055"
        );
        assert_eq!(
            interpret_pointer(&t, RawRead, null).unwrap(),
            PointerEncodingEvidence::NullRaw
        );
        if null != 0 {
            assert_eq!(a.interpret(&input(0)).unwrap().variants, vec![1]);
        }
    }
    let t = CompleteTargetConfig::lab_wide64().validate().unwrap();
    let a = analyze(
        &r,
        &t,
        &nom("Opt", ptr(ReadReference)),
        SumPolicy::NicheAware,
    );
    assert!(matches!(
        sum(&a).encoding(),
        SumEncoding::Explicit { fallback: true, .. }
    ));
    assert_eq!(a.root().layout().size(), 32);
    assert_eq!(
        analyze(&r, &t, &ptr(ReadReference), SumPolicy::Explicit)
            .interpret(&input(64))
            .unwrap_err()
            .code(),
        "LAB007-E063"
    );
}
#[test]
fn niche_fit_under_limits_and_capabilities_remain_unsupported() {
    let c = ctx();
    let r = registry(&c);
    let t = TargetConfig::lab_le64()
        .validate()
        .unwrap()
        .with_storage_limits(StorageLimitsConfig {
            max_object_extent: 8,
            max_alignment: 8,
        })
        .unwrap();
    let ty = nom("Opt", ptr(ReadReference));
    assert!(Resolver::new(
        &r,
        &t,
        PlacementPolicy::DeclarationOrder,
        AnalysisLimits::default()
    )
    .unwrap()
    .analyze(&ty)
    .is_err());
    assert_eq!(
        analyze(&r, &t, &ty, SumPolicy::NicheAware)
            .root()
            .layout()
            .size(),
        8
    );
    for cap in [
        Capability::Copy,
        Capability::ArbitraryBitPattern,
        Capability::ZeroRepresentation,
    ] {
        assert!(matches!(
            capability(&c.canonicalize(&ptr(ReadReference)).unwrap(), &t, cap),
            CapabilityResult::Unsupported { .. }
        ));
    }
    let never = Type::Pointer {
        kind: ReadReference,
        referent: Box::new(Type::Primitive(Never)),
    };
    let a = analyze(&r, &t, &never, SumPolicy::Explicit);
    assert_eq!(a.root().layout().size(), 8);
    assert_eq!(
        a.interpret(&input(64)).unwrap().evidence,
        InterpretationEvidence::AdditionalValidationRequired
    );
}
