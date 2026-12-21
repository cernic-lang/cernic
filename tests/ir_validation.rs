use cernic::{
    ir::*,
    ir_validation::validate,
    semantic::{Scope, Type},
    source::{Source, Span},
};

const SPAN: Span = Span { start: 0, end: 1 };
fn instruction(id: usize, ty: Type, kind: InstructionKind) -> Instruction {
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
fn constant(id: usize, n: i128) -> Instruction {
    instruction(id, Type::I32, InstructionKind::Const(Constant::Integer(n)))
}
fn term(kind: TerminatorKind) -> Option<Terminator> {
    Some(Terminator {
        kind,
        scope: 0,
        span: SPAN,
    })
}
fn store(place: usize, value: usize) -> Instruction {
    Instruction {
        result: None,
        kind: InstructionKind::Store {
            place: PlaceId(place),
            value: ValueId(value),
        },
        scope: 0,
        span: SPAN,
    }
}
fn place() -> Place {
    Place {
        name: None,
        ty: Type::I32,
        mutable: true,
        kind: PlaceKind::Internal,
        scope: 0,
        span: SPAN,
    }
}
fn base() -> Program {
    Program {
        statics: vec![],
        arrays: vec![],
        structs: vec![],
        functions: vec![Function {
            accesses: Vec::new(),
            borrowed_return: None,
            name: "f".into(),
            parameters: vec![],
            result: Type::I32,
            places: vec![place()],
            scopes: vec![Scope {
                parent: None,
                span: SPAN,
            }],
            entry: BlockId(0),
            span: SPAN,
            blocks: vec![BasicBlock {
                instructions: vec![constant(0, 42)],
                terminator: term(TerminatorKind::Return(Some(ValueId(0)))),
            }],
        }],
    }
}
fn rejects(p: &Program, message: &str) {
    let error = validate(p).unwrap_err();
    assert!(error.0.contains(message), "{error}; expected {message}");
    assert!(ValidatedProgram::new(p.clone()).is_err());
}

#[test]
fn malformed_constants_results_and_widening_are_rejected() {
    for (constant, ty) in [
        (Constant::Integer(2147483648), Type::I32),
        (Constant::Integer(-1), Type::U32),
        (Constant::Integer(i128::MAX), Type::U64),
        (Constant::Boolean(true), Type::I32),
        (Constant::Unit, Type::Bool),
    ] {
        let mut p = base();
        p.functions[0].blocks[0].instructions[0] =
            instruction(0, ty, InstructionKind::Const(constant));
        rejects(&p, "constant is not representable");
    }
    let mut p = base();
    p.functions[0].blocks[0].instructions[0].result = None;
    rejects(&p, "constant has no result");
    let mut p = base();
    p.functions[0].blocks[0].instructions.push(instruction(
        1,
        Type::U64,
        InstructionKind::Widen(ValueId(0)),
    ));
    rejects(&p, "invalid widening");
    let mut p = base();
    p.functions[0].blocks[0].instructions.push(instruction(
        1,
        Type::I32,
        InstructionKind::Widen(ValueId(0)),
    ));
    rejects(&p, "invalid widening");
}

#[test]
fn malformed_place_references_loads_and_stores_are_rejected() {
    let mut p = base();
    p.functions[0].blocks[0].instructions.push(instruction(
        1,
        Type::I32,
        InstructionKind::Load(PlaceId(9)),
    ));
    rejects(&p, "invalid place reference");
    let mut p = base();
    p.functions[0].blocks[0].instructions.push(store(0, 0));
    p.functions[0].blocks[0].instructions.push(instruction(
        1,
        Type::Bool,
        InstructionKind::Load(PlaceId(0)),
    ));
    rejects(&p, "result type");
    let mut p = base();
    p.functions[0].places[0].ty = Type::Bool;
    p.functions[0].blocks[0].instructions.push(store(0, 0));
    rejects(&p, "store type");
    let mut p = base();
    let mut invalid = store(0, 0);
    invalid.result = Some(Value {
        id: ValueId(1),
        ty: Type::I32,
    });
    p.functions[0].blocks[0].instructions.push(invalid);
    rejects(&p, "result type/presence");
}

#[test]
fn malformed_unary_binary_and_call_types_are_rejected() {
    for (kind, result, message) in [
        (
            InstructionKind::Unary {
                op: UnaryOp::Not,
                value: ValueId(0),
            },
            Type::Bool,
            "unary operand",
        ),
        (
            InstructionKind::Binary {
                op: BinaryOp::Lt,
                left: ValueId(0),
                right: ValueId(0),
            },
            Type::I32,
            "result type",
        ),
        (
            InstructionKind::Call {
                function: FunctionId(9),
                arguments: vec![],
            },
            Type::I32,
            "function reference",
        ),
        (
            InstructionKind::Call {
                function: FunctionId(0),
                arguments: vec![ValueId(0)],
            },
            Type::I32,
            "argument count",
        ),
    ] {
        let mut p = base();
        p.functions[0].blocks[0]
            .instructions
            .push(instruction(1, result, kind));
        rejects(&p, message);
    }
    let mut p = cernic::lowering::lower(
        &cernic::check(&Source::new(
            "call",
            "fn f(x: bool) -> bool { return x; } fn g() -> bool { return f(true); }",
        ))
        .unwrap(),
    )
    .unwrap()
    .program()
    .clone();
    let f = &mut p.functions[1];
    f.blocks[0].instructions.insert(0, constant(999, 42));
    for i in &mut f.blocks[0].instructions {
        if let InstructionKind::Call { arguments, .. } = &mut i.kind {
            arguments[0] = ValueId(999);
        }
    }
    rejects(&p, "argument type");
    let mut p = base();
    p.functions[0].blocks[0].instructions.push(instruction(
        1,
        Type::Bool,
        InstructionKind::Const(Constant::Boolean(true)),
    ));
    p.functions[0].blocks[0].instructions.push(instruction(
        2,
        Type::I32,
        InstructionKind::Binary {
            op: BinaryOp::Add,
            left: ValueId(0),
            right: ValueId(1),
        },
    ));
    rejects(&p, "binary operand type mismatch");
}

#[test]
fn malformed_terminators_and_block_references_are_rejected() {
    let mut p = base();
    p.functions[0].blocks[0].terminator = None;
    rejects(&p, "missing terminator");
    let mut p = base();
    p.functions[0].blocks[0].terminator = term(TerminatorKind::Jump(BlockId(99)));
    rejects(&p, "invalid successor");
    let mut p = base();
    p.functions[0].blocks[0].terminator = term(TerminatorKind::Branch {
        condition: ValueId(0),
        then_block: BlockId(0),
        else_block: BlockId(0),
    });
    rejects(&p, "branch condition");
    let mut p = base();
    p.functions[0].blocks[0].terminator = term(TerminatorKind::Return(None));
    rejects(&p, "return type");
    let mut p = base();
    p.functions[0].entry = BlockId(9);
    rejects(&p, "invalid entry");
    let mut p = base();
    p.functions[0].blocks[0].terminator = term(TerminatorKind::Return(Some(ValueId(99))));
    rejects(&p, "undefined or cross-block");
}

#[test]
fn duplicate_undefined_forward_and_cross_block_values_are_rejected() {
    let mut p = base();
    p.functions[0].blocks[0].instructions.push(constant(0, 7));
    rejects(&p, "duplicate temporary");
    let mut p = base();
    p.functions[0].blocks[0].instructions.insert(
        0,
        instruction(
            1,
            Type::I32,
            InstructionKind::Unary {
                op: UnaryOp::Neg,
                value: ValueId(0),
            },
        ),
    );
    rejects(&p, "used before definition");
    let mut p = base();
    p.functions[0].blocks[0].instructions.push(store(0, 99));
    rejects(&p, "undefined");
    let mut p = base();
    p.functions[0].blocks[0].terminator = term(TerminatorKind::Jump(BlockId(1)));
    p.functions[0].blocks.push(BasicBlock {
        instructions: vec![store(0, 0)],
        terminator: term(TerminatorKind::Return(None)),
    });
    rejects(&p, "another block");
}

fn diamond() -> Program {
    let mut p = base();
    p.functions[0].blocks = vec![
        BasicBlock {
            instructions: vec![instruction(
                0,
                Type::Bool,
                InstructionKind::Const(Constant::Boolean(true)),
            )],
            terminator: term(TerminatorKind::Branch {
                condition: ValueId(0),
                then_block: BlockId(1),
                else_block: BlockId(2),
            }),
        },
        BasicBlock {
            instructions: vec![constant(1, 10), store(0, 1)],
            terminator: term(TerminatorKind::Jump(BlockId(3))),
        },
        BasicBlock {
            instructions: vec![constant(2, 20), store(0, 2)],
            terminator: term(TerminatorKind::Jump(BlockId(3))),
        },
        BasicBlock {
            instructions: vec![instruction(3, Type::I32, InstructionKind::Load(PlaceId(0)))],
            terminator: term(TerminatorKind::Return(Some(ValueId(3)))),
        },
    ];
    p
}

#[test]
fn join_initialization_intersects_all_reachable_predecessors() {
    let p = diamond();
    validate(&p).unwrap();
    let mut missing = p.clone();
    missing.functions[0].blocks[2].instructions.pop();
    // Even a literal true branch does not exempt the other structural path.
    rejects(&missing, "uninitialized place");
    let mut before_store = p.clone();
    before_store.functions[0].blocks[1].instructions.insert(
        0,
        instruction(9, Type::I32, InstructionKind::Load(PlaceId(0))),
    );
    rejects(&before_store, "uninitialized place");
    let mut unreachable = p;
    unreachable.functions[0].blocks.push(BasicBlock {
        instructions: vec![],
        terminator: term(TerminatorKind::Jump(BlockId(3))),
    });
    validate(&unreachable).unwrap();
}

#[test]
fn cycles_reach_a_fixed_point_without_self_justifying_initialization() {
    let mut p = base();
    p.functions[0].blocks[0].instructions.push(store(0, 0));
    p.functions[0].blocks[0].terminator = term(TerminatorKind::Jump(BlockId(1)));
    p.functions[0].blocks.push(BasicBlock {
        instructions: vec![
            instruction(1, Type::I32, InstructionKind::Load(PlaceId(0))),
            store(0, 1),
        ],
        terminator: term(TerminatorKind::Jump(BlockId(1))),
    });
    validate(&p).unwrap();
    p.functions[0].blocks[0].instructions.pop();
    rejects(&p, "uninitialized place");
}

#[test]
fn incoming_parameters_and_scope_metadata_are_validated() {
    let mut p = base();
    p.functions[0].parameters.push(Type::I32);
    rejects(&p, "missing parameter place");
    p.functions[0].places[0].kind = PlaceKind::Parameter(0);
    p.functions[0].places[0].mutable = false;
    rejects(&p, "missing incoming parameter");
    p.functions[0].blocks[0]
        .instructions
        .insert(0, instruction(9, Type::I32, InstructionKind::Parameter(0)));
    validate(&p).unwrap();
    p.functions[0].blocks[0]
        .instructions
        .insert(0, instruction(10, Type::I32, InstructionKind::Parameter(0)));
    rejects(&p, "duplicate incoming parameter");
    let mut p = base();
    p.functions[0].scopes.push(Scope {
        parent: Some(1),
        span: SPAN,
    });
    rejects(&p, "scope parent");
    let mut p = base();
    p.functions[0].places[0].scope = 9;
    rejects(&p, "place scope");
}

fn enter_scope(scope: usize) -> Instruction {
    Instruction {
        result: None,
        kind: InstructionKind::EnterScope(scope),
        scope,
        span: SPAN,
    }
}

#[test]
fn scope_reentry_kills_prior_iteration_and_descendant_initialization() {
    let source = Source::new(
        "scope",
        "fn f() -> i32 { var n: i32 = 0; loop { let x: i32 = 42; if n == 1 { return x; } n = n + 1; } }",
    );
    let valid = cernic::lowering::lower(&cernic::check(&source).unwrap()).unwrap();
    let mut p = valid.program().clone();
    validate(&p).unwrap();
    // Remove the local's initialization; a declaration does not create a value.
    for block in &mut p.functions[0].blocks {
        block.instructions.retain(|i| {
            !matches!(
                i.kind,
                InstructionKind::Store {
                    place: PlaceId(1),
                    ..
                }
            )
        });
    }
    rejects(&p, "uninitialized place");
    let mut p = valid.program().clone();
    for block in &mut p.functions[0].blocks {
        block
            .instructions
            .retain(|i| !matches!(i.kind, InstructionKind::ExitScope(_)));
    }
    assert!(validate(&p).is_err());
    let mut p = valid.program().clone();
    for block in &mut p.functions[0].blocks {
        block
            .instructions
            .retain(|i| !matches!(i.kind, InstructionKind::EnterScope(_)));
    }
    assert!(validate(&p).is_err());
    let mut p = base();
    p.functions[0].blocks[0]
        .instructions
        .insert(0, enter_scope(0));
    rejects(&p, "invalid scope entry");
}

#[test]
fn cyclic_joins_zero_iteration_and_unreachable_predecessors() {
    let mut p = diamond();
    // Header has entry, back-edge and (later) unreachable predecessors.
    p.functions[0].blocks[0].terminator = term(TerminatorKind::Jump(BlockId(3)));
    p.functions[0].blocks[3].terminator = term(TerminatorKind::Jump(BlockId(1)));
    rejects(&p, "uninitialized place"); // A later iteration cannot justify entry.
    p.functions[0].blocks[0]
        .instructions
        .extend([constant(9, 3), store(0, 9)]);
    validate(&p).unwrap(); // Unreachable bb2 does not weaken the header.
    p.functions[0].blocks[2].instructions.clear();
    validate(&p).unwrap();
    // Cross-block temporaries remain invalid even across back edges.
    p.functions[0].blocks[1].instructions = vec![store(0, 3)];
    rejects(&p, "another block");

    let mut p = diamond();
    p.functions[0].blocks[2].instructions.clear();
    p.functions[0].blocks[1].terminator = term(TerminatorKind::Jump(BlockId(0)));
    // Keep bb0 as the repeatable loop header, with a separate ABI entry.
    p.functions[0].entry = BlockId(4);
    p.functions[0].blocks.push(BasicBlock {
        instructions: vec![],
        terminator: term(TerminatorKind::Jump(BlockId(0))),
    });
    // The zero-iteration path bb0 -> bb2 -> bb3 has no initialization.
    rejects(&p, "uninitialized place");
    // The loop header remains anchored by its first incoming path.
    p.functions[0].blocks[0].instructions.insert(
        0,
        instruction(8, Type::I32, InstructionKind::Load(PlaceId(0))),
    );
    rejects(&p, "uninitialized place");
}

#[test]
fn unreachable_branch_arms_cannot_target_any_entry_identity() {
    for entry in [0, 1] {
        for entry_in_then_arm in [false, true] {
            let mut p = base();
            let f = &mut p.functions[0];
            let entry_block = f.blocks[0].clone();
            f.blocks = vec![entry_block.clone(), entry_block.clone(), entry_block];
            f.entry = BlockId(entry);
            // Even an unreachable predecessor is structurally forbidden, and
            // the entry need not be bb0. Exercise both conditional successors.
            f.blocks[1 - entry] = BasicBlock {
                instructions: vec![instruction(
                    1,
                    Type::Bool,
                    InstructionKind::Const(Constant::Boolean(true)),
                )],
                terminator: term(TerminatorKind::Branch {
                    condition: ValueId(1),
                    then_block: BlockId(if entry_in_then_arm { entry } else { 2 }),
                    else_block: BlockId(if entry_in_then_arm { 2 } else { entry }),
                }),
            };
            f.blocks[2] = BasicBlock {
                instructions: vec![constant(2, 42)],
                terminator: term(TerminatorKind::Return(Some(ValueId(2)))),
            };
            rejects(&p, "entry block cannot have CFG predecessors");
        }
    }
}

fn protection_diamond() -> Program {
    let mut p = diamond();
    let f = &mut p.functions[0];
    f.places[0].kind = PlaceKind::Local;
    f.places[0].name = Some("destination".into());
    let mut declare = store(0, 0);
    declare.kind = InstructionKind::Declare(PlaceId(0));
    f.blocks[0]
        .instructions
        .extend([declare, constant(10, 1), store(0, 10)]);
    f.blocks[1].instructions.clear();
    f.blocks[2].instructions.clear();
    f.blocks[3]
        .instructions
        .splice(0..0, [constant(11, 42), store(0, 11)]);
    p
}
fn protect() -> Instruction {
    let mut i = store(0, 0);
    i.kind = InstructionKind::Protect(PlaceId(0));
    i
}
#[test]
fn replacement_requires_protection_on_every_incoming_path() {
    let mut p = protection_diamond();
    p.functions[0].blocks[1].instructions.push(protect());
    rejects(&p, "protection");
}

#[test]
fn protection_joins_reject_inconsistent_establishment_and_discharge() {
    let mut p = protection_diamond();
    p.functions[0].blocks[1].instructions.push(protect());
    // Reestablishment after a mixed join would duplicate an existing obligation.
    p.functions[0].blocks[3].instructions.insert(0, protect());
    rejects(&p, "already protected");
    let mut p = protection_diamond();
    p.functions[0].blocks[1]
        .instructions
        .extend([protect(), protect()]);
    rejects(&p, "already protected");
    // Even first initialization must not silently discharge protection on only
    // some paths. Remove the entry initialization while retaining activation.
    let mut p = protection_diamond();
    p.functions[0].blocks[0].instructions.pop();
    p.functions[0].blocks[1].instructions.push(protect());
    rejects(&p, "protection");
    let mut p = protection_diamond();
    for b in [1, 2] {
        p.functions[0].blocks[b].instructions.push(protect());
    }
    validate(&p).unwrap();
    // A second replacement cannot reuse the obligation discharged by the first.
    p.functions[0].blocks[3]
        .instructions
        .insert(2, store(0, 11));
    rejects(&p, "protected destination");
}

#[test]
fn possible_protection_still_forbids_movement() {
    let mut p = protection_diamond();
    p.functions[0].blocks[1].instructions.push(protect());
    p.functions[0].blocks[3].instructions =
        vec![instruction(3, Type::I32, InstructionKind::Move(PlaceId(0)))];
    rejects(&p, "cannot move protected");
}

#[test]
fn scope_exits_and_returns_cannot_abandon_protection() {
    let mut p = protection_diamond();
    p.functions[0].blocks[1].instructions.push(protect());
    p.functions[0].blocks[3].instructions.drain(0..2);
    rejects(&p, "protection at function return");
    let source = Source::new(
        "scope",
        "fn f() -> i32 { { var x: i32 = 1; x = 2; } return 42; }",
    );
    let mut p = cernic::lowering::lower(&cernic::check(&source).unwrap())
        .unwrap()
        .program()
        .clone();
    let instructions = &mut p.functions[0].blocks[0].instructions;
    let start = instructions
        .iter()
        .position(|i| matches!(i.kind, InstructionKind::Protect(_)))
        .unwrap();
    let store = instructions
        .iter()
        .enumerate()
        .skip(start)
        .find(|(_, i)| matches!(i.kind, InstructionKind::Store { .. }))
        .unwrap()
        .0;
    instructions.remove(store);
    rejects(&p, "protection at scope exit");
}

#[test]
fn cyclic_protection_requires_balanced_each_iteration() {
    let mut p = protection_diamond();
    for b in [1, 2] {
        p.functions[0].blocks[b].instructions.push(protect());
    }
    p.functions[0].blocks[3].terminator = term(TerminatorKind::Jump(BlockId(1)));
    validate(&p).unwrap();
    // Omitting discharge carries an obligation back into its establishment.
    let mut missing_discharge = p.clone();
    missing_discharge.functions[0].blocks[3]
        .instructions
        .remove(1);
    rejects(&missing_discharge, "already protected");
    // A back edge cannot supply missing first-entry protection.
    p.functions[0].blocks[1].instructions.clear();
    rejects(&p, "protection");
}

#[test]
fn protection_is_for_user_locals_not_parameters_or_internal_storage() {
    let mut p = base();
    p.functions[0].blocks[0].instructions.insert(0, protect());
    rejects(&p, "internal temporary");
    let source = Source::new("parameter", "fn f(x: i32) -> i32 { return x; }");
    let mut p = cernic::lowering::lower(&cernic::check(&source).unwrap())
        .unwrap()
        .program()
        .clone();
    p.functions[0].blocks[0].instructions.insert(2, protect());
    rejects(&p, "parameter is not a protection destination");
}

#[test]
fn unreachable_protection_does_not_weaken_reachable_facts() {
    let mut p = protection_diamond();
    for b in [1, 2] {
        p.functions[0].blocks[b].instructions.push(protect());
    }
    p.functions[0].blocks.push(BasicBlock {
        instructions: vec![],
        terminator: term(TerminatorKind::Jump(BlockId(3))),
    });
    validate(&p).unwrap();
}

#[test]
fn independent_bitwise_operands_results_and_definitions_are_checked() {
    let parameter = |ty, index| Place {
        ty,
        kind: PlaceKind::Parameter(index),
        mutable: false,
        ..place()
    };
    for ty in [
        Type::I32,
        Type::I64,
        Type::U32,
        Type::U64,
        Type::Bool,
        Type::Unit,
        Type::I32.reference(false).unwrap(),
    ] {
        for binary in [
            None,
            Some(BinaryOp::BitAnd),
            Some(BinaryOp::BitOr),
            Some(BinaryOp::BitXor),
        ] {
            let mut p = base();
            let f = &mut p.functions[0];
            f.parameters = vec![ty];
            f.result = if ty.is_integer() { ty } else { Type::I32 };
            f.places = vec![parameter(ty, 0)];
            let kind = match binary {
                Some(op) => InstructionKind::Binary {
                    op,
                    left: ValueId(0),
                    right: ValueId(0),
                },
                None => InstructionKind::Unary {
                    op: UnaryOp::Complement,
                    value: ValueId(0),
                },
            };
            f.blocks[0].instructions = vec![
                instruction(0, ty, InstructionKind::Parameter(0)),
                store(0, 0),
                instruction(1, ty, kind),
            ];
            f.blocks[0].terminator = term(TerminatorKind::Return(Some(ValueId(1))));
            if !ty.is_integer() {
                rejects(&p, "operand type");
                continue;
            }
            validate(&p).unwrap();
            let mut bad = p.clone();
            bad.functions[0].blocks[0].instructions[2]
                .result
                .as_mut()
                .unwrap()
                .ty = Type::Bool;
            rejects(&bad, "result type");
            let mut bad = p.clone();
            match &mut bad.functions[0].blocks[0].instructions[2].kind {
                InstructionKind::Unary { value, .. } => *value = ValueId(99),
                InstructionKind::Binary { right, .. } => *right = ValueId(99),
                _ => unreachable!(),
            }
            rejects(&bad, "defined");
            if let Some(op) = binary {
                let f = &mut p.functions[0];
                let other = if ty == Type::I32 {
                    Type::U32
                } else {
                    Type::I32
                };
                f.parameters.push(other);
                f.places.push(parameter(other, 1));
                f.blocks[0]
                    .instructions
                    .insert(2, instruction(2, other, InstructionKind::Parameter(1)));
                f.blocks[0].instructions.insert(3, store(1, 2));
                f.blocks[0].instructions[4].kind = InstructionKind::Binary {
                    op,
                    left: ValueId(0),
                    right: ValueId(2),
                };
                rejects(&p, "operand type mismatch");
            }
        }
    }
    let mut p = base();
    p.structs.push(cernic::semantic::StructType {
        variants: None,
        name: "P".into(),
        fields: vec![("x".into(), Type::I32)],
        copy: true,
        destructor: None,
    });
    p.functions[0].parameters = vec![Type::Struct(0)];
    p.functions[0].places = vec![parameter(Type::Struct(0), 0)];
    p.functions[0].blocks[0].instructions = vec![
        instruction(0, Type::Struct(0), InstructionKind::Parameter(0)),
        store(0, 0),
        instruction(
            1,
            Type::Struct(0),
            InstructionKind::Unary {
                op: UnaryOp::Complement,
                value: ValueId(0),
            },
        ),
    ];
    rejects(&p, "invalid unary operand type");
    p.functions[0].blocks[0].instructions[2].kind = InstructionKind::Binary {
        op: BinaryOp::BitAnd,
        left: ValueId(0),
        right: ValueId(0),
    };
    rejects(&p, "invalid binary operand type");
}

#[test]
fn independent_aggregate_materialization_requires_exact_complete_owned_values() {
    use cernic::semantic::{ArrayType, StructType};
    let mut p = base();
    p.structs = vec![
        StructType {
            variants: None,
            name: "P".into(),
            fields: vec![("u".into(), Type::Unit), ("x".into(), Type::I64)],
            copy: false,
            destructor: None,
        },
        StructType {
            variants: None,
            name: "Q".into(),
            fields: vec![("u".into(), Type::Unit), ("x".into(), Type::I64)],
            copy: false,
            destructor: None,
        },
    ];
    p.arrays = vec![ArrayType {
        element: Type::Struct(0),
        length: 1,
    }];
    let f = &mut p.functions[0];
    f.places.clear();
    f.result = Type::Array(0);
    f.blocks[0].instructions = vec![
        instruction(0, Type::Unit, InstructionKind::Const(Constant::Unit)),
        instruction(
            1,
            Type::I64,
            InstructionKind::Const(Constant::Integer(i128::from(i64::MAX))),
        ),
        instruction(
            2,
            Type::Struct(0),
            InstructionKind::Construct {
                nominal: 0,
                fields: vec![ValueId(0), ValueId(1)],
            },
        ),
        instruction(
            3,
            Type::Array(0),
            InstructionKind::Array {
                array: 0,
                elements: vec![ValueId(2)],
            },
        ),
    ];
    f.blocks[0].terminator = term(TerminatorKind::Return(Some(ValueId(3))));
    validate(&p).unwrap();
    for (kind, reason) in [
        (
            InstructionKind::Construct {
                nominal: 1,
                fields: vec![ValueId(0), ValueId(1)],
            },
            "result type",
        ),
        (
            InstructionKind::Construct {
                nominal: 0,
                fields: vec![ValueId(0)],
            },
            "incomplete aggregate",
        ),
        (
            InstructionKind::Construct {
                nominal: 0,
                fields: vec![ValueId(1), ValueId(0)],
            },
            "field initializer type",
        ),
        (
            InstructionKind::Construct {
                nominal: 0,
                fields: vec![ValueId(0), ValueId(99)],
            },
            "undefined",
        ),
    ] {
        let mut bad = p.clone();
        bad.functions[0].blocks[0].instructions[2].kind = kind;
        rejects(&bad, reason);
    }
    for (elements, reason) in [
        (vec![], "initializer count"),
        (vec![ValueId(1)], "initializer type"),
        (vec![ValueId(99)], "undefined"),
    ] {
        let mut bad = p.clone();
        bad.functions[0].blocks[0].instructions[3].kind =
            InstructionKind::Array { array: 0, elements };
        rejects(&bad, reason);
    }
    let mut bad = p.clone();
    bad.arrays[0].length = 2;
    bad.functions[0].blocks[0].instructions[3].kind = InstructionKind::Array {
        array: 0,
        elements: vec![ValueId(2), ValueId(2)],
    };
    rejects(&bad, "owned temporary consumed twice");
    // A second independent construction is valid for the same non-Copy nominal type.
    bad.functions[0].blocks[0].instructions.insert(
        3,
        instruction(
            4,
            Type::Struct(0),
            InstructionKind::Construct {
                nominal: 0,
                fields: vec![ValueId(0), ValueId(1)],
            },
        ),
    );
    bad.functions[0].blocks[0].instructions[4].kind = InstructionKind::Array {
        array: 0,
        elements: vec![ValueId(2), ValueId(4)],
    };
    validate(&bad).unwrap();
    // Loading the existing non-Copy owner is still independently forbidden.
    let mut bad = p.clone();
    bad.functions[0].places.push(Place {
        ty: Type::Struct(0),
        ..place()
    });
    bad.functions[0].blocks[0]
        .instructions
        .insert(3, store(0, 2));
    bad.functions[0].blocks[0].instructions.insert(
        4,
        instruction(4, Type::Struct(0), InstructionKind::Load(PlaceId(0))),
    );
    rejects(&bad, "non-Copy");
}
