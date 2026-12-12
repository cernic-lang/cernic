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
        functions: vec![Function {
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
    let mut p = base();
    let f = &mut p.functions[0];
    f.scopes.push(Scope {
        parent: Some(0),
        span: SPAN,
    });
    f.scopes.push(Scope {
        parent: Some(1),
        span: SPAN,
    });
    f.places[0].scope = 2;
    f.blocks[0].instructions.push(store(0, 0));
    f.blocks[0].terminator = term(TerminatorKind::Jump(BlockId(1)));
    f.blocks.push(BasicBlock {
        instructions: vec![
            enter_scope(1),
            instruction(1, Type::I32, InstructionKind::Load(PlaceId(0))),
            store(0, 1),
        ],
        terminator: term(TerminatorKind::Jump(BlockId(1))),
    });
    // Both entry and back edge carry an initialized place, but it belongs to
    // the prior dynamic scope instance, including descendant scopes.
    rejects(&p, "uninitialized place");
    p.functions[0].blocks[1]
        .instructions
        .splice(1..1, [constant(2, 7), store(0, 2)]);
    validate(&p).unwrap();
    // Entering a child does not invalidate an outer place.
    p.functions[0].places[0].scope = 0;
    p.functions[0].blocks[1].instructions.drain(1..3);
    validate(&p).unwrap();
    for marker in [enter_scope(0), enter_scope(99)] {
        let mut bad = p.clone();
        bad.functions[0].blocks[1].instructions[0] = marker;
        assert!(validate(&bad).is_err());
    }
    let mut bad = p.clone();
    bad.functions[0].blocks[1].instructions[0].result = Some(Value {
        id: ValueId(99),
        ty: Type::Unit,
    });
    rejects(&bad, "result type/presence");
    let mut bad = p;
    bad.functions[0].blocks[1].instructions[0].scope = 2;
    rejects(&bad, "invalid scope entry");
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
    // The zero-iteration path bb0 -> bb2 -> bb3 has no initialization.
    rejects(&p, "uninitialized place");
    // Entry must stay anchored even when it has a back edge.
    p.functions[0].blocks[0].instructions.insert(
        0,
        instruction(8, Type::I32, InstructionKind::Load(PlaceId(0))),
    );
    rejects(&p, "uninitialized place");
}
