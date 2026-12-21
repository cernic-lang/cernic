use cernic::{check, ir::*, ir_validation::validate, lowering, semantic::Type, source::Source};
fn program(text: &str) -> Program {
    lowering::lower(&check(&Source::new("match IR", text)).unwrap())
        .unwrap()
        .program()
        .clone()
}
fn base() -> Program {
    program("enum E{A,B(i32)}fn f(e:E)->i32{return match e{E::A=>0,E::B(n)=>n};}")
}
fn reject(p: &Program, reason: &str) {
    let e = validate(p).unwrap_err();
    assert!(e.0.contains(reason), "{e}; {reason}");
    assert!(ValidatedProgram::new(p.clone()).is_err());
}

// This fixture is authored independently of source checking and lowering.
fn handbuilt_selection() -> Program {
    use cernic::{
        enums::{ObservationSource, PayloadKind, VariantId, VariantType},
        semantic::{Scope, StructType},
        source::Span,
    };
    let span = Span::new(0, 1);
    let instruction = |scope, result, kind| Instruction {
        scope,
        result,
        kind,
        span,
    };
    let value = |id, ty| {
        Some(Value {
            id: ValueId(id),
            ty,
        })
    };
    Program {
        arrays: vec![],
        statics: vec![],
        structs: vec![StructType {
            name: "E".into(),
            copy: false,
            destructor: None,
            fields: vec![],
            variants: Some(vec![VariantType {
                name: "V".into(),
                kind: PayloadKind::Positional,
                fields: vec![("0".into(), Type::I32)],
            }]),
        }],
        functions: vec![Function {
            name: "f".into(),
            parameters: vec![],
            result: Type::I32,
            borrowed_return: None,
            accesses: vec![],
            entry: BlockId(0),
            span,
            scopes: vec![
                Scope { parent: None, span },
                Scope {
                    parent: Some(0),
                    span,
                },
            ],
            places: vec![Place {
                name: Some("n".into()),
                ty: Type::I32,
                mutable: false,
                kind: PlaceKind::Local,
                scope: 1,
                span,
            }],
            blocks: vec![
                BasicBlock {
                    instructions: vec![
                        instruction(
                            0,
                            value(0, Type::I32),
                            InstructionKind::Const(Constant::Integer(42)),
                        ),
                        instruction(
                            0,
                            value(1, Type::Enum(0)),
                            InstructionKind::EnumConstruct {
                                variant: VariantId {
                                    nominal: 0,
                                    index: 0,
                                },
                                fields: vec![ValueId(0)],
                            },
                        ),
                        instruction(
                            0,
                            value(2, Type::EnumSelection(0, true)),
                            InstructionKind::EnumSelect {
                                source: Box::new(ObservationSource::Value(ValueId(1))),
                                consuming: true,
                            },
                        ),
                    ],
                    terminator: Some(Terminator {
                        kind: TerminatorKind::EnumSwitch {
                            selection: ValueId(2),
                            targets: vec![BlockId(1)],
                        },
                        scope: 0,
                        span,
                    }),
                },
                BasicBlock {
                    instructions: vec![
                        instruction(1, None, InstructionKind::EnterScope(1)),
                        instruction(1, None, InstructionKind::Declare(PlaceId(0))),
                        instruction(
                            1,
                            None,
                            InstructionKind::EnumBind {
                                selection: ValueId(2),
                                variant: Some(0),
                                bindings: vec![Some(PlaceId(0))],
                            },
                        ),
                        instruction(1, value(3, Type::I32), InstructionKind::Load(PlaceId(0))),
                        instruction(1, None, InstructionKind::ExitScope(1)),
                    ],
                    terminator: Some(Terminator {
                        kind: TerminatorKind::Return(Some(ValueId(3))),
                        scope: 0,
                        span,
                    }),
                },
            ],
        }],
    }
}

#[test]
fn handbuilt_capture_dispatch_transfer_and_invalid_evidence() {
    let p = handbuilt_selection();
    ValidatedProgram::new(p.clone()).unwrap();
    let mut bad = p.clone();
    bad.functions[0].blocks[1].instructions[2].kind = InstructionKind::EnumBind {
        selection: ValueId(0),
        variant: Some(0),
        bindings: vec![Some(PlaceId(0))],
    };
    reject(&bad, "selection/binding");
    let mut bad = p.clone();
    let duplicate = bad.functions[0].blocks[1].instructions[2].clone();
    bad.functions[0].blocks[1].instructions.insert(3, duplicate);
    reject(&bad, "selection/binding");
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions[2].kind = InstructionKind::Const(Constant::Integer(0));
    reject(&bad, "constant");
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions[1].kind = InstructionKind::EnumConstruct {
        variant: cernic::enums::VariantId {
            nominal: 0,
            index: 0,
        },
        fields: vec![ValueId(1)],
    };
    reject(&bad, "undefined, used before definition");
    let mut bad = p;
    bad.functions[0].blocks[1].terminator.as_mut().unwrap().kind = TerminatorKind::Jump(BlockId(1));
    reject(&bad, "selection/binding");
}
fn binding(p: &mut Program) -> &mut Instruction {
    p.functions[0]
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.instructions)
        .find(|i| {
            matches!(
                &i.kind,
                InstructionKind::EnumBind {
                    variant: Some(1),
                    ..
                }
            )
        })
        .unwrap()
}
#[test]
fn valid_protocol_and_wrong_variant_or_nominal_binding() {
    let p = base();
    validate(&p).unwrap();
    let mut bad = p.clone();
    if let InstructionKind::EnumBind { variant, .. } = &mut binding(&mut bad).kind {
        *variant = Some(0);
    }
    reject(&bad, "selection/binding");
    let mut bad = p.clone();
    binding(&mut bad).kind = InstructionKind::EnumBind {
        selection: ValueId(99999),
        variant: Some(1),
        bindings: vec![],
    };
    reject(&bad, "selection/binding");
}
#[test]
fn capture_must_immediately_dispatch_and_bind() {
    let mut p = base();
    let b = p.functions[0]
        .blocks
        .iter_mut()
        .find(|b| {
            matches!(
                b.terminator.as_ref().unwrap().kind,
                TerminatorKind::EnumSwitch { .. }
            )
        })
        .unwrap();
    let mut i = b.instructions.last().unwrap().clone();
    i.kind = InstructionKind::EndExpression;
    i.result = None;
    b.instructions.push(i);
    reject(&p, "selection/binding");
    let mut p = base();
    let b = p.functions[0]
        .blocks
        .iter_mut()
        .find(|b| {
            b.instructions
                .iter()
                .any(|i| matches!(i.kind, InstructionKind::EnumBind { .. }))
        })
        .unwrap();
    let mut i = b.instructions[0].clone();
    i.kind = InstructionKind::EndExpression;
    b.instructions.insert(1, i);
    reject(&p, "selection/binding");
}
#[test]
fn alternate_predecessor_and_stale_reentry_are_rejected() {
    let mut p = base();
    let target = p.functions[0]
        .blocks
        .iter()
        .position(|b| {
            b.instructions.iter().any(|i| {
                matches!(
                    i.kind,
                    InstructionKind::EnumBind {
                        variant: Some(1),
                        ..
                    }
                )
            })
        })
        .unwrap();
    let mut extra = BasicBlock::default();
    let mut term = p.functions[0].blocks[0].terminator.clone().unwrap();
    term.kind = TerminatorKind::Jump(BlockId(target));
    extra.terminator = Some(term);
    p.functions[0].blocks.push(extra);
    reject(&p, "selection/binding");
}
#[test]
fn readonly_cannot_bind_noncopy_or_forge_consumption() {
    let mut p = program("struct R{x:i32}enum E{B(R)}fn f(e:E)->i32{return match e{E::B(_)=>42};}");
    // A transfer flag cannot turn a borrowed place into an owned captured value.
    for i in p.functions[0]
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.instructions)
    {
        if let InstructionKind::EnumSelect { consuming, .. } = &mut i.kind {
            *consuming = true;
            i.result.as_mut().unwrap().ty = Type::EnumSelection(1, true);
        }
    }
    reject(&p, "transferred value");
}
#[test]
fn incomplete_consumption_and_duplicate_binding_destinations_reject() {
    let mut p = program("enum E{B(i32,i32)}fn f(e:E)->i32{return match move e{E::B(a,b)=>a+b};}");
    for i in p.functions[0]
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.instructions)
    {
        if let InstructionKind::EnumBind { bindings, .. } = &mut i.kind {
            bindings[1] = bindings[0];
        }
    }
    reject(&p, "selection/binding");
    let mut p = program("enum E{B(i32)}fn f(e:E)->i32{return match move e{E::B(a)=>a};}");
    for i in p.functions[0]
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.instructions)
    {
        if let InstructionKind::EnumBind { bindings, .. } = &mut i.kind {
            bindings[0] = None;
        }
    }
    reject(&p, "selection/binding");
}
#[test]
fn construction_arity_type_and_fieldless_tag_cannot_forge_payloads() {
    let original = program("enum E{A,B(i32)}fn f()->E{return E::B(42);}");
    let mut p = original.clone();
    for i in p.functions[0]
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.instructions)
    {
        if let InstructionKind::EnumConstruct { fields, .. } = &mut i.kind {
            fields.clear();
        }
    }
    reject(&p, "arity");
    let mut p = original;
    for i in p.functions[0]
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.instructions)
    {
        if let InstructionKind::EnumConstruct { variant, .. } = i.kind {
            i.kind = InstructionKind::Const(Constant::Enum(variant));
        }
    }
    reject(&p, "constant");
}
#[test]
fn static_initializer_active_children_are_complete_and_exact() {
    let original = program("enum E{A,B(i32),C(bool)}static S:E=E::B(42);");
    validate(&original).unwrap();
    let mut p = original.clone();
    p.statics[0].initializer.pop();
    reject(&p, "incomplete");
    let mut p = original.clone();
    p.statics[0].initializer[1].ty = Type::Bool;
    reject(&p, "type");
    let mut p = original.clone();
    let extra = p.statics[0].initializer[1].clone();
    p.statics[0].initializer.push(extra);
    reject(&p, "excess");
    let mut p = original;
    p.statics[0].initializer[0].primitive = Some(Constant::Enum(cernic::enums::VariantId {
        nominal: 0,
        index: 2,
    }));
    reject(&p, "type");
}
#[test]
fn selection_does_not_bypass_source_initialization() {
    let mut p = program("copy enum E{A,B(i32)}fn f(e:E)->i32{return match e{E::A=>0,E::B(n)=>n};}");
    for i in p.functions[0]
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.instructions)
    {
        if matches!(
            i.kind,
            InstructionKind::Store {
                place: PlaceId(0),
                ..
            }
        ) {
            i.kind = InstructionKind::EndExpression;
        }
    }
    reject(&p, "uninitialized");
}

#[test]
fn independent_payload_declaration_metadata_boundary() {
    use cernic::{
        enums::{PayloadKind, VariantType},
        semantic::StructType,
    };
    let mut p = Program {
        statics: vec![],
        arrays: vec![],
        functions: vec![],
        structs: vec![],
    };
    // Isolate the representation cap from source type-formation work budgets.
    for n in 0..17 {
        let count = if n == 16 { 16 } else { 1023 };
        p.structs.push(StructType {
            name: format!("E{n}"),
            copy: false,
            destructor: None,
            fields: vec![],
            variants: Some(vec![VariantType {
                name: "V".into(),
                kind: PayloadKind::Positional,
                fields: (0..count).map(|i| (i.to_string(), Type::Unit)).collect(),
            }]),
        });
    }
    validate(&p).unwrap();
    p.structs[16].variants.as_mut().unwrap()[0]
        .fields
        .push(("16".into(), Type::Unit));
    reject(&p, "payload");
}
