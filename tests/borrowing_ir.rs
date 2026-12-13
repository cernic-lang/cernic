//! Hand-built IR: none of these fixtures depends on source lowering.
use cernic::{
    ir::*,
    ir_validation::validate,
    semantic::{Scope, Type},
    source::Span,
};
const S: Span = Span { start: 0, end: 1 };
fn r(mutable: bool) -> Type {
    Type::I32.reference(mutable).unwrap()
}
fn inst(result: Option<(usize, Type)>, kind: InstructionKind) -> Instruction {
    Instruction {
        result: result.map(|(id, ty)| Value {
            id: ValueId(id),
            ty,
        }),
        kind,
        scope: 0,
        span: S,
    }
}
fn op(kind: InstructionKind) -> Instruction {
    inst(None, kind)
}
fn value(id: usize, ty: Type, kind: InstructionKind) -> Instruction {
    inst(Some((id, ty)), kind)
}
fn constant(id: usize) -> Instruction {
    value(id, Type::I32, InstructionKind::Const(Constant::Integer(42)))
}
fn store(p: usize, v: usize) -> Instruction {
    op(InstructionKind::Store {
        place: PlaceId(p),
        value: ValueId(v),
    })
}
fn borrow(v: usize, p: usize, mutable: bool) -> Instruction {
    value(
        v,
        r(mutable),
        InstructionKind::Borrow {
            place: PlaceId(p),
            mutable,
        },
    )
}
fn read(v: usize, p: usize) -> Instruction {
    value(
        v,
        Type::I32,
        InstructionKind::ReadRef {
            reference: PlaceId(p),
            field: None,
        },
    )
}
fn block(instructions: Vec<Instruction>, kind: TerminatorKind) -> BasicBlock {
    BasicBlock {
        instructions,
        terminator: Some(Terminator {
            kind,
            scope: 0,
            span: S,
        }),
    }
}
fn place(ty: Type) -> Place {
    Place {
        name: None,
        ty,
        mutable: true,
        kind: PlaceKind::Internal,
        scope: 0,
        span: S,
    }
}
fn base(mutable: bool) -> Program {
    Program {
        structs: vec![],
        functions: vec![Function {
            name: "f".into(),
            parameters: vec![],
            result: Type::I32,
            places: vec![place(Type::I32), place(r(mutable)), place(r(mutable))],
            scopes: vec![Scope {
                parent: None,
                span: S,
            }],
            entry: BlockId(0),
            span: S,
            blocks: vec![block(
                vec![
                    constant(0),
                    store(0, 0),
                    borrow(1, 0, mutable),
                    store(1, 1),
                    read(2, 1),
                ],
                TerminatorKind::Return(Some(ValueId(2))),
            )],
        }],
    }
}
fn rejects(p: &Program, reason: &str) {
    let error = validate(p).unwrap_err();
    assert!(error.0.contains(reason), "{error}; expected {reason}");
    assert!(ValidatedProgram::new(p.clone()).is_err());
}

#[test]
fn fabricated_origins_capabilities_and_reference_transfers() {
    for mutable in [false, true] {
        validate(&base(mutable)).unwrap();
    }
    let mut p = base(false);
    p.functions[0].blocks[0].instructions[2] =
        value(1, r(false), InstructionKind::Const(Constant::Integer(0)));
    rejects(&p, "constant is not representable");
    let mut p = base(false);
    p.functions[0].blocks[0].instructions.remove(1);
    rejects(&p, "uninitialized");
    let mut p = base(false);
    p.functions[0].places[0].kind = PlaceKind::Local;
    rejects(&p, "inactive");
    for kind in [
        InstructionKind::Destroy(PlaceId(0)),
        InstructionKind::Move(PlaceId(0)),
    ] {
        let mut p = base(false);
        let i = if matches!(kind, InstructionKind::Move(_)) {
            value(3, Type::I32, kind)
        } else {
            op(kind)
        };
        p.functions[0].blocks[0].instructions.insert(2, i);
        rejects(&p, "destroyed");
    }
    let mut p = base(true);
    p.functions[0].places[0].mutable = false;
    rejects(&p, "mutable owner");
    let mut p = base(true);
    p.functions[0].blocks[0]
        .instructions
        .insert(4, value(3, r(true), InstructionKind::Load(PlaceId(1))));
    rejects(&p, "cannot copy");
    let mut p = base(true);
    p.functions[0].blocks[0].instructions.insert(4, store(2, 1));
    rejects(&p, "consumed");
    let mut p = base(false);
    p.functions[0].blocks[0].instructions.insert(
        4,
        op(InstructionKind::WriteRef {
            reference: PlaceId(1),
            field: None,
            value: ValueId(0),
        }),
    );
    rejects(&p, "shared reference");
    let mut p = base(false);
    p.functions[0].blocks[0].instructions.splice(
        4..4,
        [
            value(
                3,
                r(true),
                InstructionKind::Reborrow {
                    parent: PlaceId(1),
                    mutable: true,
                },
            ),
            store(2, 3),
        ],
    );
    p.functions[0].places[2].ty = r(true);
    rejects(&p, "derive exclusive");
    let mut p = base(false);
    p.functions[0].result = r(false);
    rejects(&p, "borrowed return");
}

#[test]
fn reference_origins_survive_internal_places_and_ancestor_delegation() {
    for operation in [
        op(InstructionKind::Destroy(PlaceId(0))),
        store(0, 0),
        value(4, Type::I32, InstructionKind::Move(PlaceId(0))),
    ] {
        let mut p = base(false);
        p.functions[0].blocks[0].instructions.splice(
            4..4,
            [
                value(3, r(false), InstructionKind::Load(PlaceId(1))),
                store(2, 3),
                operation,
            ],
        );
        p.functions[0].blocks[0]
            .instructions
            .last_mut()
            .unwrap()
            .kind = InstructionKind::ReadRef {
            reference: PlaceId(2),
            field: None,
        };
        rejects(&p, "conflicting access");
    }
    let mut p = base(false);
    p.functions[0].places[2].ty = r(true);
    p.functions[0].blocks[0]
        .instructions
        .splice(4..4, [borrow(3, 0, true), store(2, 3)]);
    rejects(&p, "conflicting access");
    for access in [
        value(4, Type::I32, InstructionKind::Load(PlaceId(0))),
        read(4, 1),
    ] {
        let mut p = base(true);
        p.functions[0].blocks[0].instructions.splice(
            4..4,
            [
                value(
                    3,
                    r(true),
                    InstructionKind::Reborrow {
                        parent: PlaceId(1),
                        mutable: true,
                    },
                ),
                store(2, 3),
                access,
            ],
        );
        p.functions[0].blocks[0]
            .instructions
            .last_mut()
            .unwrap()
            .kind = InstructionKind::ReadRef {
            reference: PlaceId(2),
            field: None,
        };
        rejects(&p, "conflicting access");
    }
    // Even a shared descendant retains the independent exclusive ancestor.
    let mut p = base(true);
    p.functions[0].places[2].ty = r(false);
    p.functions[0].blocks[0].instructions.splice(
        4..4,
        [
            value(
                3,
                r(false),
                InstructionKind::Reborrow {
                    parent: PlaceId(1),
                    mutable: false,
                },
            ),
            store(2, 3),
            value(4, Type::I32, InstructionKind::Load(PlaceId(0))),
        ],
    );
    p.functions[0].blocks[0]
        .instructions
        .last_mut()
        .unwrap()
        .kind = InstructionKind::ReadRef {
        reference: PlaceId(2),
        field: None,
    };
    rejects(&p, "conflicting access");
}

#[test]
fn borrowed_write_protection_is_definite_balanced_and_distinct() {
    let mut valid = base(true);
    valid.functions[0].blocks[0].instructions.splice(
        4..4,
        [
            op(InstructionKind::ProtectRef(PlaceId(1))),
            op(InstructionKind::WriteRef {
                reference: PlaceId(1),
                field: None,
                value: ValueId(0),
            }),
        ],
    );
    validate(&valid).unwrap();
    let mut p = valid.clone();
    p.functions[0].blocks[0].instructions.remove(4);
    rejects(&p, "definite destination protection");
    let mut p = valid.clone();
    p.functions[0].blocks[0]
        .instructions
        .insert(4, op(InstructionKind::ProtectRef(PlaceId(1))));
    rejects(&p, "protected destination");
    let mut p = valid.clone();
    p.functions[0].blocks[0].instructions.remove(5);
    rejects(&p, "outstanding destination protection");
    let mut p = valid.clone();
    p.functions[0].blocks[0].instructions[5] = op(InstructionKind::Destroy(PlaceId(1)));
    rejects(&p, "protected assignment destination");
    let mut p = valid.clone();
    p.functions[0].blocks[0]
        .instructions
        .insert(5, borrow(4, 0, true));
    p.functions[0].blocks[0].instructions[6] = store(1, 4);
    rejects(&p, "protected reference descriptor");
    let mut p = valid.clone();
    p.functions[0].places[1].kind = PlaceKind::Local;
    p.functions[0].blocks[0]
        .instructions
        .insert(0, op(InstructionKind::Declare(PlaceId(1))));
    p.functions[0].blocks[0].instructions[5] = op(InstructionKind::Protect(PlaceId(1)));
    rejects(
        &p,
        "borrowed write requires definite destination protection",
    );
    // Protection established on just one predecessor cannot authorize a write.
    let mut p = base(true);
    p.functions[0].blocks[0].instructions.pop();
    p.functions[0].blocks[0].instructions.push(value(
        2,
        Type::Bool,
        InstructionKind::Const(Constant::Boolean(true)),
    ));
    p.functions[0].blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Branch {
        condition: ValueId(2),
        then_block: BlockId(1),
        else_block: BlockId(2),
    };
    p.functions[0].blocks.extend([
        block(
            vec![op(InstructionKind::ProtectRef(PlaceId(1)))],
            TerminatorKind::Jump(BlockId(3)),
        ),
        block(vec![], TerminatorKind::Jump(BlockId(3))),
        block(
            vec![
                constant(3),
                op(InstructionKind::WriteRef {
                    reference: PlaceId(1),
                    field: None,
                    value: ValueId(3),
                }),
            ],
            TerminatorKind::Return(Some(ValueId(3))),
        ),
    ]);
    rejects(&p, "definite destination protection");
}

#[test]
fn cyclic_origins_scope_instances_and_entry_reference_parameters() {
    let mut p = base(false);
    p.functions[0].blocks[0].instructions.pop();
    p.functions[0].blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Jump(BlockId(1));
    p.functions[0]
        .blocks
        .push(block(vec![read(2, 1)], TerminatorKind::Jump(BlockId(1))));
    validate(&p).unwrap(); // Ordinary cyclic IR is valid.
    p.functions[0].blocks[1]
        .instructions
        .extend([constant(3), store(0, 3)]);
    rejects(&p, "conflicting access"); // Future iteration needs the old origin.

    let mut p = base(false);
    p.functions[0].scopes.push(Scope {
        parent: Some(0),
        span: S,
    });
    p.functions[0].places[0].scope = 1;
    let mut enter = op(InstructionKind::EnterScope(1));
    enter.scope = 1;
    let mut exit = op(InstructionKind::ExitScope(1));
    exit.scope = 1;
    let mut instructions = vec![enter];
    instructions.extend(
        p.functions[0].blocks[0].instructions[..4]
            .iter()
            .cloned()
            .map(|mut i| {
                i.scope = 1;
                i
            }),
    );
    instructions.extend([exit, read(2, 1)]);
    p.functions[0].blocks[0] = block(instructions, TerminatorKind::Jump(BlockId(1)));
    p.functions[0]
        .blocks
        .push(block(vec![], TerminatorKind::Jump(BlockId(0))));
    // First test scope invalidation without allowing entry reentry to mask it.
    p.functions[0].blocks[1].terminator.as_mut().unwrap().kind = TerminatorKind::Return(None);
    p.functions[0].result = Type::Unit;
    rejects(&p, "conflicting access");
    // The same static borrow executes repeatedly in an ordinary loop body.
    let body = p.functions[0].blocks.remove(0);
    p.functions[0].blocks = vec![block(vec![], TerminatorKind::Jump(BlockId(1))), body];
    p.functions[0].blocks[1].terminator.as_mut().unwrap().kind = TerminatorKind::Jump(BlockId(1));
    rejects(&p, "conflicting access");

    for other_block in [false, true] {
        let mut p = base(true);
        let f = &mut p.functions[0];
        f.parameters = vec![r(true)];
        f.places[1].kind = PlaceKind::Parameter(0);
        f.places[1].mutable = false;
        f.blocks[0].instructions = vec![
            value(0, r(true), InstructionKind::Parameter(0)),
            store(1, 0),
        ];
        f.blocks[0].terminator.as_mut().unwrap().kind =
            TerminatorKind::Jump(BlockId(usize::from(other_block)));
        if other_block {
            f.blocks
                .push(block(vec![], TerminatorKind::Jump(BlockId(0))));
        }
        rejects(&p, "entry block");
    }
}

#[test]
fn borrowed_call_argument_types_are_validated_independently() {
    let mut p = base(false);
    let mut callee = p.functions[0].clone();
    callee.name = "callee".into();
    callee.parameters = vec![r(true)];
    callee.places[1].ty = r(true);
    callee.places[1].kind = PlaceKind::Parameter(0);
    callee.places[1].mutable = false;
    callee.blocks[0].instructions = vec![
        value(0, r(true), InstructionKind::Parameter(0)),
        store(1, 0),
        read(2, 1),
    ];
    p.functions.push(callee);
    p.functions[0].blocks[0].instructions.push(value(
        3,
        Type::I32,
        InstructionKind::Call {
            function: FunctionId(1),
            arguments: vec![ValueId(1)],
        },
    ));
    rejects(&p, "call argument type mismatch");
}

#[test]
fn elaborated_cleanup_cannot_invalidate_a_live_borrow() {
    let mut p = base(false);
    p.structs.push(cernic::semantic::StructType {
        name: "R".into(),
        fields: vec![("id".into(), Type::I32)],
        destructor: Some(1),
    });
    let f = &mut p.functions[0];
    f.result = Type::Unit;
    f.scopes.push(Scope {
        parent: Some(0),
        span: S,
    });
    f.places[0].ty = Type::Struct(0);
    f.places[0].scope = 1;
    f.places[1].ty = Type::Struct(0).reference(false).unwrap();
    let mut instructions = vec![
        op(InstructionKind::EnterScope(1)),
        constant(0),
        value(
            1,
            Type::Struct(0),
            InstructionKind::Construct {
                nominal: 0,
                fields: vec![ValueId(0)],
            },
        ),
        op(InstructionKind::Initialize {
            place: PlaceId(0),
            value: ValueId(1),
        }),
        value(
            2,
            f.places[1].ty,
            InstructionKind::Borrow {
                place: PlaceId(0),
                mutable: false,
            },
        ),
        store(1, 2),
        op(InstructionKind::Cleanup(PlaceId(0))),
        op(InstructionKind::ExitScope(1)),
    ];
    for i in &mut instructions {
        i.scope = 1;
    }
    instructions.push(value(
        3,
        Type::I32,
        InstructionKind::ReadRef {
            reference: PlaceId(1),
            field: Some(0),
        },
    ));
    f.blocks = vec![block(instructions, TerminatorKind::Return(None))];
    let mut receiver = place(Type::Struct(0));
    receiver.kind = PlaceKind::Receiver;
    receiver.mutable = false;
    p.functions.push(Function {
        name: "drop_R".into(),
        parameters: vec![Type::Struct(0)],
        result: Type::Unit,
        places: vec![receiver],
        scopes: vec![Scope {
            parent: None,
            span: S,
        }],
        entry: BlockId(0),
        span: S,
        blocks: vec![block(
            vec![op(InstructionKind::Receiver(PlaceId(0)))],
            TerminatorKind::Return(None),
        )],
    });
    rejects(&p, "conflicting access");
    // Move the last read before cleanup: the same independently built IR is valid.
    let read = p.functions[0].blocks[0].instructions.pop().unwrap();
    let mut read = read;
    read.scope = 1;
    p.functions[0].blocks[0].instructions.insert(6, read);
    validate(&p).unwrap();
}

// The same static child has two possible exclusive parents (same or distinct
// origins). A possible parent must not restore access to a live descendant.
fn joined_reborrow(distinct: bool, conflicting: bool) -> Program {
    let mut p = base(true);
    let f = &mut p.functions[0];
    f.places = vec![
        place(Type::I32),
        place(Type::I32),
        place(r(true)),
        place(r(true)),
        place(r(true)),
        place(r(false)),
    ];
    f.blocks = vec![
        block(
            vec![
                constant(0),
                store(0, 0),
                store(1, 0),
                borrow(1, 0, true),
                store(2, 1),
                value(
                    2,
                    Type::Bool,
                    InstructionKind::Const(Constant::Boolean(true)),
                ),
            ],
            TerminatorKind::Branch {
                condition: ValueId(2),
                then_block: BlockId(1),
                else_block: BlockId(2),
            },
        ),
        block(
            vec![
                value(
                    3,
                    r(true),
                    InstructionKind::Reborrow {
                        parent: PlaceId(2),
                        mutable: true,
                    },
                ),
                store(3, 3),
            ],
            TerminatorKind::Jump(BlockId(3)),
        ),
        block(
            vec![
                if distinct {
                    borrow(4, 1, true)
                } else {
                    value(
                        4,
                        r(true),
                        InstructionKind::Reborrow {
                            parent: PlaceId(2),
                            mutable: true,
                        },
                    )
                },
                store(3, 4),
            ],
            TerminatorKind::Jump(BlockId(3)),
        ),
        block(
            vec![
                value(
                    5,
                    r(true),
                    InstructionKind::Reborrow {
                        parent: PlaceId(3),
                        mutable: true,
                    },
                ),
                store(4, 5),
                value(
                    6,
                    r(false),
                    InstructionKind::Reborrow {
                        parent: PlaceId(4),
                        mutable: false,
                    },
                ),
                store(5, 6),
            ],
            TerminatorKind::Return(Some(ValueId(8))),
        ),
    ];
    let tail = &mut f.blocks[3].instructions;
    if conflicting {
        tail.extend([read(7, 3), read(8, 5)]);
    } else {
        tail.extend([read(7, 5), read(8, 3)]);
    }
    p
}

#[test]
fn possible_parent_joins_do_not_release_live_nested_children() {
    for distinct in [false, true] {
        rejects(&joined_reborrow(distinct, true), "conflicting access");
        validate(&joined_reborrow(distinct, false)).unwrap();
    }
}

// Root-scope internal places deliberately avoid lexical scope-exit rejection.
// This graph has NO cyclic parent relationship: the repeated instruction is
// either a root Borrow or a Reborrow of a stable parameter-like root capability.
fn repeated_loan(reborrow: bool, mutable: bool, overlap: bool) -> Program {
    let mut p = base(mutable);
    let f = &mut p.functions[0];
    f.places = vec![
        place(Type::I32),
        place(Type::I32),
        place(r(mutable)),
        place(r(mutable)),
        place(r(mutable)),
    ];
    let mut entry = vec![
        constant(0),
        store(0, 0),
        store(1, 0),
        borrow(1, 1, mutable),
        store(3, 1),
    ];
    if reborrow {
        entry.extend([borrow(2, 0, mutable), store(2, 2)]);
    }
    let creation = if reborrow {
        value(
            4,
            r(mutable),
            InstructionKind::Reborrow {
                parent: PlaceId(2),
                mutable,
            },
        )
    } else {
        borrow(4, 0, mutable)
    };
    let transfer = if mutable {
        InstructionKind::Move(PlaceId(4))
    } else {
        InstructionKind::Load(PlaceId(4))
    };
    f.blocks = vec![block(entry, TerminatorKind::Jump(BlockId(1)))];
    if overlap {
        f.blocks.extend([
            block(
                vec![
                    creation,
                    store(4, 4),
                    value(
                        5,
                        Type::Bool,
                        InstructionKind::Const(Constant::Boolean(true)),
                    ),
                ],
                TerminatorKind::Branch {
                    condition: ValueId(5),
                    then_block: BlockId(2),
                    else_block: BlockId(3),
                },
            ),
            block(
                vec![value(6, r(mutable), transfer), store(3, 6)],
                TerminatorKind::Jump(BlockId(1)),
            ),
            block(
                vec![read(7, 4), read(8, 3)],
                TerminatorKind::Return(Some(ValueId(8))),
            ),
        ]);
    } else {
        f.blocks.push(block(
            vec![
                read(3, 3),
                creation,
                store(4, 4),
                value(6, r(mutable), transfer),
                store(3, 6),
            ],
            TerminatorKind::Jump(BlockId(1)),
        ));
    }
    p
}

#[test]
fn repeated_static_instructions_do_not_equal_dynamic_exclusive_capabilities() {
    for reborrow in [false, true] {
        rejects(&repeated_loan(reborrow, true, true), "conflicting access");
        validate(&repeated_loan(reborrow, true, false)).unwrap();
        // Overlapping dynamic executions are legal for shared-only capabilities.
        validate(&repeated_loan(reborrow, false, true)).unwrap();
    }
}

#[test]
fn potential_access_identity_union_cannot_hide_parent_transfer() {
    // On the left q would hold root A while its child B remains live in c;
    // on the right q holds B and c is reinitialized to independent C. Thus
    // neither uninitialized nor moved-from state masks the attempted exemption
    // of B from accesses through q's possible {A,B} identities at the join.
    let mut p = base(true);
    let f = &mut p.functions[0];
    f.places = vec![
        place(Type::I32),
        place(r(true)),
        place(r(true)),
        place(r(true)),
        place(Type::I32),
    ];
    f.blocks[0].instructions.pop();
    f.blocks[0].instructions.extend([
        store(4, 0),
        value(
            3,
            r(true),
            InstructionKind::Reborrow {
                parent: PlaceId(1),
                mutable: true,
            },
        ),
        store(2, 3),
        value(
            4,
            Type::Bool,
            InstructionKind::Const(Constant::Boolean(true)),
        ),
    ]);
    f.blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Branch {
        condition: ValueId(4),
        then_block: BlockId(1),
        else_block: BlockId(2),
    };
    f.blocks.extend([
        block(
            vec![
                value(5, r(true), InstructionKind::Move(PlaceId(1))),
                store(3, 5),
            ],
            TerminatorKind::Jump(BlockId(3)),
        ),
        block(
            vec![
                value(6, r(true), InstructionKind::Move(PlaceId(2))),
                store(3, 6),
                borrow(7, 4, true),
                store(2, 7),
            ],
            TerminatorKind::Jump(BlockId(3)),
        ),
        block(
            vec![read(8, 3), read(9, 2)],
            TerminatorKind::Return(Some(ValueId(9))),
        ),
    ]);
    rejects(&p, "parent reference");
}
