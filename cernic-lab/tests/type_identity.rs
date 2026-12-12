use cernic_lab::*;

fn p(ty: Primitive) -> Type {
    Type::Primitive(ty)
}
fn n(id: &str, args: Vec<Argument>) -> Type {
    Type::Nominal(id.into(), args)
}
fn a(id: &str) -> Type {
    Type::Alias(id.into())
}
fn constant(ty: Primitive, value: i128) -> Argument {
    Argument::Const(IntegerConstant { ty, value })
}
fn ctx() -> Context {
    let mut c = Context::default();
    for id in [
        "app::Position",
        "app::Velocity",
        "app::Count",
        "other::Position",
    ] {
        c.declare(id.into(), Declaration::Nominal { parameters: vec![] })
            .unwrap();
    }
    c.declare("Counter".into(), Declaration::Alias(p(Primitive::U32)))
        .unwrap();
    c.declare("Counter2".into(), Declaration::Alias(a("Counter")))
        .unwrap();
    for id in ["List", "OtherList"] {
        c.declare(
            id.into(),
            Declaration::Nominal {
                parameters: vec![Parameter::Type],
            },
        )
        .unwrap();
    }
    c.declare(
        "Fixed".into(),
        Declaration::Nominal {
            parameters: vec![Parameter::Type, Parameter::Const(Primitive::U32)],
        },
    )
    .unwrap();
    c
}

#[test]
fn ident_t01_distinct_declarations() {
    let c = ctx();
    assert!(!c
        .identical(&n("app::Position", vec![]), &n("app::Velocity", vec![]))
        .unwrap());
    assert!(!c
        .identical(&n("app::Position", vec![]), &n("other::Position", vec![]))
        .unwrap());
    assert!(c
        .identical(&n("app::Position", vec![]), &n("app::Position", vec![]))
        .unwrap());
}

#[test]
fn ident_t03_transparent_aliases() {
    let c = ctx();
    assert!(c.identical(&a("Counter2"), &p(Primitive::U32)).unwrap());
    assert!(c.identical(&a("Counter"), &a("Counter2")).unwrap());
    assert!(!c.identical(&a("Counter"), &p(Primitive::U64)).unwrap());
}

#[test]
fn ident_t04_nominal_wrapper() {
    let c = ctx();
    assert!(!c
        .identical(&n("app::Count", vec![]), &p(Primitive::U32))
        .unwrap());
    assert!(!c
        .identical(&n("app::Count", vec![]), &a("Counter"))
        .unwrap());
}

#[test]
fn ident_t05_tuple_order_arity_and_aliases() {
    let c = ctx();
    let pair = Type::Tuple(vec![p(Primitive::U32), p(Primitive::Bool)]);
    assert!(c
        .identical(&pair, &Type::Tuple(vec![a("Counter"), p(Primitive::Bool)]))
        .unwrap());
    assert!(!c
        .identical(
            &pair,
            &Type::Tuple(vec![p(Primitive::Bool), p(Primitive::U32)])
        )
        .unwrap());
    assert!(!c
        .identical(&pair, &Type::Tuple(vec![p(Primitive::U32)]))
        .unwrap());
    assert!(!c
        .identical(&p(Primitive::U32), &Type::Tuple(vec![p(Primitive::U32)]))
        .unwrap());
}

#[test]
fn ident_t06_array_element_and_established_length() {
    let c = ctx();
    let array = |t, len| Type::Array(Box::new(t), len);
    assert!(c
        .identical(&array(a("Counter"), 8), &array(p(Primitive::U32), 8))
        .unwrap());
    assert!(!c
        .identical(&array(p(Primitive::U32), 8), &array(p(Primitive::U32), 9))
        .unwrap());
    assert!(!c
        .identical(&array(p(Primitive::U32), 8), &array(p(Primitive::U64), 8))
        .unwrap());
    assert!(!c
        .identical(&array(p(Primitive::U32), 0), &array(p(Primitive::U64), 0))
        .unwrap());
    assert!(c.canonicalize(&array(p(Primitive::U8), u64::MAX)).is_ok()); // No layout claim.
}

#[test]
fn ident_t07_normalized_generic_arguments() {
    let c = ctx();
    let list = |t| n("List", vec![Argument::Type(t)]);
    assert!(c
        .identical(&list(a("Counter")), &list(p(Primitive::U32)))
        .unwrap());
    assert!(c
        .identical(&list(list(a("Counter2"))), &list(list(p(Primitive::U32))))
        .unwrap());
    assert!(!c
        .identical(
            &list(p(Primitive::U32)),
            &n("OtherList", vec![Argument::Type(p(Primitive::U32))])
        )
        .unwrap());
}

#[test]
fn ident_t08_distinct_nominal_generic_arguments() {
    let c = ctx();
    assert!(!c
        .identical(
            &n("List", vec![Argument::Type(n("app::Position", vec![]))]),
            &n("List", vec![Argument::Type(n("app::Velocity", vec![]))]),
        )
        .unwrap());
}

#[test]
fn ident_t09_partial_already_evaluated_typed_constants() {
    let c = ctx();
    let fixed = |value| {
        n(
            "Fixed",
            vec![
                Argument::Type(p(Primitive::U8)),
                constant(Primitive::U32, value),
            ],
        )
    };
    // Both inputs represent evaluator output; this test is NOT a Cernic constant evaluator.
    assert!(c.identical(&fixed(256), &fixed(256)).unwrap());
    assert!(!c.identical(&fixed(256), &fixed(255)).unwrap());
    let wrong = n(
        "Fixed",
        vec![
            Argument::Type(p(Primitive::U8)),
            constant(Primitive::U64, 256),
        ],
    );
    assert!(matches!(
        c.canonicalize(&wrong).unwrap_err().kind,
        DiagnosticKind::ConstantType { .. }
    ));
}

#[test]
fn ident_t19_primitive_identity_does_not_use_host_width() {
    let c = ctx();
    for fixed in [Primitive::U32, Primitive::U64] {
        assert!(!c.identical(&p(Primitive::Usize), &p(fixed)).unwrap());
        assert!(!c
            .identical(
                &n("List", vec![Argument::Type(p(Primitive::Usize))]),
                &n("List", vec![Argument::Type(p(fixed))])
            )
            .unwrap());
    }
    assert!(!c
        .identical(&p(Primitive::Isize), &p(Primitive::I64))
        .unwrap());
}

#[test]
fn ident_t22_partial_resolved_import_uses_same_origin() {
    let mut c = ctx();
    c.declare(
        "ImportedPosition".into(),
        Declaration::Alias(n("app::Position", vec![])),
    )
    .unwrap();
    assert!(c
        .identical(&a("ImportedPosition"), &n("app::Position", vec![]))
        .unwrap());
    // The caller supplies the origin; module resolution is not implemented.
}

#[test]
fn primitive_identity_matrix() {
    use Primitive::*;
    let values = [
        I8, I16, I32, I64, U8, U16, U32, U64, Isize, Usize, F32, F64, Bool, Char, Unit, Never,
    ];
    let c = ctx();
    for (i, left) in values.iter().enumerate() {
        for (j, right) in values.iter().enumerate() {
            assert_eq!(c.identical(&p(*left), &p(*right)).unwrap(), i == j);
        }
    }
}

#[test]
fn nested_normalization_and_equivalence_laws() {
    let c = ctx();
    let wrap = |t| Type::Tuple(vec![Type::Array(Box::new(t), 5), p(Primitive::Bool)]);
    let values = [
        wrap(p(Primitive::U32)),
        wrap(a("Counter")),
        wrap(a("Counter2")),
    ];
    for x in &values {
        assert!(c.identical(x, x).unwrap());
        let first = c.canonicalize(x).unwrap();
        assert_eq!(first, c.canonicalize(x).unwrap());
        for y in &values {
            assert_eq!(c.identical(x, y), c.identical(y, x));
            for z in &values {
                if c.identical(x, y).unwrap() && c.identical(y, z).unwrap() {
                    assert!(c.identical(x, z).unwrap());
                }
            }
        }
    }
}

#[test]
fn diagnostics_unknown_and_duplicate_declarations() {
    let mut c = ctx();
    let unknown = c.canonicalize(&a("missing")).unwrap_err();
    assert_eq!(
        unknown.kind,
        DiagnosticKind::UnknownDeclaration("missing".into())
    );
    assert_eq!(unknown.code(), "LAB001-E001");
    assert!(unknown.to_string().contains("missing"));
    assert!(matches!(
        c.declare("Counter".into(), Declaration::Alias(p(Primitive::U64)))
            .unwrap_err()
            .kind,
        DiagnosticKind::DuplicateDeclaration(_)
    ));
    assert!(c.identical(&a("Counter"), &p(Primitive::U32)).unwrap());
    assert!(matches!(
        c.canonicalize(&a("List")).unwrap_err().kind,
        DiagnosticKind::ExpectedAlias(_)
    ));
    assert!(matches!(
        c.canonicalize(&n("Counter", vec![])).unwrap_err().kind,
        DiagnosticKind::ExpectedNominal(_)
    ));
}

#[test]
fn diagnostics_generic_arity_and_kind() {
    let c = ctx();
    for count in [0, 2] {
        let err = c
            .canonicalize(&n("List", vec![Argument::Type(p(Primitive::U8)); count]))
            .unwrap_err();
        assert_eq!(
            err.kind,
            DiagnosticKind::ArgumentCount {
                expected: 1,
                actual: count
            }
        );
    }
    let err = c
        .canonicalize(&n("List", vec![constant(Primitive::U8, 1)]))
        .unwrap_err();
    assert_eq!(
        err.kind,
        DiagnosticKind::ArgumentKind {
            expected: Parameter::Type
        }
    );
    assert_eq!(err.path, vec![PathElement::Argument(0)]);
    let bad = n(
        "Fixed",
        vec![
            Argument::Type(p(Primitive::U8)),
            Argument::Type(p(Primitive::U32)),
        ],
    );
    assert_eq!(
        c.canonicalize(&bad).unwrap_err().kind,
        DiagnosticKind::ArgumentKind {
            expected: Parameter::Const(Primitive::U32)
        }
    );
}

#[test]
fn diagnostics_constants_boundaries_and_rejected_types() {
    use Primitive::*;
    for (ty, min, max) in [
        (I8, -128, 127),
        (I16, -32768, 32767),
        (I32, i32::MIN as i128, i32::MAX as i128),
        (I64, i64::MIN as i128, i64::MAX as i128),
        (U8, 0, 255),
        (U16, 0, 65535),
        (U32, 0, u32::MAX as i128),
        (U64, 0, u64::MAX as i128),
    ] {
        let mut c = Context::default();
        c.declare(
            "C".into(),
            Declaration::Nominal {
                parameters: vec![Parameter::Const(ty)],
            },
        )
        .unwrap();
        for value in [min, max] {
            assert!(c.canonicalize(&n("C", vec![constant(ty, value)])).is_ok());
        }
        for value in [min - 1, max + 1] {
            assert_eq!(
                c.canonicalize(&n("C", vec![constant(ty, value)]))
                    .unwrap_err()
                    .kind,
                DiagnosticKind::ConstantRange { ty, value }
            );
        }
    }
    for ty in [Usize, Isize, F32, F64, Bool, Char, Unit, Never] {
        let mut c = Context::default();
        assert_eq!(
            c.declare(
                "Bad".into(),
                Declaration::Nominal {
                    parameters: vec![Parameter::Const(ty)]
                }
            )
            .unwrap_err()
            .kind,
            DiagnosticKind::UnsupportedConstantType(ty)
        );
        // Failed declaration registration is atomic.
        c.declare("Bad".into(), Declaration::Nominal { parameters: vec![] })
            .unwrap();
    }
}

#[test]
fn diagnostics_alias_cycles_and_repeated_acyclic_alias() {
    let mut c = ctx();
    c.declare("A".into(), Declaration::Alias(a("B"))).unwrap();
    c.declare(
        "B".into(),
        Declaration::Alias(Type::Array(Box::new(a("A")), 1)),
    )
    .unwrap();
    let err = c.canonicalize(&a("A")).unwrap_err();
    assert_eq!(
        err.kind,
        DiagnosticKind::AliasCycle(vec!["A".into(), "B".into(), "A".into()])
    );
    assert_eq!(err.code(), "LAB001-E009");
    assert!(c
        .canonicalize(&Type::Tuple(vec![a("Counter"), a("Counter")]))
        .is_ok());
    c.declare("Self".into(), Declaration::Alias(a("Self")))
        .unwrap();
    assert!(matches!(
        c.canonicalize(&a("Self")).unwrap_err().kind,
        DiagnosticKind::AliasCycle(_)
    ));
}

#[test]
fn diagnostics_nested_error_path() {
    let c = ctx();
    let ty = Type::Tuple(vec![Type::Array(
        Box::new(n("List", vec![Argument::Type(a("missing"))])),
        3,
    )]);
    assert_eq!(
        c.canonicalize(&ty).unwrap_err().path,
        vec![
            PathElement::TupleElement(0),
            PathElement::ArrayElement,
            PathElement::Argument(0)
        ]
    );
}

#[test]
fn diagnostics_depth_and_work_budgets() {
    let c = ctx();
    let deep = Type::Array(Box::new(Type::Array(Box::new(p(Primitive::U8)), 1)), 1);
    assert_eq!(
        c.canonicalize_with_limits(
            &deep,
            Limits {
                max_depth: 1,
                max_nodes: 20
            }
        )
        .unwrap_err()
        .kind,
        DiagnosticKind::ResourceLimit {
            resource: "depth",
            limit: 1
        }
    );
    let wide = Type::Tuple(vec![p(Primitive::U8); 20]);
    assert_eq!(
        c.canonicalize_with_limits(
            &wide,
            Limits {
                max_depth: 10,
                max_nodes: 10
            }
        )
        .unwrap_err()
        .kind,
        DiagnosticKind::ResourceLimit {
            resource: "nodes",
            limit: 10
        }
    );
    assert!(c
        .canonicalize_with_limits(
            &p(Primitive::U8),
            Limits {
                max_depth: 0,
                max_nodes: 1
            }
        )
        .is_ok());
    assert!(c
        .canonicalize_with_limits(
            &p(Primitive::U8),
            Limits {
                max_depth: 0,
                max_nodes: 0
            }
        )
        .is_err());
    assert!(c.canonicalize(&deep).is_ok());
}
