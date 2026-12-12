use cernic_lab::representation::{
    aggregate::*,
    capability,
    encoding::{self, ByteOrder},
    layout::{Layout, ValidatedLayout},
    target::{StorageLimitsConfig, Target, TargetConfig},
    validity::{self, RawRepresentation},
    Capability, CapabilityResult,
};
use cernic_lab::{Primitive::*, *};
use std::collections::BTreeMap;
fn p(p: Primitive) -> Type {
    Type::Primitive(p)
}
fn nominal(id: &str, args: Vec<Type>) -> Type {
    Type::Nominal(id.into(), args.into_iter().map(Argument::Type).collect())
}
fn concrete(t: Type) -> FieldTypeExpr {
    FieldTypeExpr::Concrete(t)
}
fn payload(t: Type) -> VariantPayload {
    VariantPayload::Positional(vec![concrete(t)])
}
fn variant(name: &str, payload: VariantPayload) -> VariantDefinition {
    VariantDefinition {
        name: name.into(),
        payload,
    }
}
fn en(id: &str, variants: Vec<VariantDefinition>) -> EnumDefinition {
    EnumDefinition {
        declaration: id.into(),
        variants,
    }
}
fn targets() -> [Target; 3] {
    [
        TargetConfig::lab_le32().validate().unwrap(),
        TargetConfig::lab_le64().validate().unwrap(),
        TargetConfig::lab_be64().validate().unwrap(),
    ]
}
fn context() -> Context {
    let mut c = Context::default();
    for id in [
        "E", "F", "Empty", "Struct", "Cycle", "Outer", "Inner", "Optional",
    ] {
        c.declare(id.into(), Declaration::Nominal { parameters: vec![] })
            .unwrap();
    }
    for (id, count) in [("Opt", 1), ("Res", 2), ("Expand", 1)] {
        c.declare(
            id.into(),
            Declaration::Nominal {
                parameters: vec![Parameter::Type; count],
            },
        )
        .unwrap();
    }
    c.declare("AliasNever".into(), Declaration::Alias(p(Never)))
        .unwrap();
    c
}
fn registry(c: &Context) -> StructRegistry<'_> {
    let mut r = StructRegistry::new(c);
    r.insert_enum(en(
        "Opt",
        vec![
            variant("None", VariantPayload::Empty),
            variant(
                "Some",
                VariantPayload::Positional(vec![FieldTypeExpr::TypeParameter(0)]),
            ),
        ],
    ))
    .unwrap();
    r.insert_enum(en(
        "Res",
        vec![
            variant(
                "Ok",
                VariantPayload::Positional(vec![FieldTypeExpr::TypeParameter(0)]),
            ),
            variant(
                "Err",
                VariantPayload::Positional(vec![FieldTypeExpr::TypeParameter(1)]),
            ),
        ],
    ))
    .unwrap();
    r.insert(StructDefinition {
        declaration: "Struct".into(),
        fields: vec![FieldDefinition {
            name: "value".into(),
            ty: concrete(p(Bool)),
        }],
    })
    .unwrap();
    r.insert(StructDefinition {
        declaration: "Empty".into(),
        fields: vec![],
    })
    .unwrap();
    r
}
fn run(r: &StructRegistry<'_>, t: &Target, policy: SumPolicy, ty: &Type) -> Result<Analysis> {
    Resolver::new(
        r,
        t,
        PlacementPolicy::DeclarationOrder,
        AnalysisLimits::default(),
    )?
    .with_sum_policy(policy)
    .analyze(ty)
}
fn sum(a: &Analysis) -> &SumRepresentation {
    let Representation::Sum(s) = a.root().representation() else {
        panic!("sum expected")
    };
    s
}
fn input(bits: u64) -> EncodingInput {
    EncodingInput {
        scalar: Some(bits),
        ..Default::default()
    }
}
fn raw(s: u64, a: u64) -> ValidatedLayout {
    ValidatedLayout::try_from(Layout {
        size: s,
        alignment: a,
    })
    .unwrap()
}
fn canonical(p: Primitive) -> CanonicalType {
    Context::default()
        .canonicalize(&Type::Primitive(p))
        .unwrap()
}
fn niche_definition(n: usize) -> EnumDefinition {
    let mut v = vec![variant("Carrier", payload(p(Bool)))];
    for i in 0..n {
        v.push(variant(&format!("V{i}"), VariantPayload::Empty));
    }
    en("E", v)
}
fn strategy(a: &Analysis) -> &'static str {
    match sum(a).encoding() {
        SumEncoding::Explicit { fallback: true, .. } => "fallback",
        SumEncoding::Explicit { .. } => "explicit",
        SumEncoding::Single { .. } => "single",
        SumEncoding::Niche { .. } => "niche",
    }
}
#[test]
fn explicit_fixtures_targets_and_tag_bytes() {
    let c = context();
    let r = registry(&c);
    let ts = targets();
    for (index, t) in ts.iter().enumerate() {
        for (ty, size, align, offset) in [
            (nominal("Opt", vec![p(Bool)]), 2, 1, 1),
            (nominal("Opt", vec![p(Char)]), 8, 4, 4),
            (nominal("Opt", vec![p(U32)]), 8, 4, 4),
            (
                nominal("Opt", vec![p(U64)]),
                if index == 0 { 12 } else { 16 },
                if index == 0 { 4 } else { 8 },
                if index == 0 { 4 } else { 8 },
            ),
            (nominal("Opt", vec![p(Unit)]), 1, 1, 1),
            (
                nominal("Res", vec![p(U64), p(U32)]),
                if index == 0 { 12 } else { 16 },
                if index == 0 { 4 } else { 8 },
                if index == 0 { 4 } else { 8 },
            ),
        ] {
            let a = run(&r, t, SumPolicy::Explicit, &ty).unwrap();
            assert_eq!(a.root().layout(), raw(size, align));
            let SumEncoding::Explicit {
                physical, mapping, ..
            } = sum(&a).encoding()
            else {
                panic!()
            };
            assert_eq!(mapping, &[0, 1]);
            assert_eq!(physical.payload_offset, offset);
            assert_eq!(physical.tag_layout, raw(1, 1));
            assert_eq!(sum(&a).decode_tag(1).unwrap(), 1);
            assert_eq!(sum(&a).encode_variant(0).unwrap(), 0);
            assert!(sum(&a).decode_tag(2).is_err());
        }
    }
    let t = &ts[1];
    let l = explicit_layout(&[raw(12, 4), raw(8, 8)], t).unwrap();
    assert_eq!(l.payload_layout, raw(16, 8));
    assert_eq!(l.payload_offset, 8);
    assert_eq!(l.layout, raw(24, 8));
    for (count, tag, size) in [(2, U8, 1), (3, U8, 1), (256, U8, 1), (257, U16, 2)] {
        let mut r = registry(&c);
        r.insert_enum(en(
            "E",
            (0..count)
                .map(|i| variant(&format!("V{i}"), VariantPayload::Empty))
                .collect(),
        ))
        .unwrap();
        let a = run(&r, t, SumPolicy::Explicit, &nominal("E", vec![])).unwrap();
        assert_eq!(a.root().layout(), raw(size, size));
        let SumEncoding::Explicit { physical, .. } = sum(&a).encoding() else {
            panic!()
        };
        assert_eq!(physical.tag, tag);
    }
    for (count, tag) in [
        (0, None),
        (1, None),
        (256, Some(U8)),
        (257, Some(U16)),
        (65536, Some(U16)),
        (65537, Some(U32)),
        (4294967296, Some(U32)),
        (4294967297, Some(U64)),
        (u64::MAX, Some(U64)),
    ] {
        assert_eq!(select_tag(count), tag);
    }
    for t in &ts {
        for order in [ByteOrder::Native, ByteOrder::Little, ByteOrder::Big] {
            let bytes =
                encoding::encode(&canonical(U16), t, RawRepresentation::Bits(0x1234), order)
                    .unwrap();
            assert_eq!(
                encoding::decode(&canonical(U16), t, &bytes, order).unwrap(),
                RawRepresentation::Bits(0x1234)
            );
        }
        assert_eq!(
            encoding::encode(
                &canonical(U16),
                t,
                RawRepresentation::Bits(0x1234),
                ByteOrder::Big
            )
            .unwrap(),
            [0x12, 0x34]
        );
    }
}
#[test]
fn definitions_inhabitedness_and_omission() {
    let c = context();
    let mut r = registry(&c);
    let ts = targets();
    let t = &ts[1];
    assert!(r.insert_enum(en("Struct", vec![])).is_err());
    r.insert_enum(en("E", vec![])).unwrap();
    assert!(r
        .insert(StructDefinition {
            declaration: "E".into(),
            fields: vec![]
        })
        .is_err());
    assert_eq!(
        run(&r, t, SumPolicy::Explicit, &nominal("E", vec![]))
            .unwrap_err()
            .code(),
        "LAB007-E040"
    );
    assert_eq!(
        r.insert_enum(en(
            "F",
            vec![
                variant("a", VariantPayload::Empty),
                variant("a", VariantPayload::Empty)
            ]
        ))
        .unwrap_err()
        .code(),
        "LAB007-E035"
    );
    assert_eq!(
        r.insert_enum(en(
            "F",
            vec![variant(
                "dead",
                VariantPayload::Positional(vec![
                    concrete(p(Never)),
                    FieldTypeExpr::TypeParameter(99)
                ])
            )]
        ))
        .unwrap_err()
        .code(),
        "LAB007-E023"
    );
    r.insert_enum(en(
        "F",
        vec![
            variant("First", VariantPayload::Empty),
            variant(
                "Impossible",
                VariantPayload::Named(vec![FieldDefinition {
                    name: "never".into(),
                    ty: concrete(Type::Alias("AliasNever".into())),
                }]),
            ),
            variant("Last", VariantPayload::Empty),
        ],
    ))
    .unwrap();
    let a = run(&r, t, SumPolicy::Explicit, &nominal("F", vec![])).unwrap();
    assert_eq!(sum(&a).decode_tag(1).unwrap(), 2);
    assert_eq!(
        sum(&a).variants()[1].inhabitedness(),
        InhabitednessEvidence::ProvenUninhabited
    );
    assert_eq!(sum(&a).encode_variant(1).unwrap_err().code(), "LAB007-E039");
    assert_eq!(sum(&a).encode_variant(5).unwrap_err().code(), "LAB007-E038");
    for (ty, size, align) in [
        (nominal("Opt", vec![p(Never)]), 0, 1),
        (nominal("Res", vec![p(U32), p(Never)]), 4, 4),
        (nominal("Res", vec![p(Never), p(U64)]), 8, 8),
    ] {
        let a = run(&r, t, SumPolicy::NicheAware, &ty).unwrap();
        assert_eq!(a.root().layout(), raw(size, align));
        assert_eq!(strategy(&a), "single");
        assert!(sum(&a).decode_tag(0).is_err());
        assert_ne!(a.root().identity(), &canonical(U32));
    }
    assert_eq!(
        run(
            &r,
            t,
            SumPolicy::Explicit,
            &nominal("Res", vec![p(Never), p(Never)])
        )
        .unwrap_err()
        .code(),
        "LAB007-E040"
    );
    assert_eq!(
        run(&r, t, SumPolicy::Explicit, &p(Never))
            .unwrap_err()
            .code(),
        "LAB007-E005"
    );
}
#[test]
fn niches_validity_capacity_and_fallback() {
    let c = context();
    let r = registry(&c);
    let ts = targets();
    let t = &ts[1];
    let b = scalar_niches(&canonical(Bool), t).unwrap().unwrap();
    assert_eq!(
        b.ranges(),
        &[ScalarRange {
            first: 2,
            last: 255
        }]
    );
    assert_eq!(b.capacity(), 254);
    let ch = scalar_niches(&canonical(Char), t).unwrap().unwrap();
    assert_eq!(ch.capacity(), 4293855232);
    assert_eq!(
        ch.ranges(),
        &[
            ScalarRange {
                first: 0xd800,
                last: 0xdfff
            },
            ScalarRange {
                first: 0x110000,
                last: 0xffffffff
            }
        ]
    );
    let (_, rem) = ch.allocate(2048).unwrap().unwrap();
    assert_eq!(rem.ranges()[0].first, 0x110000);
    assert_eq!(ch.capacity(), 4293855232);
    assert_eq!(ch.allocate(2049).unwrap().unwrap().0[2048], 0x110000);
    for p in [
        U8, U16, U32, U64, I8, I16, I32, I64, Usize, Isize, F32, F64, Unit, Never,
    ] {
        assert!(scalar_niches(&canonical(p), t).unwrap().is_none());
    }
    for (ty, size, s) in [
        (nominal("Opt", vec![p(Bool)]), 1, "niche"),
        (nominal("Opt", vec![p(Char)]), 4, "niche"),
        (nominal("Opt", vec![p(U32)]), 8, "fallback"),
        (nominal("Opt", vec![p(F32)]), 8, "fallback"),
        (nominal("Res", vec![p(Bool), p(Unit)]), 1, "niche"),
        (nominal("Res", vec![p(Unit), p(Bool)]), 1, "niche"),
        (nominal("Res", vec![p(Bool), p(Char)]), 8, "fallback"),
        (
            nominal("Opt", vec![nominal("Struct", vec![])]),
            2,
            "fallback",
        ),
        (
            nominal("Res", vec![p(Bool), nominal("Empty", vec![])]),
            2,
            "fallback",
        ),
    ] {
        let a = run(&r, t, SumPolicy::NicheAware, &ty).unwrap();
        assert_eq!(strategy(&a), s);
        assert_eq!(a.root().layout().size(), size);
        for cap in [
            Capability::Copy,
            Capability::ArbitraryBitPattern,
            Capability::ZeroRepresentation,
        ] {
            assert!(matches!(
                capability(a.root().identity(), t, cap),
                CapabilityResult::Unsupported { .. }
            ));
        }
    }
    for (count, remaining, expected) in [(253, 1, "niche"), (254, 0, "niche"), (255, 0, "fallback")]
    {
        let mut r = registry(&c);
        r.insert_enum(niche_definition(count)).unwrap();
        let a = run(&r, t, SumPolicy::NicheAware, &nominal("E", vec![])).unwrap();
        assert_eq!(strategy(&a), expected);
        if let SumEncoding::Niche { remaining: n, .. } = sum(&a).encoding() {
            assert_eq!(n.capacity(), remaining);
        }
    }
    assert!(b.allocate(255).unwrap().is_none());
    assert_eq!(b.capacity(), 254);
    assert!(b.allocate(100001).is_err());
}
#[test]
fn nested_interpretation_and_restricted_evidence() {
    let c = context();
    let r = registry(&c);
    let ts = targets();
    let t = &ts[1];
    let ty = nominal("Opt", vec![nominal("Opt", vec![p(Bool)])]);
    let a = run(&r, t, SumPolicy::NicheAware, &ty).unwrap();
    assert_eq!(a.root().layout(), raw(1, 1));
    for (bits, path) in [
        (0, vec![1, 1]),
        (1, vec![1, 1]),
        (2, vec![1, 0]),
        (3, vec![0]),
    ] {
        assert_eq!(a.interpret(&input(bits)).unwrap().variants, path);
    }
    assert!(a.interpret(&input(4)).is_err());
    assert!(a.interpret(&input(256)).is_err());
    let inner = run(&r, t, SumPolicy::NicheAware, &nominal("Opt", vec![p(Bool)])).unwrap();
    let SumEncoding::Niche { remaining, .. } = sum(&inner).encoding() else {
        panic!()
    };
    assert_eq!(remaining.ranges()[0].first, 3);
    let first = remaining.allocate(1).unwrap().unwrap();
    let second = remaining.allocate(2).unwrap().unwrap();
    assert_eq!(first.0, vec![3]);
    assert_eq!(second.0, vec![3, 4]);
    assert_eq!(remaining.ranges()[0].first, 3);
    for (p, bits, valid) in [
        (Bool, 1, true),
        (Bool, 7, false),
        (Char, 0xd800, false),
        (U32, 0xffffffff, true),
    ] {
        let a = run(
            &r,
            t,
            SumPolicy::Explicit,
            &nominal("Opt", vec![Type::Primitive(p)]),
        )
        .unwrap();
        let inp = EncodingInput {
            tag: Some(1),
            scalar: Some(bits),
            payload: None,
        };
        assert_eq!(a.interpret(&inp).is_ok(), valid);
        assert!(a
            .interpret(&EncodingInput {
                tag: Some(1),
                ..Default::default()
            })
            .is_err());
        assert_eq!(
            a.interpret(&EncodingInput {
                tag: Some(0),
                scalar: Some(u64::MAX),
                payload: None
            })
            .unwrap()
            .evidence,
            InterpretationEvidence::NoPayloadRequired
        );
        assert!(a
            .interpret(&EncodingInput {
                tag: Some(99),
                ..Default::default()
            })
            .is_err());
    }
    let complex = run(
        &r,
        t,
        SumPolicy::Explicit,
        &nominal("Opt", vec![nominal("Struct", vec![])]),
    )
    .unwrap();
    assert_eq!(
        complex
            .interpret(&EncodingInput {
                tag: Some(1),
                scalar: Some(7),
                payload: None
            })
            .unwrap()
            .evidence,
        InterpretationEvidence::AdditionalValidationRequired
    );
    let limited = Resolver::new(
        &r,
        t,
        PlacementPolicy::DeclarationOrder,
        AnalysisLimits::default(),
    )
    .unwrap()
    .with_sum_policy(SumPolicy::NicheAware)
    .with_sum_limits(SumLimits {
        interpretation_work: 1,
        ..Default::default()
    })
    .unwrap()
    .analyze(&ty)
    .unwrap();
    assert_eq!(
        limited.interpret(&input(0)).unwrap_err().code(),
        "LAB007-E045"
    );
}
#[test]
fn payload_queries_padding_and_context() {
    let c = context();
    let mut r = registry(&c);
    let ts = targets();
    let t = &ts[1];
    r.insert_enum(en(
        "E",
        vec![
            variant("Empty", VariantPayload::Empty),
            variant(
                "Data",
                VariantPayload::Named(vec![
                    FieldDefinition {
                        name: "sequence".into(),
                        ty: concrete(p(U32)),
                    },
                    FieldDefinition {
                        name: "flags".into(),
                        ty: concrete(p(U8)),
                    },
                ]),
            ),
        ],
    ))
    .unwrap();
    let a = run(&r, t, SumPolicy::Explicit, &nominal("E", vec![])).unwrap();
    assert_eq!(a.root().layout(), raw(12, 4));
    let q = a
        .sum_query(&[
            SumQueryStep::Variant("Data".into()),
            SumQueryStep::Field("sequence".into()),
        ])
        .unwrap();
    assert_eq!(q.offset, 4);
    assert_eq!(q.layout, raw(4, 4));
    assert_eq!(
        a.sum_query(&[SumQueryStep::VariantPosition(1), SumQueryStep::Position(1)])
            .unwrap()
            .offset,
        8
    );
    assert!(a
        .sum_query(&[SumQueryStep::Field("sequence".into())])
        .is_err());
    assert!(a.sum_query(&[SumQueryStep::VariantPosition(9)]).is_err());
    assert!(a.sum_query(&[SumQueryStep::Variant("bad".into())]).is_err());
    let nested = Type::Tuple(vec![
        p(U64),
        nominal("Opt", vec![Type::Array(Box::new(p(U32)), 3)]),
    ]);
    let a = run(&r, t, SumPolicy::Explicit, &nested).unwrap();
    assert_eq!(
        a.sum_query(&[
            SumQueryStep::Position(1),
            SumQueryStep::Variant("Some".into()),
            SumQueryStep::Position(0),
            SumQueryStep::Element(2)
        ])
        .unwrap()
        .offset,
        20
    );
    let omitted = run(&r, t, SumPolicy::Explicit, &nominal("Opt", vec![p(Never)])).unwrap();
    assert_eq!(
        omitted
            .sum_query(&[SumQueryStep::VariantPosition(1)])
            .unwrap_err()
            .code(),
        "LAB007-E039"
    );
    let custom = t
        .clone()
        .with_storage_limits(StorageLimitsConfig {
            max_object_extent: 8,
            max_alignment: 8,
        })
        .unwrap();
    let mut deep = p(Bool);
    for _ in 0..9 {
        deep = nominal("Opt", vec![deep]);
    }
    assert_eq!(
        run(&r, &custom, SumPolicy::Explicit, &deep)
            .unwrap_err()
            .code(),
        "LAB007-E015"
    );
    assert_eq!(
        run(&r, &custom, SumPolicy::NicheAware, &deep)
            .unwrap()
            .root()
            .layout(),
        raw(1, 1)
    );
    assert!(run(
        &r,
        &custom,
        SumPolicy::NicheAware,
        &nominal("Opt", vec![p(U64)])
    )
    .is_err());
    let ty = nominal("Opt", vec![p(Char)]);
    let ex = run(&r, t, SumPolicy::Explicit, &ty).unwrap();
    let ni = run(&r, t, SumPolicy::NicheAware, &ty).unwrap();
    assert_eq!(ex.root().identity(), ni.root().identity());
    assert_eq!(ex.root().layout().size(), 8);
    assert_eq!(ni.root().layout().size(), 4);
}
#[test]
fn recursion_generics_limits_and_identity() {
    let c = context();
    let ts = targets();
    let t = &ts[1];
    for child in [
        nominal("Cycle", vec![]),
        Type::Array(Box::new(nominal("Cycle", vec![])), 0),
        Type::Array(Box::new(nominal("Cycle", vec![])), 2),
    ] {
        let mut r = registry(&c);
        r.insert_enum(en(
            "Cycle",
            vec![
                variant("Leaf", VariantPayload::Empty),
                variant("Recur", payload(child)),
            ],
        ))
        .unwrap();
        let resolver = Resolver::new(
            &r,
            t,
            PlacementPolicy::DeclarationOrder,
            AnalysisLimits::default(),
        )
        .unwrap();
        let e = resolver.analyze(&nominal("Cycle", vec![])).unwrap_err();
        assert_eq!(e.code(), "LAB007-E027");
        assert!(e
            .path
            .iter()
            .any(|p| matches!(p, Dependency::Variant { .. })));
        assert!(resolver.analyze(&p(U8)).is_ok());
    }
    let mut r = registry(&c);
    r.insert(StructDefinition {
        declaration: "Cycle".into(),
        fields: vec![FieldDefinition {
            name: "next".into(),
            ty: concrete(nominal("Opt", vec![nominal("Cycle", vec![])])),
        }],
    })
    .unwrap();
    assert_eq!(
        run(&r, t, SumPolicy::Explicit, &nominal("Cycle", vec![]))
            .unwrap_err()
            .code(),
        "LAB007-E027"
    );
    r.insert_enum(en(
        "Expand",
        vec![variant(
            "Next",
            VariantPayload::Positional(vec![FieldTypeExpr::Nominal {
                declaration: "Expand".into(),
                arguments: vec![FieldArgumentExpr::Type(FieldTypeExpr::Tuple(vec![
                    FieldTypeExpr::TypeParameter(0),
                    FieldTypeExpr::TypeParameter(0),
                ]))],
            }]),
        )],
    ))
    .unwrap();
    let e = run(&r, t, SumPolicy::Explicit, &nominal("Expand", vec![p(U8)])).unwrap_err();
    assert!(matches!(e.code(), "LAB007-E030" | "LAB001-E010"));
    let finite = run(
        &r,
        t,
        SumPolicy::Explicit,
        &nominal("Opt", vec![nominal("Opt", vec![p(U8)])]),
    )
    .unwrap();
    assert_eq!(finite.root().layout(), raw(3, 1));
    let repeated = run(
        &r,
        t,
        SumPolicy::NicheAware,
        &Type::Tuple(vec![nominal("Opt", vec![p(Bool)]); 2]),
    )
    .unwrap();
    assert_eq!(repeated.node_count(), 3);
    r.insert_enum(en("E", vec![variant("Only", payload(p(U8)))]))
        .unwrap();
    r.insert_enum(en("F", vec![variant("Only", payload(p(U8)))]))
        .unwrap();
    let e = run(&r, t, SumPolicy::Explicit, &nominal("E", vec![])).unwrap();
    let f = run(&r, t, SumPolicy::Explicit, &nominal("F", vec![])).unwrap();
    assert_eq!(e.root().layout(), f.root().layout());
    assert_ne!(e.root().identity(), f.root().identity());
    assert_ne!(e.root().identity(), &canonical(U8));
    assert!(run(&r, t, SumPolicy::Explicit, &nominal("Optional", vec![])).is_err());
    assert!(Resolver::new(
        &r,
        t,
        PlacementPolicy::DeclarationOrder,
        AnalysisLimits::default()
    )
    .unwrap()
    .with_sum_limits(SumLimits {
        variants: 0,
        ..Default::default()
    })
    .is_err());
    assert_eq!(
        Resolver::new(
            &r,
            t,
            PlacementPolicy::DeclarationOrder,
            AnalysisLimits::default()
        )
        .unwrap()
        .with_sum_limits(SumLimits {
            variants: 1,
            ..Default::default()
        })
        .unwrap()
        .analyze(&nominal("Opt", vec![p(Bool)]))
        .unwrap_err()
        .code(),
        "LAB007-E036"
    );
    assert_eq!(
        Resolver::new(
            &r,
            t,
            PlacementPolicy::DeclarationOrder,
            AnalysisLimits::default()
        )
        .unwrap()
        .with_sum_policy(SumPolicy::NicheAware)
        .with_sum_limits(SumLimits {
            intervals: 1,
            ..Default::default()
        })
        .unwrap()
        .analyze(&nominal("Opt", vec![p(Char)]))
        .unwrap_err()
        .code(),
        "LAB007-E042"
    );
}
fn oracle_layout(
    v: &[ValidatedLayout],
    t: &Target,
) -> std::result::Result<(u64, u64, u64, u64), &'static str> {
    let a = v.iter().map(|l| l.alignment() as u128).max().unwrap();
    let size = v.iter().map(|l| l.size() as u128).max().unwrap();
    for l in v {
        if l.alignment() > t.layout_limits().max_alignment() {
            return Err("LAB007-E011");
        }
        if l.size() > t.layout_limits().max_size() {
            return Err("LAB007-E014");
        }
        if l.size() > t.layout_limits().max_object_extent() {
            return Err("LAB007-E015");
        }
    }
    let shared = size.div_ceil(a) * a;
    if shared > u64::MAX as u128 {
        return Err("LAB007-E013");
    }
    if shared > t.layout_limits().max_size() as u128 {
        return Err("LAB007-E014");
    }
    if shared > t.layout_limits().max_object_extent() as u128 {
        return Err("LAB007-E015");
    }
    let offset = 1u128.div_ceil(a) * a;
    let total = (offset + shared).div_ceil(a) * a;
    if total > u64::MAX as u128 {
        return Err("LAB007-E013");
    }
    if total > t.layout_limits().max_size() as u128 {
        return Err("LAB007-E014");
    }
    if total > t.layout_limits().max_object_extent() as u128 {
        return Err("LAB007-E015");
    }
    Ok((total as u64, a as u64, offset as u64, shared as u64))
}
#[test]
fn exhaustive_explicit_layout_112320() {
    let fixtures = [
        raw(0, 1),
        raw(0, 8),
        raw(1, 1),
        raw(2, 2),
        raw(4, 4),
        raw(8, 4),
        raw(8, 8),
        raw(16, 16),
    ];
    let ts = targets();
    let mut cases = 0;
    for len in 2..=5 {
        for mut code in 0..8usize.pow(len) {
            let mut v = Vec::new();
            for _ in 0..len {
                v.push(fixtures[code % 8]);
                code /= 8;
            }
            for t in &ts {
                let expected = oracle_layout(&v, t).unwrap();
                let actual = explicit_layout(&v, t).unwrap();
                assert_eq!(
                    (
                        actual.layout.size(),
                        actual.layout.alignment(),
                        actual.payload_offset,
                        actual.payload_layout.size()
                    ),
                    expected
                );
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 112320);
    println!("EXHAUSTIVE layout {cases}");
}
#[test]
fn exhaustive_tags_65280() {
    let mut cases = 0;
    for count in 2..=256 {
        for bits in 0..256 {
            assert_eq!(decode_dense_tag(count, bits).is_ok(), bits < count);
            cases += 1;
        }
    }
    assert_eq!(cases, 65280);
    println!("EXHAUSTIVE tags {cases}");
}
#[test]
fn exhaustive_bool_niches_65024() {
    let c = context();
    let ts = targets();
    let mut cases = 0;
    for n in 1..=254 {
        let mut r = registry(&c);
        r.insert_enum(niche_definition(n)).unwrap();
        let a = run(&r, &ts[1], SumPolicy::NicheAware, &nominal("E", vec![])).unwrap();
        for bits in 0..256 {
            let result = a.interpret(&input(bits));
            if bits < 2 {
                let result = result.unwrap();
                assert_eq!(result.variants, vec![0]);
                assert_eq!(result.evidence, InterpretationEvidence::ValidScalarEncoding);
            } else if bits < (n + 2) as u64 {
                assert_eq!(result.unwrap().variants, vec![(bits - 1) as usize]);
            } else {
                assert_eq!(result.unwrap_err().code(), "LAB007-E037");
            }
            cases += 1;
        }
    }
    assert_eq!(cases, 65024);
    println!("EXHAUSTIVE bool {cases}");
}
#[test]
fn exhaustive_char_domain_1114112() {
    let c = context();
    let r = registry(&c);
    let ts = targets();
    let t = &ts[1];
    let a = run(&r, t, SumPolicy::NicheAware, &nominal("Opt", vec![p(Char)])).unwrap();
    let ch = canonical(Char);
    let mut valid = 0;
    for bits in 0..=0x10ffff {
        let expected = !(0xd800..=0xdfff).contains(&bits);
        assert_eq!(
            validity::validate(&ch, t, RawRepresentation::Bits(bits)).is_ok(),
            expected
        );
        let got = a.interpret(&input(bits));
        assert_eq!(got.is_ok(), expected || bits == 0xd800);
        if expected {
            valid += 1;
            assert_eq!(got.unwrap().variants, vec![1]);
        } else if bits == 0xd800 {
            assert_eq!(got.unwrap().variants, vec![0]);
        }
    }
    assert_eq!(valid, 1112064);
    for bits in [0x110000, 0xffffffff, 0x100000000] {
        assert!(a.interpret(&input(bits)).is_err());
    }
    println!("EXHAUSTIVE char 1114112");
}
struct Gen(u64);
impl Gen {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}
#[derive(Default)]
struct Stats {
    ok: usize,
    errors: BTreeMap<String, usize>,
    strategies: BTreeMap<String, usize>,
}
impl Stats {
    fn record<T>(&mut self, r: Result<T>, expected: Option<&str>) -> Option<T> {
        match (r, expected) {
            (Ok(v), None) => {
                self.ok += 1;
                Some(v)
            }
            (Err(e), Some(code)) => {
                assert_eq!(e.code(), code);
                *self.errors.entry(code.into()).or_default() += 1;
                None
            }
            (Err(e), None) => panic!("unexpected {e}"),
            (Ok(_), Some(c)) => panic!("expected {c}"),
        }
    }
    fn strategy(&mut self, a: &Analysis) {
        *self.strategies.entry(strategy(a).into()).or_default() += 1;
    }
    fn finish(self, name: &str, seed: u64, n: usize) {
        let failures: usize = self.errors.values().sum();
        assert_eq!(self.ok + failures, n);
        assert!(self.ok >= n / 10 && failures >= n / 10);
        println!(
            "GENERATED {name} seed={seed} cases={n} ok={} errors={:?} strategies={:?}",
            self.ok, self.errors, self.strategies
        );
    }
}
#[test]
fn generated_explicit_20000() {
    let seed = 0x704001;
    let mut g = Gen(seed);
    let mut s = Stats::default();
    let ts = targets();
    for i in 0..20000 {
        let t = &ts[(g.next() % 3) as usize];
        let v = if i % 4 == 0 {
            vec![raw(u64::MAX, 1), raw(0, 1)]
        } else {
            (0..2 + g.next() % 5)
                .map(|_| {
                    let a = 1 << (g.next() % 5);
                    raw((g.next() % 8) * a, a)
                })
                .collect()
        };
        let expected = oracle_layout(&v, t);
        let a = s.record(explicit_layout(&v, t), expected.as_ref().err().copied());
        if let Some(a) = a {
            let e = expected.unwrap();
            assert_eq!(
                (
                    a.layout.size(),
                    a.layout.alignment(),
                    a.payload_offset,
                    a.payload_layout.size()
                ),
                e
            );
        }
    }
    s.finish("explicit", seed, 20000);
}
#[test]
fn generated_tags_10000() {
    let seed = 0x704002;
    let mut g = Gen(seed);
    let mut s = Stats::default();
    for i in 0..10000 {
        let count =
            [2, 256, 257, 65536, 65537, 4294967296, 4294967297, u64::MAX][(g.next() % 8) as usize];
        let bits = if i % 3 == 0 { count } else { g.next() % count };
        let got = s.record(
            decode_dense_tag(count, bits),
            if bits >= count {
                Some("LAB007-E037")
            } else {
                None
            },
        );
        if let Some(v) = got {
            assert_eq!(v, bits);
        }
    }
    s.finish("tags", seed, 10000);
}
#[test]
fn generated_niches_20000() {
    let seed = 0x704003;
    let mut g = Gen(seed);
    let mut s = Stats::default();
    let c = context();
    let ts = targets();
    for i in 0..20000 {
        let mut r = registry(&c);
        let n = 1 + (g.next() % 8) as usize;
        r.insert_enum(niche_definition(n)).unwrap();
        let a = run(&r, &ts[1], SumPolicy::NicheAware, &nominal("E", vec![])).unwrap();
        s.strategy(&a);
        let bits = if i % 3 == 0 {
            255
        } else {
            g.next() % (n as u64 + 2)
        };
        let got = s.record(
            a.interpret(&input(bits)),
            if bits >= n as u64 + 2 {
                Some("LAB007-E037")
            } else {
                None
            },
        );
        if let Some(got) = got {
            assert_eq!(
                got.variants,
                vec![if bits < 2 { 0 } else { bits as usize - 1 }]
            );
        }
    }
    s.finish("niches", seed, 20000);
}
#[test]
fn generated_nested_10000() {
    let seed = 0x704004;
    let mut g = Gen(seed);
    let mut s = Stats::default();
    let c = context();
    let r = registry(&c);
    let ts = targets();
    for i in 0..10000 {
        let depth = 1 + (g.next() % 5) as usize;
        let mut ty = p(Bool);
        for _ in 0..depth {
            ty = nominal("Opt", vec![ty]);
        }
        let a = run(&r, &ts[1], SumPolicy::NicheAware, &ty).unwrap();
        s.strategy(&a);
        let bits = if i % 3 == 0 {
            255
        } else {
            g.next() % (depth as u64 + 2)
        };
        let got = s.record(
            a.interpret(&input(bits)),
            if bits > depth as u64 + 1 {
                Some("LAB007-E037")
            } else {
                None
            },
        );
        if let Some(got) = got {
            let expected = if bits < 2 {
                vec![1; depth]
            } else {
                let mut v = vec![1; depth - (bits as usize - 1)];
                v.push(0);
                v
            };
            assert_eq!(got.variants, expected);
            assert_eq!(a.root().layout(), raw(1, 1));
        }
    }
    s.finish("nested", seed, 10000);
}
#[test]
fn generated_generics_10000() {
    let seed = 0x704005;
    let mut g = Gen(seed);
    let mut s = Stats::default();
    let c = context();
    let r = registry(&c);
    let ts = targets();
    for i in 0..10000 {
        let policy = if g.next().is_multiple_of(2) {
            SumPolicy::Explicit
        } else {
            SumPolicy::NicheAware
        };
        let (ty, code, size) = match i % 5 {
            0 => (nominal("Opt", vec![]), Some("LAB001-E004"), 0),
            1 => (
                nominal("Res", vec![p(Never), p(Never)]),
                Some("LAB007-E040"),
                0,
            ),
            2 => (nominal("Opt", vec![p(Never)]), None, 0),
            3 => (
                nominal("Res", vec![p(Bool), p(Unit)]),
                None,
                if policy == SumPolicy::Explicit { 2 } else { 1 },
            ),
            _ => (nominal("Opt", vec![p(U32)]), None, 8),
        };
        if let Some(a) = s.record(run(&r, &ts[1], policy, &ty), code) {
            assert_eq!(a.root().layout().size(), size);
            assert_eq!(a.root().identity(), &c.canonicalize(&ty).unwrap());
            s.strategy(&a);
        }
    }
    s.finish("generics", seed, 10000);
}
#[test]
fn generated_dependencies_10000() {
    let seed = 0x704006;
    let mut g = Gen(seed);
    let mut s = Stats::default();
    let c = context();
    let mut r = registry(&c);
    r.insert_enum(en(
        "Cycle",
        vec![
            variant("Leaf", VariantPayload::Empty),
            variant("Recur", payload(nominal("Cycle", vec![]))),
        ],
    ))
    .unwrap();
    let ts = targets();
    for i in 0..10000 {
        let mut limits = AnalysisLimits::default();
        let (ty, code) = match i % 5 {
            0 => (nominal("Cycle", vec![]), Some("LAB007-E027")),
            1 => {
                limits.work = 1;
                (nominal("Opt", vec![p(U8)]), Some("LAB007-E029"))
            }
            2 => (nominal("Optional", vec![]), Some("LAB007-E020")),
            _ => (nominal("Opt", vec![p(U8)]), None),
        };
        let target = &ts[(g.next() % 3) as usize];
        let result = Resolver::new(&r, target, PlacementPolicy::DeclarationOrder, limits)
            .unwrap()
            .analyze(&ty);
        if let Some(a) = s.record(result, code) {
            assert_eq!(a.root().layout(), raw(2, 1));
            s.strategy(&a);
        }
    }
    s.finish("dependencies", seed, 10000);
}
#[test]
fn generated_queries_10000() {
    let seed = 0x704007;
    let mut g = Gen(seed);
    let mut s = Stats::default();
    let c = context();
    let r = registry(&c);
    let ts = targets();
    for i in 0..10000 {
        let t = &ts[(g.next() % 3) as usize];
        let policy = if g.next().is_multiple_of(2) {
            SumPolicy::Explicit
        } else {
            SumPolicy::NicheAware
        };
        let a = run(&r, t, policy, &nominal("Opt", vec![p(Char)])).unwrap();
        s.strategy(&a);
        let variant = if i % 3 == 0 { 9 } else { 1 };
        let result = a.sum_query(&[
            SumQueryStep::VariantPosition(variant),
            SumQueryStep::Position(0),
        ]);
        if let Some(q) = s.record(
            result,
            if variant == 9 {
                Some("LAB007-E038")
            } else {
                None
            },
        ) {
            assert_eq!(q.offset, if policy == SumPolicy::Explicit { 4 } else { 0 });
            assert_eq!(q.layout, raw(4, 4));
        }
    }
    s.finish("queries", seed, 10000);
}

#[test]
fn indirect_cycles_and_numerical_failures() {
    let c = context();
    let mut r = registry(&c);
    let ts = targets();
    let t = &ts[1];
    r.insert_enum(en(
        "E",
        vec![variant("Payload", payload(nominal("Outer", vec![])))],
    ))
    .unwrap();
    r.insert(StructDefinition {
        declaration: "Outer".into(),
        fields: vec![FieldDefinition {
            name: "e".into(),
            ty: concrete(nominal("E", vec![])),
        }],
    })
    .unwrap();
    assert_eq!(
        run(&r, t, SumPolicy::NicheAware, &nominal("E", vec![]))
            .unwrap_err()
            .code(),
        "LAB007-E027"
    );
    let unlimited = t
        .clone()
        .with_storage_limits(StorageLimitsConfig {
            max_object_extent: u64::MAX,
            max_alignment: 4096,
        })
        .unwrap();
    assert_eq!(
        explicit_layout(&[raw(u64::MAX, 1), raw(0, 1)], &unlimited)
            .unwrap_err()
            .code(),
        "LAB007-E013"
    );
    assert_eq!(
        decode_dense_tag(257, 65536).unwrap_err().code(),
        "LAB007-E037"
    );
    assert_eq!(
        explicit_layout(&vec![raw(0, 1); 1025], t)
            .unwrap_err()
            .code(),
        "LAB007-E036"
    );
    let invalid = en(
        "F",
        vec![variant(
            "Named",
            VariantPayload::Named(vec![
                FieldDefinition {
                    name: "x".into(),
                    ty: concrete(p(Never)),
                },
                FieldDefinition {
                    name: "x".into(),
                    ty: concrete(p(U8)),
                },
            ]),
        )],
    );
    assert_eq!(r.insert_enum(invalid).unwrap_err().code(), "LAB007-E034");
}
#[test]
fn carrier_positions_and_policy_payload_mapping() {
    let c = context();
    let mut r = registry(&c);
    let ts = targets();
    let t = &ts[1];
    r.insert_enum(en(
        "E",
        vec![
            variant("Missing", VariantPayload::Empty),
            variant("Value", payload(p(Bool))),
            variant("Pending", VariantPayload::Empty),
        ],
    ))
    .unwrap();
    let a = run(&r, t, SumPolicy::NicheAware, &nominal("E", vec![])).unwrap();
    for (raw, semantic) in [(0, 1), (1, 1), (2, 0), (3, 2)] {
        assert_eq!(a.interpret(&input(raw)).unwrap().variants, vec![semantic]);
    }
    assert!(a.interpret(&input(4)).is_err());
    r.insert_enum(en(
        "F",
        vec![
            variant("Empty", VariantPayload::Empty),
            variant(
                "Fields",
                VariantPayload::Positional(vec![
                    concrete(p(U8)),
                    concrete(p(U64)),
                    concrete(p(U8)),
                    concrete(p(U32)),
                ]),
            ),
        ],
    ))
    .unwrap();
    for policy in [
        PlacementPolicy::DeclarationOrder,
        PlacementPolicy::AlignmentDescending,
    ] {
        let a = Resolver::new(&r, t, policy, AnalysisLimits::default())
            .unwrap()
            .analyze(&nominal("F", vec![]))
            .unwrap();
        let p = sum(&a).variants()[1].payload().unwrap();
        assert_eq!(
            p.layout().size(),
            if policy == PlacementPolicy::DeclarationOrder {
                24
            } else {
                16
            }
        );
        assert_eq!(
            a.sum_query(&[SumQueryStep::VariantPosition(1), SumQueryStep::Position(1)])
                .unwrap()
                .offset,
            if policy == PlacementPolicy::DeclarationOrder {
                16
            } else {
                8
            }
        );
    }
    let a = run(
        &r,
        t,
        SumPolicy::NicheAware,
        &nominal("Res", vec![p(Unit), p(Bool)]),
    )
    .unwrap();
    assert_eq!(a.interpret(&input(0)).unwrap().variants, vec![1]);
    assert_eq!(a.interpret(&input(2)).unwrap().variants, vec![0]);
}

#[test]
fn optional_unit_uses_explicit_baseline_without_scalar_carrier() {
    let c = context();
    let r = registry(&c);
    let ts = targets();
    let a = run(
        &r,
        &ts[1],
        SumPolicy::NicheAware,
        &nominal("Opt", vec![p(Unit)]),
    )
    .unwrap();
    assert_eq!(strategy(&a), "explicit");
    assert_eq!(a.root().layout(), raw(1, 1));
}
