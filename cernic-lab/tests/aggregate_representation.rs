use cernic_lab::representation::{
    aggregate::*,
    capability,
    layout::{Layout, ValidatedLayout},
    target::{StorageLimitsConfig, Target, TargetConfig},
    Capability, CapabilityResult,
};
use cernic_lab::{Primitive::*, *};
use std::collections::BTreeMap;

fn p(p: Primitive) -> Type {
    Type::Primitive(p)
}
fn n(id: &str, args: Vec<Argument>) -> Type {
    Type::Nominal(id.into(), args)
}
fn a(t: Type) -> Argument {
    Argument::Type(t)
}
fn k(value: i128) -> Argument {
    Argument::Const(IntegerConstant { ty: I64, value })
}
fn concrete(t: Type) -> FieldTypeExpr {
    FieldTypeExpr::Concrete(t)
}
fn def(id: &str, fields: Vec<FieldTypeExpr>) -> StructDefinition {
    StructDefinition {
        declaration: id.into(),
        fields: fields
            .into_iter()
            .enumerate()
            .map(|(i, ty)| FieldDefinition {
                name: format!("f{i}"),
                ty,
            })
            .collect(),
    }
}
fn targets() -> [Target; 3] {
    [
        TargetConfig::lab_le32().validate().unwrap(),
        TargetConfig::lab_le64().validate().unwrap(),
        TargetConfig::lab_be64().validate().unwrap(),
    ]
}
fn policies() -> [PlacementPolicy; 2] {
    [
        PlacementPolicy::DeclarationOrder,
        PlacementPolicy::AlignmentDescending,
    ]
}
fn run(r: &StructRegistry<'_>, t: &Target, policy: PlacementPolicy, ty: &Type) -> Result<Analysis> {
    Resolver::new(r, t, policy, AnalysisLimits::default())?.analyze(ty)
}
fn context() -> Context {
    let mut c = Context::default();
    for id in [
        "Empty",
        "OtherEmpty",
        "Inner",
        "Outer",
        "Node",
        "A",
        "B",
        "Missing",
        "Mixed",
        "Holder",
    ] {
        c.declare(id.into(), Declaration::Nominal { parameters: vec![] })
            .unwrap();
    }
    for id in ["Wrapper", "Expand"] {
        c.declare(
            id.into(),
            Declaration::Nominal {
                parameters: vec![Parameter::Type],
            },
        )
        .unwrap();
    }
    c.declare(
        "Pair".into(),
        Declaration::Nominal {
            parameters: vec![Parameter::Type, Parameter::Type],
        },
    )
    .unwrap();
    c.declare(
        "Buffer".into(),
        Declaration::Nominal {
            parameters: vec![Parameter::Type, Parameter::Const(I64)],
        },
    )
    .unwrap();
    c.declare("Alias".into(), Declaration::Alias(p(U32)))
        .unwrap();
    c
}
fn registry(c: &Context) -> StructRegistry<'_> {
    let mut r = StructRegistry::new(c);
    r.insert(def("Empty", vec![])).unwrap();
    r.insert(def("OtherEmpty", vec![])).unwrap();
    r.insert(def("Inner", vec![concrete(p(U32)), concrete(p(U8))]))
        .unwrap();
    r.insert(def(
        "Outer",
        vec![concrete(n("Inner", vec![])), concrete(p(U8))],
    ))
    .unwrap();
    r.insert(def("Wrapper", vec![FieldTypeExpr::TypeParameter(0)]))
        .unwrap();
    r.insert(def(
        "Pair",
        vec![
            FieldTypeExpr::TypeParameter(0),
            FieldTypeExpr::TypeParameter(1),
        ],
    ))
    .unwrap();
    r.insert(def(
        "Buffer",
        vec![FieldTypeExpr::Array {
            element: Box::new(FieldTypeExpr::TypeParameter(0)),
            length: LengthExpr::ConstParameter(1),
        }],
    ))
    .unwrap();
    r
}
fn raw(size: u64, alignment: u64) -> ValidatedLayout {
    ValidatedLayout::try_from(Layout { size, alignment }).unwrap()
}
fn inputs(v: &[(u64, u64)]) -> Vec<ResolvedField> {
    v.iter()
        .enumerate()
        .map(|(i, &(s, a))| ResolvedField {
            semantic_index: i,
            layout: raw(s, a),
        })
        .collect()
}
fn placement(analysis: &Analysis) -> &AggregateLayout {
    match analysis.root().representation() {
        Representation::Struct { placement, .. } | Representation::Tuple { placement, .. } => {
            placement
        }
        _ => panic!("aggregate expected"),
    }
}

// Independent u128 oracle: separate ordering, division rounding and target policy.
type OraclePlacement = (Vec<usize>, Vec<u64>, u64, u64, u64);
type NativeFixture = (Vec<Type>, u64, Vec<u64>, Vec<u64>, Vec<usize>);
fn oracle(
    v: &[ResolvedField],
    policy: PlacementPolicy,
    t: &Target,
) -> std::result::Result<OraclePlacement, &'static str> {
    if v.len() > 1024 {
        return Err("LAB007-E031");
    }
    for (i, f) in v.iter().enumerate() {
        if f.semantic_index != i {
            return Err("LAB007-E021");
        }
        if f.layout.alignment() > t.layout_limits().max_alignment() {
            return Err("LAB007-E011");
        }
        if f.layout.size() > t.layout_limits().max_size() {
            return Err("LAB007-E014");
        }
        if f.layout.size() > t.layout_limits().max_object_extent() {
            return Err("LAB007-E015");
        }
    }
    let mut order: Vec<usize> = (0..v.len()).collect();
    if policy == PlacementPolicy::AlignmentDescending {
        order.sort_by(|&i, &j| {
            v[j].layout
                .alignment()
                .cmp(&v[i].layout.alignment())
                .then(i.cmp(&j))
        });
    }
    let mut occupied = 0u128;
    let mut alignment = 1u128;
    let mut offsets = vec![0; v.len()];
    for &i in &order {
        let f = v[i].layout;
        let a = u128::from(f.alignment());
        occupied = occupied.div_ceil(a) * a;
        if occupied > u128::from(u64::MAX) {
            return Err("LAB007-E013");
        }
        offsets[i] = occupied as u64;
        occupied += u128::from(f.size());
        alignment = alignment.max(a);
        if occupied > u128::from(u64::MAX) {
            return Err("LAB007-E013");
        }
    }
    let size = occupied.div_ceil(alignment) * alignment;
    if size > u128::from(u64::MAX) {
        return Err("LAB007-E013");
    }
    if size > u128::from(t.layout_limits().max_size()) {
        return Err("LAB007-E014");
    }
    if size > u128::from(t.layout_limits().max_object_extent()) {
        return Err("LAB007-E015");
    }
    Ok((
        order,
        offsets,
        size as u64,
        alignment as u64,
        (size - occupied) as u64,
    ))
}
fn verify_place(
    v: &[ResolvedField],
    policy: PlacementPolicy,
    t: &Target,
) -> std::result::Result<(), String> {
    let expected = oracle(v, policy, t);
    let observed = place_fields(v, policy, t.layout_limits());
    match (expected, observed) {
        (Err(code), Err(e)) => {
            assert_eq!(e.code(), code);
            Err(code.into())
        }
        (Ok((order, offsets, size, align, pad)), Ok(got)) => {
            assert_eq!(got.physical_order(), order);
            assert_eq!(got.layout(), raw(size, align));
            assert_eq!(got.finalized().trailing_padding(), pad);
            assert_eq!(got, place_fields(v, policy, t.layout_limits()).unwrap());
            let mut seen = vec![false; v.len()];
            for &i in got.physical_order() {
                assert!(!seen[i]);
                seen[i] = true;
            }
            assert!(seen.iter().all(|x| *x));
            for (i, f) in got.fields().iter().enumerate() {
                assert_eq!(f.semantic_index(), i);
                assert_eq!(f.offset(), offsets[i]);
                assert_eq!(got.field(i).unwrap(), f);
                assert_eq!(f.layout(), v[i].layout);
                assert_eq!(f.offset() % f.layout().alignment(), 0);
                assert!(f.offset() <= size && f.layout().size() <= size - f.offset());
                assert_eq!(align % f.layout().alignment(), 0);
                for g in &got.fields()[..i] {
                    if f.layout().size() > 0 && g.layout().size() > 0 {
                        assert!(
                            f.offset() + f.layout().size() <= g.offset()
                                || g.offset() + g.layout().size() <= f.offset()
                        );
                    }
                }
            }
            assert_eq!(size % align, 0);
            Ok(())
        }
        (expected, observed) => panic!("oracle mismatch: {expected:?} versus {observed:?}"),
    }
}
#[test]
fn exhaustive_224694_placement_evaluations() {
    let fixtures = [
        (0, 1),
        (0, 8),
        (1, 1),
        (2, 2),
        (4, 4),
        (8, 4),
        (8, 8),
        (16, 16),
    ];
    let ts = targets();
    let mut sequences = 0;
    let mut evaluations = 0;
    for len in 0..=5 {
        for mut code in 0..8usize.pow(len) {
            let mut v = Vec::new();
            for _ in 0..len {
                v.push(fixtures[code % 8]);
                code /= 8;
            }
            sequences += 1;
            let v = inputs(&v);
            for t in &ts {
                for policy in policies() {
                    verify_place(&v, policy, t).unwrap();
                    evaluations += 1;
                }
            }
        }
    }
    assert_eq!(sequences, 37449);
    assert_eq!(evaluations, 224694);
    println!("EXHAUSTIVE sequences={sequences} evaluations={evaluations}");
}
#[test]
fn exact_native_fixtures_and_semantic_mapping() {
    let c = context();
    let r = registry(&c);
    let ts = targets();
    let t = &ts[1];
    let fixtures: Vec<NativeFixture> = vec![
        (vec![], 0, vec![], vec![], vec![]),
        (vec![p(U8)], 1, vec![0], vec![0], vec![0]),
        (vec![p(U8), p(U32)], 8, vec![0, 4], vec![4, 0], vec![1, 0]),
        (
            vec![p(U32), p(U8), p(U32)],
            12,
            vec![0, 4, 8],
            vec![0, 8, 4],
            vec![0, 2, 1],
        ),
        (
            vec![p(Unit), p(U64), p(Unit)],
            8,
            vec![0, 0, 8],
            vec![8, 0, 8],
            vec![1, 0, 2],
        ),
        (
            vec![p(U8), Type::Array(Box::new(p(U64)), 0)],
            8,
            vec![0, 8],
            vec![0, 0],
            vec![1, 0],
        ),
    ];
    for (fields, size, decl, sorted, order) in fixtures {
        for policy in policies() {
            let result = run(&r, t, policy, &Type::Tuple(fields.clone())).unwrap();
            let g = placement(&result);
            assert_eq!(g.layout().size(), size);
            assert_eq!(
                g.fields().iter().map(|f| f.offset()).collect::<Vec<_>>(),
                if policy == PlacementPolicy::DeclarationOrder {
                    decl.clone()
                } else {
                    sorted.clone()
                }
            );
            assert_eq!(
                g.physical_order(),
                if policy == PlacementPolicy::DeclarationOrder {
                    (0..fields.len()).collect::<Vec<_>>()
                } else {
                    order.clone()
                }
            );
        }
    }
    let ty = Type::Tuple(vec![p(U8), p(U64), p(U8), p(U32)]);
    for (i, t) in ts.iter().enumerate() {
        for policy in policies() {
            let result = run(&r, t, policy, &ty).unwrap();
            let g = placement(&result);
            let (size, offsets, order) = if policy == PlacementPolicy::AlignmentDescending {
                (16, vec![12, 0, 13, 8], vec![1, 3, 0, 2])
            } else if i == 0 {
                (20, vec![0, 4, 12, 16], vec![0, 1, 2, 3])
            } else {
                (24, vec![0, 8, 16, 20], vec![0, 1, 2, 3])
            };
            assert_eq!(g.layout().size(), size);
            assert_eq!(g.layout().alignment(), if i == 0 { 4 } else { 8 });
            assert_eq!(g.physical_order(), order);
            assert_eq!(
                g.fields().iter().map(|f| f.offset()).collect::<Vec<_>>(),
                offsets
            );
        }
    }
}
#[test]
fn registry_validation_and_context_boundary() {
    let c = context();
    let mut r = registry(&c);
    for (definition, code) in [
        (def("Empty", vec![]), "LAB007-E022"),
        (def("Unknown", vec![]), "LAB007-E021"),
        (def("Alias", vec![]), "LAB007-E021"),
        (
            def("Mixed", vec![FieldTypeExpr::TypeParameter(0)]),
            "LAB007-E023",
        ),
        (
            def(
                "Mixed",
                vec![FieldTypeExpr::Nominal {
                    declaration: "Pair".into(),
                    arguments: vec![],
                }],
            ),
            "LAB007-E021",
        ),
    ] {
        assert_eq!(r.insert(definition).unwrap_err().code(), code);
    }
    let mut duplicate = def("Mixed", vec![concrete(p(U8)), concrete(p(U16))]);
    duplicate.fields[1].name = "f0".into();
    assert_eq!(r.insert(duplicate).unwrap_err().code(), "LAB007-E021");
    let mut r = StructRegistry::new(&c);
    assert_eq!(
        r.insert(def("Buffer", vec![FieldTypeExpr::TypeParameter(1)]))
            .unwrap_err()
            .code(),
        "LAB007-E024"
    );
    assert_eq!(
        r.insert(def(
            "Wrapper",
            vec![FieldTypeExpr::Array {
                element: Box::new(concrete(p(U8))),
                length: LengthExpr::ConstParameter(0)
            }]
        ))
        .unwrap_err()
        .code(),
        "LAB007-E024"
    );
    let mut foreign = Context::default();
    foreign
        .declare("Pair".into(), Declaration::Nominal { parameters: vec![] })
        .unwrap();
    assert!(foreign.canonicalize(&n("Pair", vec![])).is_ok());
    let ts = targets();
    let e = run(&r, &ts[1], policies()[0], &n("Pair", vec![])).unwrap_err();
    assert_eq!(e.code(), "LAB001-E004");
    // No public resolver API accepts that foreign canonical value.
}
#[test]
fn nested_padding_and_checked_paths() {
    let c = context();
    let r = registry(&c);
    let ts = targets();
    for policy in policies() {
        let result = run(&r, &ts[1], policy, &n("Outer", vec![])).unwrap();
        assert_eq!(result.root().layout(), raw(12, 4));
        let inner = result.query(&[QueryStep::Field("f0".into())]).unwrap();
        assert_eq!(inner.node.layout(), raw(8, 4));
        assert_eq!(
            result
                .query(&[QueryStep::Field("f1".into())])
                .unwrap()
                .range
                .start(),
            8
        );
        let q = result
            .query(&[QueryStep::Field("f0".into()), QueryStep::Field("f1".into())])
            .unwrap();
        assert_eq!((q.range.start(), q.range.length()), (4, 1));
        assert_eq!(
            result
                .query(&[QueryStep::Position(0), QueryStep::Position(1)])
                .unwrap()
                .range,
            q.range
        );
        assert_eq!(
            result
                .query(&[QueryStep::Field("absent".into())])
                .unwrap_err()
                .code(),
            "LAB007-E032"
        );
        assert_eq!(
            result.query(&[QueryStep::Position(2)]).unwrap_err().code(),
            "LAB007-E033"
        );
        assert_eq!(
            result.query(&[QueryStep::Element(0)]).unwrap_err().code(),
            "LAB007-E033"
        );
        assert_eq!(
            result
                .query(&[QueryStep::Position(1), QueryStep::Position(0)])
                .unwrap_err()
                .code(),
            "LAB007-E033"
        );
    }
    let ty = Type::Tuple(vec![p(U64), Type::Tuple(vec![p(U32), p(U32)])]);
    let result = run(&r, &ts[1], policies()[0], &ty).unwrap();
    assert_eq!(
        result
            .query(&[QueryStep::Position(1), QueryStep::Position(1)])
            .unwrap()
            .range
            .start(),
        12
    );
    assert_eq!(
        result
            .query(&vec![QueryStep::Position(0); 65])
            .unwrap_err()
            .code(),
        "LAB007-E033"
    );
}
#[test]
fn semantic_identity_aliases_empty_and_capability_boundaries() {
    let c = context();
    let mut r = registry(&c);
    let ts = targets();
    let t = &ts[1];
    r.insert(def("Mixed", vec![concrete(p(Bool)), concrete(p(Char))]))
        .unwrap();
    for (left, right) in [
        (n("Empty", vec![]), p(Unit)),
        (n("Empty", vec![]), n("OtherEmpty", vec![])),
        (Type::Tuple(vec![]), p(Unit)),
        (Type::Tuple(vec![p(U8)]), p(U8)),
        (
            Type::Tuple(vec![p(U8), p(U32)]),
            Type::Tuple(vec![p(U32), p(U8)]),
        ),
        (
            n("Pair", vec![a(p(U8)), a(p(I8))]),
            n("Pair", vec![a(p(I8)), a(p(U8))]),
        ),
    ] {
        let l = run(&r, t, policies()[1], &left).unwrap();
        let rr = run(&r, t, policies()[1], &right).unwrap();
        assert_eq!(l.root().layout(), rr.root().layout());
        assert_ne!(l.root().identity(), rr.root().identity());
    }
    let alias = run(&r, t, policies()[0], &Type::Alias("Alias".into())).unwrap();
    assert_eq!(alias.root().identity(), &c.canonicalize(&p(U32)).unwrap());
    assert_eq!(alias.root().layout(), raw(4, 4));
    let result = run(&r, t, policies()[0], &n("Mixed", vec![])).unwrap();
    for cap in [
        Capability::Copy,
        Capability::ArbitraryBitPattern,
        Capability::ZeroRepresentation,
    ] {
        assert!(matches!(
            capability(result.root().identity(), t, cap),
            CapabilityResult::Unsupported { .. }
        ));
    }
}
#[test]
fn arrays_are_compact_bounded_and_keep_element_dependencies() {
    let c = context();
    let r = registry(&c);
    let ts = targets();
    let t = &ts[1];
    for (element, count, size, align) in [
        (p(U8), 1_000_000_000, 1_000_000_000, 1),
        (p(U64), 0, 0, 8),
        (p(Unit), 100, 0, 1),
        (n("Inner", vec![]), 3, 24, 4),
    ] {
        let result = run(&r, t, policies()[0], &Type::Array(Box::new(element), count)).unwrap();
        assert_eq!(result.root().layout(), raw(size, align));
        assert!(result.node_count() <= 4);
        let Representation::Array { storage, .. } = result.root().representation() else {
            panic!()
        };
        assert_eq!(storage.count(), count);
        if count > 0 {
            let q = result.query(&[QueryStep::Element(count - 1)]).unwrap();
            assert_eq!(q.range.start(), (count - 1) * storage.element().size());
        }
        assert_eq!(
            result
                .query(&[QueryStep::Element(count)])
                .unwrap_err()
                .code(),
            "LAB007-E018"
        );
    }
    for (element, code) in [
        (p(Never), "LAB007-E005"),
        (n("Missing", vec![]), "LAB007-E020"),
    ] {
        let e = run(&r, t, policies()[0], &Type::Array(Box::new(element), 0)).unwrap_err();
        assert_eq!(e.code(), code);
        assert!(e.path.contains(&Dependency::ArrayElement));
    }
    assert_eq!(
        run(
            &r,
            &ts[0],
            policies()[0],
            &Type::Array(Box::new(p(Unit)), u64::from(u32::MAX) + 1)
        )
        .unwrap_err()
        .code(),
        "LAB007-E016"
    );
    assert_eq!(
        run(
            &r,
            t,
            policies()[0],
            &Type::Array(Box::new(p(U64)), u64::MAX)
        )
        .unwrap_err()
        .code(),
        "LAB007-E013"
    );
    let result = run(
        &r,
        t,
        policies()[0],
        &Type::Array(Box::new(n("Inner", vec![])), 3),
    )
    .unwrap();
    assert_eq!(
        result
            .query(&[QueryStep::Element(2), QueryStep::Field("f1".into())])
            .unwrap()
            .range
            .start(),
        20
    );
}
#[test]
fn generic_substitution_and_typed_lengths() {
    let c = context();
    let r = registry(&c);
    let ts = targets();
    let t = &ts[1];
    for (ty, size, align) in [
        (n("Pair", vec![a(p(U8)), a(p(U8))]), 2, 1),
        (n("Pair", vec![a(p(U8)), a(p(U64))]), 16, 8),
        (n("Pair", vec![a(p(Unit)), a(p(Unit))]), 0, 1),
        (n("Buffer", vec![a(p(U32)), k(16)]), 64, 4),
        (n("Buffer", vec![a(p(U64)), k(0)]), 0, 8),
        (n("Wrapper", vec![a(n("Wrapper", vec![a(p(U8))]))]), 1, 1),
    ] {
        let got = run(&r, t, policies()[0], &ty).unwrap();
        assert_eq!(got.root().layout(), raw(size, align));
        assert_eq!(
            got.query(&[QueryStep::Position(0)]).unwrap().range.start(),
            0
        );
    }
    let pair = run(
        &r,
        t,
        policies()[1],
        &n("Pair", vec![a(Type::Alias("Alias".into())), a(p(U64))]),
    )
    .unwrap();
    assert_eq!(
        pair.query(&[QueryStep::Field("f0".into())])
            .unwrap()
            .node
            .identity(),
        &c.canonicalize(&p(U32)).unwrap()
    );
    assert_eq!(
        run(&r, t, policies()[0], &n("Buffer", vec![a(p(U8)), k(-1)]))
            .unwrap_err()
            .code(),
        "LAB007-E025"
    );
    assert_eq!(
        run(
            &r,
            t,
            policies()[0],
            &n("Buffer", vec![a(p(U8)), a(p(U32))])
        )
        .unwrap_err()
        .code(),
        "LAB001-E005"
    );
    assert_eq!(
        run(
            &r,
            t,
            policies()[0],
            &n(
                "Buffer",
                vec![
                    a(p(U8)),
                    Argument::Const(IntegerConstant {
                        ty: Usize,
                        value: 1
                    })
                ]
            )
        )
        .unwrap_err()
        .code(),
        "LAB001-E006"
    );
    let mut r = registry(&c);
    r.insert(def(
        "Holder",
        vec![FieldTypeExpr::Nominal {
            declaration: "Pair".into(),
            arguments: vec![
                FieldArgumentExpr::Type(FieldTypeExpr::Tuple(vec![
                    concrete(p(U8)),
                    concrete(p(U32)),
                ])),
                FieldArgumentExpr::Type(FieldTypeExpr::Array {
                    element: Box::new(concrete(p(U16))),
                    length: LengthExpr::Literal(3),
                }),
            ],
        }],
    ))
    .unwrap();
    assert_eq!(
        run(&r, t, policies()[0], &n("Holder", vec![]))
            .unwrap()
            .root()
            .layout(),
        raw(16, 4)
    );
}
#[test]
fn confirmed_cycles_expansion_and_reusable_resolver() {
    let c = context();
    let ts = targets();
    let t = &ts[1];
    for expression in [
        concrete(n("Node", vec![])),
        FieldTypeExpr::Tuple(vec![concrete(n("Node", vec![]))]),
        FieldTypeExpr::Array {
            element: Box::new(concrete(n("Node", vec![]))),
            length: LengthExpr::Literal(0),
        },
        FieldTypeExpr::Array {
            element: Box::new(concrete(n("Node", vec![]))),
            length: LengthExpr::Literal(1),
        },
    ] {
        let mut r = registry(&c);
        r.insert(def("Node", vec![expression])).unwrap();
        let resolver = Resolver::new(&r, t, policies()[0], AnalysisLimits::default()).unwrap();
        let e = resolver.analyze(&n("Node", vec![])).unwrap_err();
        assert_eq!(e.code(), "LAB007-E027");
        assert!(!e.path.is_empty());
        assert_eq!(resolver.analyze(&p(U8)).unwrap().root().layout(), raw(1, 1));
    }
    let mut r = registry(&c);
    r.insert(def("A", vec![concrete(n("B", vec![]))])).unwrap();
    r.insert(def("B", vec![concrete(n("A", vec![]))])).unwrap();
    assert_eq!(
        run(&r, t, policies()[0], &n("A", vec![]))
            .unwrap_err()
            .code(),
        "LAB007-E027"
    );
    r.insert(def(
        "Expand",
        vec![FieldTypeExpr::Nominal {
            declaration: "Expand".into(),
            arguments: vec![FieldArgumentExpr::Type(FieldTypeExpr::Tuple(vec![
                FieldTypeExpr::TypeParameter(0),
                FieldTypeExpr::TypeParameter(0),
            ]))],
        }],
    ))
    .unwrap();
    let e = run(&r, t, policies()[0], &n("Expand", vec![a(p(U8))])).unwrap_err();
    assert!(matches!(
        e.cause,
        Cause::Substitution(_) | Cause::Canonical(_)
    ));
    assert_ne!(e.code(), "LAB007-E027");
    let siblings = run(
        &r,
        t,
        policies()[0],
        &Type::Tuple(vec![n("Inner", vec![]), n("Inner", vec![])]),
    )
    .unwrap();
    assert_eq!(siblings.root().layout(), raw(16, 4));
    assert_eq!(siblings.node_count(), 4); // u32, u8, one shared Inner, outer tuple
}
#[test]
fn budgets_and_diagnostics_are_distinct() {
    let c = context();
    let r = registry(&c);
    let ts = targets();
    let t = &ts[1];
    let base = AnalysisLimits::default();
    for (limits, ty, code) in [
        (
            AnalysisLimits { depth: 1, ..base },
            Type::Tuple(vec![Type::Tuple(vec![p(U8)])]),
            "LAB007-E028",
        ),
        (AnalysisLimits { work: 1, ..base }, p(U8), "LAB007-E029"),
        (
            AnalysisLimits {
                substitution: 2,
                ..base
            },
            n("Wrapper", vec![a(p(U8))]),
            "LAB007-E030",
        ),
        (
            AnalysisLimits { fields: 1, ..base },
            Type::Tuple(vec![p(U8), p(U8)]),
            "LAB007-E031",
        ),
    ] {
        assert_eq!(
            Resolver::new(&r, t, policies()[0], limits)
                .unwrap()
                .analyze(&ty)
                .unwrap_err()
                .code(),
            code
        );
    }
    assert!(Resolver::new(&r, t, policies()[0], AnalysisLimits { depth: 65, ..base }).is_err());
    let mut deep = p(U8);
    for _ in 0..130 {
        deep = Type::Tuple(vec![deep]);
    }
    assert_eq!(
        run(&r, t, policies()[0], &deep).unwrap_err().code(),
        "LAB001-E010"
    );
    let small = AnalysisLimits {
        diagnostic_path: 1,
        depth: 1,
        ..base
    };
    let e = Resolver::new(&r, t, policies()[0], small)
        .unwrap()
        .analyze(&Type::Tuple(vec![Type::Tuple(vec![p(U8)])]))
        .unwrap_err();
    assert_eq!(e.path.len(), 1);
    let mut r = registry(&c);
    r.insert(def("Node", vec![concrete(n("Missing", vec![]))]))
        .unwrap();
    let e = run(&r, t, policies()[0], &n("Node", vec![])).unwrap_err();
    assert_eq!(e.code(), "LAB007-E020");
    assert!(e.path.iter().any(|p| matches!(p, Dependency::Field { .. })));
}
#[test]
fn complete_target_context_and_custom_limits_are_retained() {
    let c = context();
    let r = registry(&c);
    let ts = targets();
    let ty = Type::Tuple(vec![p(U8), p(Usize)]);
    assert_eq!(
        run(&r, &ts[0], policies()[0], &ty).unwrap().root().layout(),
        raw(8, 4)
    );
    assert_eq!(
        run(&r, &ts[1], policies()[0], &ty).unwrap().root().layout(),
        raw(16, 8)
    );
    let restricted = ts[1]
        .clone()
        .with_storage_limits(StorageLimitsConfig {
            max_object_extent: 8,
            max_alignment: 8,
        })
        .unwrap();
    let e = run(&r, &restricted, policies()[0], &n("Outer", vec![])).unwrap_err();
    assert_eq!(e.code(), "LAB007-E015");
    assert!(matches!(e.cause, Cause::Layout(_)));
    assert!(!e.path.is_empty());
    assert_eq!(
        run(&r, &ts[1], policies()[0], &n("Outer", vec![]))
            .unwrap()
            .root()
            .layout(),
        raw(12, 4)
    );
    let ty = Type::Tuple(vec![p(U8), p(U64), p(U8), p(U32)]);
    assert_eq!(
        run(&r, &ts[1], policies()[0], &ty)
            .unwrap()
            .root()
            .layout()
            .size(),
        24
    );
    assert_eq!(
        run(&r, &ts[1], policies()[1], &ty)
            .unwrap()
            .root()
            .layout()
            .size(),
        16
    );
}

struct Generator(u64);
impl Generator {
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
struct Counts {
    ok: usize,
    fail: BTreeMap<String, usize>,
}
impl Counts {
    fn record<T>(&mut self, r: &std::result::Result<T, String>) {
        match r {
            Ok(_) => self.ok += 1,
            Err(e) => *self.fail.entry(e.clone()).or_default() += 1,
        }
    }
    fn finish(self, name: &str, seed: u64, total: usize) {
        let bad: usize = self.fail.values().sum();
        assert_eq!(self.ok + bad, total);
        assert!(self.ok >= total / 10 && bad >= total / 10);
        println!(
            "GENERATED {name} seed={seed} total={total} ok={} errors={:?}",
            self.ok, self.fail
        );
    }
}
fn expected<T>(got: Result<T>, code: Option<&str>) -> std::result::Result<T, String> {
    match (got, code) {
        (Ok(v), None) => Ok(v),
        (Err(e), Some(code)) => {
            assert_eq!(e.code(), code);
            Err(code.into())
        }
        (Err(e), None) => panic!("unexpected {e}"),
        (Ok(_), Some(code)) => panic!("expected {code}"),
    }
}
#[test]
fn generated_placement_20000() {
    let seed = 0x703001;
    let mut gen = Generator(seed);
    let mut counts = Counts::default();
    let ts = targets();
    let unlimited = ts[1]
        .clone()
        .with_storage_limits(StorageLimitsConfig {
            max_object_extent: u64::MAX,
            max_alignment: 4096,
        })
        .unwrap();
    for i in 0..20000 {
        let x = gen.next();
        let mut t = &ts[(x % 3) as usize];
        let mut v = Vec::new();
        for j in 0..x % 9 {
            let a = 1 << (gen.next() % 5);
            let size = (gen.next() % 5) * a;
            v.push(ResolvedField {
                semantic_index: j as usize,
                layout: raw(size, a),
            });
        }
        match i % 8 {
            0 => {
                v = inputs(&[(u64::MAX, 1), (1, 1)]);
                t = &unlimited;
            }
            1 => v = inputs(&[(u64::from(u32::MAX) + 1, 1)]),
            2 => v = inputs(&[(0, 8192)]),
            3 => {
                v = vec![ResolvedField {
                    semantic_index: 1,
                    layout: raw(1, 1),
                }]
            }
            4 => {
                v = inputs(&[(u64::MAX / 2, 1), (2, 1)]);
                t = &ts[1];
            }
            _ => {}
        }
        let r = verify_place(&v, policies()[(x % 2) as usize], t);
        counts.record(&r);
    }
    counts.finish("placement", seed, 20000);
}
#[test]
fn generated_nested_structs_tuples_10000() {
    let seed = 0x703002;
    let mut gen = Generator(seed);
    let mut counts = Counts::default();
    let c = context();
    let r = registry(&c);
    let ts = targets();
    for i in 0..10000 {
        let x = gen.next();
        let t = &ts[(x % 3) as usize];
        let policy = policies()[(x % 2) as usize];
        let (child, size, code) = match i % 5 {
            0 => (n("Missing", vec![]), 0, Some("LAB007-E020")),
            1 => (p(Never), 0, Some("LAB007-E005")),
            _ => (n("Outer", vec![]), 12, None),
        };
        let len = 1 + (x % 5) as usize;
        let ty = Type::Tuple(vec![child; len]);
        let got = expected(run(&r, t, policy, &ty), code);
        if let Ok(result) = &got {
            assert_eq!(result.root().layout(), raw(size * len as u64, 4));
            for j in 0..len {
                assert_eq!(
                    result
                        .query(&[
                            QueryStep::Position(j),
                            QueryStep::Position(0),
                            QueryStep::Position(1)
                        ])
                        .unwrap()
                        .range
                        .start(),
                    j as u64 * 12 + 4
                );
            }
        }
        counts.record(&got);
    }
    counts.finish("nested", seed, 10000);
}
#[test]
fn generated_arrays_offsets_20000() {
    let seed = 0x703003;
    let mut gen = Generator(seed);
    let mut counts = Counts::default();
    let c = context();
    let r = registry(&c);
    let ts = targets();
    for i in 0..20000 {
        let x = gen.next();
        let t = &ts[(x % 3) as usize];
        let (element, count, size, align, code) = match i % 6 {
            0 => (p(Never), 0, 0, 1, Some("LAB007-E005")),
            1 => (
                p(U64),
                u64::MAX,
                8,
                if t.platform_bits() == 32 { 4 } else { 8 },
                Some(if t.platform_bits() == 32 {
                    "LAB007-E016"
                } else {
                    "LAB007-E013"
                }),
            ),
            2 => (p(Unit), x % 1000, 0, 1, None),
            3 => (
                p(U64),
                0,
                8,
                if t.platform_bits() == 32 { 4 } else { 8 },
                None,
            ),
            _ => (n("Inner", vec![]), x % 1000, 8, 4, None),
        };
        let got = expected(
            run(&r, t, policies()[0], &Type::Array(Box::new(element), count)),
            code,
        );
        if let Ok(result) = &got {
            assert_eq!(result.root().layout(), raw(size * count, align));
            if count > 0 {
                let index = x % count;
                assert_eq!(
                    result
                        .query(&[QueryStep::Element(index)])
                        .unwrap()
                        .range
                        .start(),
                    index * size
                );
            }
            assert_eq!(
                result
                    .query(&[QueryStep::Element(count)])
                    .unwrap_err()
                    .code(),
                "LAB007-E018"
            );
        }
        counts.record(&got);
    }
    counts.finish("arrays", seed, 20000);
}
#[test]
fn generated_generic_substitution_10000() {
    let seed = 0x703004;
    let mut gen = Generator(seed);
    let mut counts = Counts::default();
    let c = context();
    let r = registry(&c);
    let ts = targets();
    for i in 0..10000 {
        let x = gen.next();
        let t = &ts[(x % 3) as usize];
        let count = (x % 1000) as i128;
        if i % 10 == 9 {
            let mut invalid = StructRegistry::new(&c);
            let got = expected(
                invalid.insert(def(
                    "Wrapper",
                    vec![FieldTypeExpr::TypeParameter(2 + (x % 100) as usize)],
                )),
                Some("LAB007-E023"),
            );
            counts.record(&got);
            continue;
        }
        let (ty, size, alignment, code) = match i % 5 {
            0 => (
                n("Buffer", vec![a(p(U32)), k(-1 - count)]),
                0,
                1,
                Some("LAB007-E025"),
            ),
            1 => (
                n("Pair", vec![k(count), a(p(U8))]),
                0,
                1,
                Some("LAB001-E005"),
            ),
            2 => (
                n("Buffer", vec![a(p(U32)), k(count)]),
                count as u64 * 4,
                4,
                None,
            ),
            3 => (
                n("Wrapper", vec![a(n("Wrapper", vec![a(p(U8))]))]),
                1,
                1,
                None,
            ),
            _ => (n("Pair", vec![a(p(Unit)), a(p(Unit))]), 0, 1, None),
        };
        let got = expected(run(&r, t, policies()[(x % 2) as usize], &ty), code);
        if let Ok(result) = &got {
            assert_eq!(result.root().layout(), raw(size, alignment));
            assert_eq!(result.root().identity(), &c.canonicalize(&ty).unwrap());
        }
        counts.record(&got);
    }
    counts.finish("generics", seed, 10000);
}

#[test]
fn zero_sized_mapping_and_all_zero_alignment() {
    let c = context();
    let mut r = registry(&c);
    let ts = targets();
    r.insert(def(
        "Mixed",
        vec![concrete(p(Unit)), concrete(p(U64)), concrete(p(Unit))],
    ))
    .unwrap();
    let result = run(&r, &ts[1], policies()[0], &n("Mixed", vec![])).unwrap();
    for (name, offset) in [("f0", 0), ("f1", 0), ("f2", 8)] {
        assert_eq!(
            result
                .query(&[QueryStep::Field(name.into())])
                .unwrap()
                .range
                .start(),
            offset
        );
    }
    for policy in policies() {
        let ty = Type::Tuple(vec![
            Type::Array(Box::new(p(U64)), 0),
            p(Unit),
            Type::Array(Box::new(p(U64)), 0),
        ]);
        let result = run(&r, &ts[1], policy, &ty).unwrap();
        assert_eq!(result.root().layout(), raw(0, 8));
        for i in 0..3 {
            assert_eq!(
                result
                    .query(&[QueryStep::Position(i)])
                    .unwrap()
                    .range
                    .start(),
                0
            );
        }
    }
}

#[test]
fn forwarded_constants_registry_bounds_and_expansion_preallocation() {
    let mut c = context();
    c.declare(
        "Forward".into(),
        Declaration::Nominal {
            parameters: vec![Parameter::Type, Parameter::Const(I64)],
        },
    )
    .unwrap();
    let mut r = registry(&c);
    r.insert(def(
        "Forward",
        vec![FieldTypeExpr::Nominal {
            declaration: "Buffer".into(),
            arguments: vec![
                FieldArgumentExpr::Type(FieldTypeExpr::TypeParameter(0)),
                FieldArgumentExpr::ConstParameter(1),
            ],
        }],
    ))
    .unwrap();
    let ts = targets();
    let t = &ts[1];
    assert_eq!(
        run(&r, t, policies()[0], &n("Forward", vec![a(p(U16)), k(9)]))
            .unwrap()
            .root()
            .layout(),
        raw(18, 2)
    );
    assert_eq!(
        r.insert(def("Mixed", vec![concrete(p(U8)); 1025]))
            .unwrap_err()
            .code(),
        "LAB007-E031"
    );
    let mut wrong = StructRegistry::new(&c);
    assert_eq!(
        wrong
            .insert(def(
                "Forward",
                vec![FieldTypeExpr::Nominal {
                    declaration: "Buffer".into(),
                    arguments: vec![
                        FieldArgumentExpr::Type(concrete(p(U8))),
                        FieldArgumentExpr::Const(IntegerConstant { ty: U64, value: 2 })
                    ]
                }]
            ))
            .unwrap_err()
            .code(),
        "LAB001-E006"
    );
    let ty = n("Pair", vec![a(Type::Tuple(vec![p(U8); 100])), a(p(Unit))]);
    let e = Resolver::new(
        &r,
        t,
        policies()[0],
        AnalysisLimits {
            substitution: 150,
            ..AnalysisLimits::default()
        },
    )
    .unwrap()
    .analyze(&ty)
    .unwrap_err();
    assert_eq!(e.code(), "LAB007-E030");
    // Copied argument is charged for its complete structure, not as one node.
    let mut unknown = StructRegistry::new(&c);
    assert_eq!(
        unknown
            .insert(def("Mixed", vec![concrete(n("DoesNotExist", vec![]))]))
            .unwrap_err()
            .code(),
        "LAB001-E001"
    );
}
#[test]
fn generated_dependency_and_budget_10000() {
    let seed = 0x703005;
    let mut gen = Generator(seed);
    let mut counts = Counts::default();
    let c = context();
    let mut r = registry(&c);
    let ts = targets();
    r.insert(def("Node", vec![concrete(n("Node", vec![]))]))
        .unwrap();
    r.insert(def("A", vec![concrete(n("B", vec![]))])).unwrap();
    r.insert(def("B", vec![concrete(n("A", vec![]))])).unwrap();
    r.insert(def(
        "Expand",
        vec![FieldTypeExpr::Nominal {
            declaration: "Expand".into(),
            arguments: vec![FieldArgumentExpr::Type(FieldTypeExpr::Tuple(vec![
                FieldTypeExpr::TypeParameter(0),
                FieldTypeExpr::TypeParameter(0),
            ]))],
        }],
    ))
    .unwrap();
    for i in 0..10000 {
        let x = gen.next();
        let mut limits = AnalysisLimits::default();
        let (ty, code) = match i % 10 {
            0 => (n("Node", vec![]), Some("LAB007-E027")),
            1 => (n("A", vec![]), Some("LAB007-E027")),
            2 => (n("Missing", vec![]), Some("LAB007-E020")),
            3 => {
                limits.depth = 1;
                (
                    Type::Tuple(vec![Type::Tuple(vec![p(U8)])]),
                    Some("LAB007-E028"),
                )
            }
            4 => {
                limits.work = 1;
                (p(U8), Some("LAB007-E029"))
            }
            5 => {
                limits.fields = 1;
                (Type::Tuple(vec![p(U8), p(U8)]), Some("LAB007-E031"))
            }
            6 => {
                limits.substitution = 20;
                (n("Expand", vec![a(p(U8))]), Some("LAB007-E030"))
            }
            _ => (
                Type::Tuple(vec![n("Inner", vec![]); 1 + (x % 4) as usize]),
                None,
            ),
        };
        let got = expected(
            Resolver::new(
                &r,
                &ts[(x % 3) as usize],
                policies()[(x % 2) as usize],
                limits,
            )
            .unwrap()
            .analyze(&ty),
            code,
        );
        if let Ok(result) = &got {
            assert_eq!(result.root().layout(), raw((1 + x % 4) * 8, 4));
            assert!(result.accounting().work <= limits.work);
            assert!(result.accounting().constructed_nodes <= limits.substitution);
        }
        counts.record(&got);
    }
    counts.finish("dependencies", seed, 10000);
}
