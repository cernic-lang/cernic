use cernic::{
    aggregate::ProjectionPath,
    enums::{ObservationSource as O, VariantId},
    ir::*,
    ir_validation::validate,
    semantic::{Scope, StructType, Type},
    source::{Source, Span},
    static_data::{StaticData, StaticId, StaticValue},
};
const SPAN: Span = Span { start: 0, end: 1 };
fn nominal(name: &str) -> StructType {
    StructType {
        name: name.into(),
        variants: Some(vec!["A".into(), "B".into()]),
        fields: vec![],
        copy: false,
        destructor: None,
    }
}
fn inst(id: usize, ty: Type, kind: InstructionKind) -> Instruction {
    Instruction {
        result: Some(Value {
            id: ValueId(id),
            ty,
        }),
        kind,
        scope: 0,
        span: SPAN,
    }
}
fn effect(kind: InstructionKind) -> Instruction {
    Instruction {
        result: None,
        kind,
        scope: 0,
        span: SPAN,
    }
}
fn term(kind: TerminatorKind) -> Option<Terminator> {
    Some(Terminator {
        kind,
        scope: 0,
        span: SPAN,
    })
}
fn variant(id: usize, n: usize, v: usize) -> Instruction {
    inst(
        id,
        Type::Enum(n),
        InstructionKind::Const(Constant::Enum(VariantId {
            nominal: n,
            index: v,
        })),
    )
}
fn observe(id: usize, n: usize, source: O) -> Instruction {
    inst(
        id,
        Type::EnumObservation(n),
        InstructionKind::EnumObserve(Box::new(source)),
    )
}
fn base() -> Program {
    Program {
        statics: vec![],
        arrays: vec![],
        structs: vec![nominal("E"), nominal("F")],
        functions: vec![Function {
            name: "f".into(),
            accesses: vec![],
            parameters: vec![],
            result: Type::Bool,
            borrowed_return: None,
            places: vec![],
            scopes: vec![Scope {
                parent: None,
                span: SPAN,
            }],
            entry: BlockId(0),
            span: SPAN,
            blocks: vec![BasicBlock {
                instructions: vec![
                    variant(0, 0, 0),
                    observe(1, 0, O::Value(ValueId(0))),
                    variant(2, 0, 1),
                    observe(3, 0, O::Value(ValueId(2))),
                    inst(
                        4,
                        Type::Bool,
                        InstructionKind::Binary {
                            op: BinaryOp::Eq,
                            left: ValueId(1),
                            right: ValueId(3),
                        },
                    ),
                ],
                terminator: term(TerminatorKind::Return(Some(ValueId(4)))),
            }],
        }],
    }
}
fn rejects(p: &Program, message: &str) {
    let e = validate(p).unwrap_err();
    assert!(e.0.contains(message), "{e}; expected {message}");
    assert!(ValidatedProgram::new(p.clone()).is_err());
}
fn source(text: &str) -> Program {
    cernic::lowering::lower(&cernic::check(&Source::new("enum IR", text)).unwrap())
        .unwrap()
        .program()
        .clone()
}

#[test]
fn handbuilt_enum_construction_observation_and_equality_are_valid() {
    validate(&base()).unwrap();
}

#[test]
fn unknown_cross_nominal_and_integer_fabrication_are_rejected() {
    for (constant, ty) in [
        (
            Constant::Enum(VariantId {
                nominal: 9,
                index: 0,
            }),
            Type::Enum(9),
        ),
        (
            Constant::Enum(VariantId {
                nominal: 0,
                index: 2,
            }),
            Type::Enum(0),
        ),
        (
            Constant::Enum(VariantId {
                nominal: 1,
                index: 0,
            }),
            Type::Enum(0),
        ),
        (Constant::Integer(0), Type::Enum(0)),
        (Constant::Integer(0), Type::EnumObservation(0)),
        (
            Constant::Enum(VariantId {
                nominal: 0,
                index: 0,
            }),
            Type::U32,
        ),
    ] {
        let mut p = base();
        p.functions[0].blocks[0].instructions[0] = inst(0, ty, InstructionKind::Const(constant));
        rejects(&p, "constant is not representable");
    }
    let mut p = base();
    p.functions[0].blocks[0].instructions[0] = inst(
        0,
        Type::Struct(0),
        InstructionKind::Construct {
            nominal: 0,
            fields: vec![],
        },
    );
    rejects(&p, "enum");
}

#[test]
fn observation_cannot_fabricate_enum_ownership_or_escape() {
    for value in [0, 1] {
        let mut p = base();
        p.functions[0].blocks[0].instructions[4] = inst(
            4,
            Type::I32,
            InstructionKind::Convert {
                value: ValueId(value),
                destination: Type::I32,
                policy: cernic::integer::ConversionPolicy::Checked,
            },
        );
        rejects(&p, "integer operand");
    }
    let mut p = base();
    p.functions[0].blocks[0].instructions[1]
        .result
        .as_mut()
        .unwrap()
        .ty = Type::Enum(0);
    rejects(&p, "result type");
    let mut p = base();
    p.functions[0].result = Type::EnumObservation(0);
    rejects(&p, "invalid nominal");
    let mut p = base();
    p.functions[0].places.push(Place {
        name: Some("exposed".into()),
        ty: Type::EnumObservation(0),
        mutable: false,
        kind: PlaceKind::Local,
        scope: 0,
        span: SPAN,
    });
    rejects(&p, "exposed enum observation");
    let mut p = base();
    p.functions[0].blocks[0].instructions[2] = variant(2, 1, 0);
    p.functions[0].blocks[0].instructions[3] = observe(3, 1, O::Value(ValueId(2)));
    rejects(&p, "operand type");
    let mut p = base();
    p.functions[0].blocks[0].instructions[4]
        .result
        .as_mut()
        .unwrap()
        .ty = Type::Enum(0);
    rejects(&p, "result type");
    for op in [
        BinaryOp::Add,
        BinaryOp::BitAnd,
        BinaryOp::ShiftLeft,
        BinaryOp::Lt,
    ] {
        let mut p = base();
        p.functions[0].blocks[0].instructions[4].kind = InstructionKind::Binary {
            op,
            left: ValueId(1),
            right: ValueId(3),
        };
        rejects(
            &p,
            if op == BinaryOp::ShiftLeft {
                "integer"
            } else {
                "invalid binary operand type"
            },
        );
    }
}

#[test]
fn observation_operands_require_availability_and_single_owner_consumption() {
    for operand in [1, 9] {
        let mut p = base();
        p.functions[0].blocks[0].instructions[1] = observe(1, 0, O::Value(ValueId(operand)));
        rejects(&p, "undefined");
    }
    let mut p = base();
    p.functions[0].blocks[0]
        .instructions
        .insert(2, observe(7, 0, O::Value(ValueId(0))));
    rejects(&p, "consumed twice");
    let mut p = base();
    p.functions[0].blocks.push(BasicBlock {
        instructions: vec![observe(8, 0, O::Value(ValueId(0)))],
        terminator: term(TerminatorKind::Return(None)),
    });
    rejects(&p, "another block");
    let mut p = base();
    p.functions[0].blocks.push(BasicBlock {
        instructions: vec![variant(8, 0, 99)],
        terminator: term(TerminatorKind::Return(None)),
    });
    rejects(&p, "constant is not representable");
}

#[test]
fn inspection_requires_valid_place_state_and_reference_capability() {
    let mut loan = source(
        "enum E{A}fn f()->bool{var e:E=E::A;let r:&mut E=&mut e;let b:bool=*r==E::A;return e==E::A;}",
    );
    let instructions = &mut loan.functions[0].blocks[0].instructions;
    let position = instructions
        .iter()
        .position(
            |i| matches!(&i.kind,InstructionKind::EnumObserve(s) if matches!(**s,O::Place{..})),
        )
        .unwrap();
    let read = instructions.remove(position);
    let earlier = instructions
        .iter()
        .position(
            |i| matches!(&i.kind,InstructionKind::EnumObserve(s) if matches!(**s,O::Reference{..})),
        )
        .unwrap();
    instructions.insert(earlier, read);
    rejects(&loan, "loan");
    let mut p = base();
    p.functions[0].places.push(Place {
        name: None,
        ty: Type::Enum(0),
        mutable: false,
        kind: PlaceKind::Internal,
        scope: 0,
        span: SPAN,
    });
    p.functions[0].blocks[0].instructions.insert(
        0,
        observe(
            9,
            0,
            O::Place {
                place: PlaceId(0),
                field: ProjectionPath::EMPTY,
            },
        ),
    );
    rejects(&p, "initialized");
    let mut p = base();
    p.functions[0].blocks[0].instructions.insert(
        0,
        observe(
            9,
            0,
            O::Place {
                place: PlaceId(99),
                field: ProjectionPath::EMPTY,
            },
        ),
    );
    rejects(&p, "invalid place");
    let mut p = base();
    p.functions[0].places.push(Place {
        name: None,
        ty: Type::Enum(0),
        mutable: false,
        kind: PlaceKind::Internal,
        scope: 0,
        span: SPAN,
    });
    p.functions[0].blocks[0].instructions.insert(
        0,
        observe(
            9,
            0,
            O::Reference {
                reference: PlaceId(0),
                field: ProjectionPath::EMPTY,
            },
        ),
    );
    rejects(&p, "reference descriptor");
    let mut p = source("enum E{A}fn f()->bool{let e:E=E::A;let r:&E=&e;return *r==E::A;}");
    validate(&p).unwrap();
    let f = &mut p.functions[0];
    let r = f
        .places
        .iter()
        .position(|p| p.name.as_deref() == Some("r"))
        .unwrap();
    let block=f.blocks.iter_mut().find(|b|b.instructions.iter().any(|i|matches!(&i.kind,InstructionKind::EnumObserve(s) if matches!(**s,O::Reference{..})))).unwrap();
    let pos = block
        .instructions
        .iter()
        .position(
            |i| matches!(&i.kind,InstructionKind::EnumObserve(s) if matches!(**s,O::Reference{..})),
        )
        .unwrap();
    block
        .instructions
        .insert(pos, effect(InstructionKind::Destroy(PlaceId(r))));
    rejects(&p, "moved-from or destroyed");
}

#[test]
fn enum_static_initializers_require_exact_valid_variants() {
    let mut p = base();
    p.statics.push(StaticData {
        id: StaticId(0),
        name: "S".into(),
        ty: Type::Enum(0),
        initializer: vec![StaticValue {
            ty: Type::Enum(0),
            primitive: Some(Constant::Enum(VariantId {
                nominal: 0,
                index: 1,
            })),
        }],
        span: SPAN,
    });
    validate(&p).unwrap();
    for value in [
        Constant::Integer(1),
        Constant::Enum(VariantId {
            nominal: 1,
            index: 1,
        }),
        Constant::Enum(VariantId {
            nominal: 0,
            index: 9,
        }),
    ] {
        let mut bad = p.clone();
        bad.statics[0].initializer[0].primitive = Some(value);
        rejects(&bad, "static");
    }
    let mut p = base();
    p.structs.push(StructType {
        name: "S".into(),
        variants: None,
        fields: vec![("e".into(), Type::Enum(0))],
        copy: false,
        destructor: None,
    });
    p.functions[0].result = Type::Struct(2);
    p.functions[0].blocks[0] = BasicBlock {
        instructions: vec![
            variant(0, 0, 0),
            inst(
                1,
                Type::Struct(2),
                InstructionKind::Construct {
                    nominal: 2,
                    fields: vec![ValueId(0)],
                },
            ),
        ],
        terminator: term(TerminatorKind::Return(Some(ValueId(1)))),
    };
    validate(&p).unwrap();
    p.functions[0].blocks[0].instructions[0] = variant(0, 1, 0);
    rejects(&p, "initializer type");
}

#[test]
fn malformed_enum_declarations_and_variant_resource_bounds() {
    for variants in [vec![], vec!["A".into(), "A".into()], vec![String::new()]] {
        let mut p = base();
        p.structs[0].variants = Some(variants.into_iter().map(Into::into).collect());
        rejects(&p, "enum variant");
    }
    let mut p = base();
    p.structs[0].destructor = Some(0);
    rejects(&p, "destruction");
    let mut p = base();
    p.structs[0].fields.push(("x".into(), Type::I32));
    rejects(&p, "payload");
    let mut p = base();
    p.structs[0].variants = Some((0..4096).map(|i| format!("V{i}").into()).collect());
    validate(&p).unwrap();
    p.structs[0]
        .variants
        .as_mut()
        .unwrap()
        .push("overflow".into());
    rejects(&p, "4096");
    let mut p = base();
    p.structs = (0..4)
        .map(|i| StructType {
            name: format!("E{i}"),
            variants: Some((0..4096).map(|i| format!("V{i}").into()).collect()),
            ..nominal("unused")
        })
        .collect();
    validate(&p).unwrap();
    p.structs.push(nominal("extra"));
    rejects(&p, "16384");
    let mut p = base();
    p.structs = (0..4096).map(|i| nominal(&format!("E{i}"))).collect();
    validate(&p).unwrap();
    p.structs.push(nominal("extra"));
    rejects(&p, "4096");
}
