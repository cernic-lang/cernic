use cernic::{
    aggregate::ProjectionPath,
    ir::*,
    ir_validation::validate,
    semantic::{BorrowedReturnContract, ReturnOrigin, Scope, Type},
    source::Span,
    static_data::{StaticData, StaticId, StaticValue},
};
const SPAN: Span = Span { start: 0, end: 0 };
fn fixture() -> Program {
    Program {
        arrays: vec![],
        structs: vec![],
        statics: vec![StaticData {
            id: StaticId(0),
            name: "S".into(),
            ty: Type::I32,
            span: SPAN,
            initializer: vec![StaticValue {
                ty: Type::I32,
                primitive: Some(Constant::Integer(42)),
            }],
        }],
        functions: vec![Function {
            accesses: Vec::new(),
            name: "f".into(),
            parameters: vec![],
            result: Type::I32.reference(false).unwrap(),
            borrowed_return: Some(BorrowedReturnContract {
                origin: ReturnOrigin::Static(StaticId(0)),
                field: ProjectionPath::EMPTY,
            }),
            places: vec![],
            scopes: vec![Scope {
                parent: None,
                span: SPAN,
            }],
            entry: BlockId(0),
            span: SPAN,
            blocks: vec![BasicBlock {
                instructions: vec![Instruction {
                    result: Some(Value {
                        id: ValueId(0),
                        ty: Type::I32.reference(false).unwrap(),
                    }),
                    kind: InstructionKind::StaticRef {
                        storage: StaticId(0),
                        field: ProjectionPath::EMPTY,
                    },
                    scope: 0,
                    span: SPAN,
                }],
                terminator: Some(Terminator {
                    kind: TerminatorKind::Return(Some(ValueId(0))),
                    scope: 0,
                    span: SPAN,
                }),
            }],
        }],
    }
}
fn invalid(p: Program, reason: &str) {
    let e = validate(&p).unwrap_err();
    assert!(e.0.contains(reason), "{e:?}; expected {reason}");
}
#[test]
fn independent_static_identities_and_types_are_checked_before_indexing() {
    validate(&fixture()).unwrap();
    let mut p = fixture();
    p.statics[0].id = StaticId(usize::MAX);
    invalid(p, "identity");
    let mut p = fixture();
    let mut s = p.statics[0].clone();
    s.id = StaticId(1);
    p.statics.push(s);
    invalid(p, "duplicate static");
    let mut p = fixture();
    p.statics[0].ty = Type::Struct(usize::MAX);
    invalid(p, "declared type");
    let mut p = fixture();
    p.functions[0].blocks[0].instructions[0].kind = InstructionKind::StaticRef {
        storage: StaticId(usize::MAX),
        field: ProjectionPath::EMPTY,
    };
    invalid(p, "static-reference identity");
    let mut p = fixture();
    p.functions[0].borrowed_return.as_mut().unwrap().origin =
        ReturnOrigin::Static(StaticId(usize::MAX));
    invalid(p, "return origin identity");
}
#[test]
fn independent_primitive_static_encoding_and_reference_authority() {
    for (ty, value) in [
        (Type::I32, Constant::Integer(i128::MAX)),
        (Type::U32, Constant::Integer(-1)),
        (Type::Bool, Constant::Integer(2)),
        (Type::Unit, Constant::Integer(0)),
        (Type::I64, Constant::Boolean(true)),
    ] {
        let mut p = fixture();
        p.functions.clear();
        p.statics[0].ty = ty;
        p.statics[0].initializer[0] = StaticValue {
            ty,
            primitive: Some(value),
        };
        invalid(p, "primitive value");
    }
    let mut p = fixture();
    p.functions[0].blocks[0].instructions[0]
        .result
        .as_mut()
        .unwrap()
        .ty = Type::I32.reference(true).unwrap();
    invalid(p, "result type");
    let mut p = fixture();
    p.functions[0].result = Type::I32.reference(true).unwrap();
    invalid(p, "shared results only");
    let mut p = fixture();
    p.statics[0].ty = Type::I32.reference(false).unwrap();
    invalid(p, "ineligible static");
    let mut p = fixture();
    p.functions[0].blocks[0].instructions[0].kind = InstructionKind::StaticRef {
        storage: StaticId(0),
        field: ProjectionPath::single(0),
    };
    invalid(p, "field projection");
}
fn aggregate() -> Program {
    let mut p = fixture();
    p.functions.clear();
    p.structs = vec![
        cernic::semantic::StructType {
            variants: None,
            copy: false,
            destructor: None,
            name: "P".into(),
            fields: vec![("x".into(), Type::I32)],
        },
        cernic::semantic::StructType {
            variants: None,
            copy: false,
            destructor: None,
            name: "Q".into(),
            fields: vec![("x".into(), Type::I32)],
        },
    ];
    p.arrays = vec![cernic::semantic::ArrayType {
        element: Type::Struct(0),
        length: 1,
    }];
    p.statics[0].ty = Type::Array(0);
    p.statics[0].initializer = vec![
        StaticValue {
            ty: Type::Array(0),
            primitive: None,
        },
        StaticValue {
            ty: Type::Struct(0),
            primitive: None,
        },
        StaticValue {
            ty: Type::I32,
            primitive: Some(Constant::Integer(42)),
        },
    ];
    p
}
#[test]
fn independent_initializer_completeness_nominal_identity_and_child_order() {
    validate(&aggregate()).unwrap();
    let mut p = aggregate();
    p.statics[0].initializer.pop();
    invalid(p, "incomplete");
    let mut p = aggregate();
    p.statics[0].initializer[1].ty = Type::Struct(1);
    invalid(p, "nominal identity");
    let mut p = aggregate();
    p.arrays[0].length = 2;
    invalid(p, "incomplete");
    let mut p = aggregate();
    p.arrays[0].length = 0;
    invalid(p, "excess");
    let mut p = aggregate();
    p.statics[0].initializer[2].ty = Type::U32;
    invalid(p, "type or nominal");
    let mut p = aggregate();
    p.statics[0].initializer[0].primitive = Some(Constant::Unit);
    invalid(p, "requires children");
    let mut p = aggregate();
    p.structs[0].destructor = Some(123);
    invalid(p, "ineligible static");
    let mut p = aggregate();
    p.statics[0].initializer = vec![];
    invalid(p, "incomplete");
}
#[test]
fn independent_static_return_origins_and_calls_cannot_be_forged() {
    let mut p = fixture();
    let mut t = p.statics[0].clone();
    t.id = StaticId(1);
    t.name = "T".into();
    p.statics.push(t);
    p.functions[0].blocks[0].instructions[0].kind = InstructionKind::StaticRef {
        storage: StaticId(1),
        field: ProjectionPath::EMPTY,
    };
    invalid(p, "declared origin");
    let mut p = fixture();
    let mut t = p.statics[0].clone();
    t.id = StaticId(1);
    t.name = "T".into();
    p.statics.push(t);
    let mut g = p.functions[0].clone();
    g.name = "g".into();
    g.borrowed_return.as_mut().unwrap().origin = ReturnOrigin::Static(StaticId(1));
    g.blocks[0].instructions[0].kind = InstructionKind::Call {
        function: FunctionId(0),
        arguments: vec![],
    };
    p.functions.push(g);
    invalid(p, "declared origin");
    let mut p = fixture();
    let mut g = p.functions[0].clone();
    g.name = "g".into();
    g.blocks[0].instructions[0].kind = InstructionKind::Call {
        function: FunctionId(0),
        arguments: vec![],
    };
    p.functions.push(g);
    validate(&p).unwrap();
}
#[test]
fn independent_static_resource_limits_reject_before_native_expansion() {
    let mut deep = fixture();
    deep.functions.clear();
    deep.structs = (0..65)
        .map(|id| cernic::semantic::StructType {
            variants: None,
            copy: false,
            destructor: None,
            name: format!("S{id}"),
            fields: vec![(
                "x".into(),
                if id == 0 {
                    Type::I32
                } else {
                    Type::Struct(id - 1)
                },
            )],
        })
        .collect();
    deep.statics[0].ty = Type::Struct(64);
    invalid(deep, "depth resource");
    let mut p = fixture();
    p.functions.clear();
    p.statics[0].initializer = vec![
        StaticValue {
            ty: Type::Unit,
            primitive: Some(Constant::Unit)
        };
        4097
    ];
    invalid(p, "subobject resource");
    let mut p = fixture();
    p.functions.clear();
    p.statics = (0..4097)
        .map(|id| {
            let mut s = p.statics[0].clone();
            s.id = StaticId(id);
            s.name = format!("S{id}");
            s
        })
        .collect();
    invalid(p, "declaration resource");
    let mut p = aggregate();
    p.structs[0].fields[0].1 = Type::Struct(0);
    invalid(p, "recursive");
    let mut p = aggregate();
    p.statics[0].initializer[1].ty = Type::Struct(usize::MAX);
    invalid(p, "nominal identity");
}

#[test]
fn independent_cumulative_static_bytes_cannot_trust_source_counters() {
    let mut p = fixture();
    p.functions.clear();
    p.arrays = vec![cernic::semantic::ArrayType {
        element: Type::U64,
        length: 1024,
    }];
    let mut initializer = vec![StaticValue {
        ty: Type::Array(0),
        primitive: None,
    }];
    initializer.extend((0..1024).map(|_| StaticValue {
        ty: Type::U64,
        primitive: Some(Constant::Integer(42)),
    }));
    p.statics = (0..128)
        .map(|id| StaticData {
            id: StaticId(id),
            name: format!("S{id}"),
            ty: Type::Array(0),
            span: SPAN,
            initializer: initializer.clone(),
        })
        .collect();
    validate(&p).unwrap();
    p.statics.push(StaticData {
        id: StaticId(128),
        name: "EXTRA".into(),
        ty: Type::Unit,
        span: SPAN,
        initializer: vec![StaticValue {
            ty: Type::Unit,
            primitive: Some(Constant::Unit),
        }],
    });
    invalid(p, "cumulative static data");
}

#[test]
fn independent_static_paths_and_local_parameter_origins_remain_exact() {
    let mut p = fixture();
    p.functions[0].parameters = vec![Type::I32.reference(false).unwrap()];
    p.functions[0].places = vec![Place {
        name: Some("p".into()),
        ty: Type::I32.reference(false).unwrap(),
        mutable: false,
        kind: PlaceKind::Parameter(0),
        scope: 0,
        span: SPAN,
    }];
    p.functions[0].blocks[0].instructions[0].kind = InstructionKind::Parameter(0);
    invalid(p, "declared origin");
    let mut p = fixture();
    p.functions[0].places = vec![Place {
        name: Some("local".into()),
        ty: Type::I32,
        mutable: false,
        kind: PlaceKind::Local,
        scope: 0,
        span: SPAN,
    }];
    p.functions[0].blocks[0].instructions = vec![
        Instruction {
            result: None,
            kind: InstructionKind::Declare(PlaceId(0)),
            scope: 0,
            span: SPAN,
        },
        Instruction {
            result: Some(Value {
                id: ValueId(1),
                ty: Type::I32,
            }),
            kind: InstructionKind::Const(Constant::Integer(42)),
            scope: 0,
            span: SPAN,
        },
        Instruction {
            result: None,
            kind: InstructionKind::Store {
                place: PlaceId(0),
                value: ValueId(1),
            },
            scope: 0,
            span: SPAN,
        },
        Instruction {
            result: Some(Value {
                id: ValueId(0),
                ty: Type::I32.reference(false).unwrap(),
            }),
            kind: InstructionKind::Borrow {
                place: PlaceId(0),
                field: ProjectionPath::EMPTY,
                mutable: false,
            },
            scope: 0,
            span: SPAN,
        },
    ];
    invalid(p, "declared origin");
    let mut p = fixture();
    p.arrays = vec![cernic::semantic::ArrayType {
        element: Type::I32,
        length: 1,
    }];
    p.statics[0].ty = Type::Array(0);
    p.statics[0].initializer.insert(
        0,
        StaticValue {
            ty: Type::Array(0),
            primitive: None,
        },
    );
    p.functions[0].borrowed_return.as_mut().unwrap().field = ProjectionPath::index(0);
    p.functions[0].blocks[0].instructions[0].kind = InstructionKind::StaticRef {
        storage: StaticId(0),
        field: ProjectionPath::index(0),
    };
    validate(&p).unwrap();
    p.functions[0].blocks[0].instructions[0].kind = InstructionKind::StaticRef {
        storage: StaticId(0),
        field: ProjectionPath::index(1),
    };
    invalid(p, "out of bounds");
}
