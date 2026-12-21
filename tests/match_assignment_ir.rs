//! Independently authored protection lifetimes: no source lowering oracle.
use cernic::{
    aggregate::ProjectionPath,
    ir::*,
    ir_validation::validate,
    semantic::{Scope, Type},
    source::Span,
};
const S: Span = Span { start: 0, end: 1 };
fn op(scope: usize, kind: InstructionKind) -> Instruction {
    Instruction {
        scope,
        kind,
        result: None,
        span: S,
    }
}
fn value(scope: usize, id: usize, ty: Type, kind: InstructionKind) -> Instruction {
    Instruction {
        result: Some(Value {
            id: ValueId(id),
            ty,
        }),
        ..op(scope, kind)
    }
}
fn integer(scope: usize, id: usize) -> Instruction {
    value(
        scope,
        id,
        Type::I32,
        InstructionKind::Const(Constant::Integer(42)),
    )
}
fn store(scope: usize, p: usize, v: usize) -> Instruction {
    op(
        scope,
        InstructionKind::Store {
            place: PlaceId(p),
            value: ValueId(v),
        },
    )
}
fn block(instructions: Vec<Instruction>, scope: usize, kind: TerminatorKind) -> BasicBlock {
    BasicBlock {
        instructions,
        terminator: Some(Terminator {
            scope,
            kind,
            span: S,
        }),
    }
}
fn place(ty: Type, scope: usize) -> Place {
    Place {
        name: None,
        ty,
        scope,
        kind: PlaceKind::Local,
        mutable: true,
        span: S,
    }
}
fn base() -> Program {
    Program {
        structs: vec![],
        arrays: vec![],
        statics: vec![],
        functions: vec![Function {
            name: "f".into(),
            parameters: vec![],
            result: Type::I32,
            borrowed_return: None,
            accesses: vec![],
            entry: BlockId(0),
            span: S,
            scopes: vec![
                Scope {
                    parent: None,
                    span: S,
                },
                Scope {
                    parent: Some(0),
                    span: S,
                },
                Scope {
                    parent: Some(1),
                    span: S,
                },
            ],
            places: vec![place(Type::I32, 0)],
            blocks: vec![block(
                vec![
                    op(0, InstructionKind::Declare(PlaceId(0))),
                    integer(0, 0),
                    store(0, 0, 0),
                    op(0, InstructionKind::Protect(PlaceId(0))),
                    op(1, InstructionKind::EnterScope(1)),
                    op(2, InstructionKind::EnterScope(2)),
                    op(2, InstructionKind::ExitScope(2)),
                    op(1, InstructionKind::ExitScope(1)),
                    integer(0, 1),
                    store(0, 0, 1),
                ],
                0,
                TerminatorKind::Return(Some(ValueId(1))),
            )],
        }],
    }
}
fn accepts(p: &Program) {
    validate(p).unwrap();
    ValidatedProgram::new(p.clone()).unwrap();
}
fn rejects(p: &Program, reason: &str) {
    let e = validate(p).unwrap_err();
    assert!(e.0.contains(reason), "{e}; wanted {reason}");
    assert!(ValidatedProgram::new(p.clone()).is_err());
}
#[test]
fn enclosing_protection_survives_multiple_nested_exits() {
    accepts(&base());
}
#[test]
fn establishment_scope_and_matching_installation_are_independent_of_owner_scope() {
    let mut p = base();
    let b = &mut p.functions[0].blocks[0].instructions;
    let protect = b.remove(3);
    b.insert(
        4,
        Instruction {
            scope: 1,
            ..protect
        },
    );
    rejects(&p, "protection at scope exit"); // Outer owner remains active.
    let mut p = base();
    let b = &mut p.functions[0].blocks[0].instructions;
    b.insert(6, integer(2, 2));
    b.insert(7, store(2, 0, 2));
    b.remove(11);
    rejects(&p, "establishment scope"); // Cannot prematurely discharge in the child.
    let mut p = base();
    p.functions[0].blocks[0]
        .instructions
        .insert(8, op(0, InstructionKind::EndExpression));
    rejects(&p, "full-expression boundary");
}
#[test]
fn protected_owner_cannot_end_move_destroy_or_be_redeclared() {
    for kind in [
        InstructionKind::Move(PlaceId(0)),
        InstructionKind::Destroy(PlaceId(0)),
        InstructionKind::Declare(PlaceId(0)),
    ] {
        let mut p = base();
        let i = if matches!(kind, InstructionKind::Move(_)) {
            value(0, 2, Type::I32, kind)
        } else {
            op(0, kind)
        };
        p.functions[0].blocks[0].instructions.insert(4, i);
        rejects(
            &p,
            if matches!(
                p.functions[0].blocks[0].instructions[4].kind,
                InstructionKind::Declare(_)
            ) {
                "already active"
            } else {
                "protected"
            },
        );
    }
    let mut p = base();
    p.functions[0].places[0].scope = 1;
    let b = &mut p.functions[0].blocks[0].instructions;
    b.remove(4);
    for i in &mut b[..4] {
        i.scope = 1;
    }
    b.insert(0, op(1, InstructionKind::EnterScope(1)));
    // Keep subsequent use inside the owner's scope so the scope validator does not mask abandonment.
    b.truncate(8);
    b.push(integer(0, 3));
    p.functions[0].blocks[0].terminator.as_mut().unwrap().kind =
        TerminatorKind::Return(Some(ValueId(3)));
    rejects(&p, "protection at scope exit");
}
fn diamond() -> Program {
    let mut p = base();
    let f = &mut p.functions[0];
    let init = f.blocks[0].instructions[..3].to_vec();
    let mut init = init;
    init.push(value(
        0,
        10,
        Type::Bool,
        InstructionKind::Const(Constant::Boolean(true)),
    ));
    let protected = || {
        vec![
            op(0, InstructionKind::Protect(PlaceId(0))),
            op(1, InstructionKind::EnterScope(1)),
            op(1, InstructionKind::ExitScope(1)),
        ]
    };
    f.blocks = vec![
        block(
            init,
            0,
            TerminatorKind::Branch {
                condition: ValueId(10),
                then_block: BlockId(1),
                else_block: BlockId(2),
            },
        ),
        block(protected(), 0, TerminatorKind::Jump(BlockId(3))),
        block(protected(), 0, TerminatorKind::Jump(BlockId(3))),
        block(
            vec![integer(0, 11), store(0, 0, 11)],
            0,
            TerminatorKind::Return(Some(ValueId(11))),
        ),
    ];
    p
}
#[test]
fn protection_joins_and_loop_iterations_require_balanced_continuations() {
    let p = diamond();
    accepts(&p);
    let mut missing = p.clone();
    missing.functions[0].blocks[2].instructions.remove(0);
    rejects(&missing, "every incoming path");
    let mut distinct = p.clone();
    distinct.functions[0].places.push(place(Type::I32, 0));
    distinct.functions[0].blocks[0]
        .instructions
        .insert(0, op(0, InstructionKind::Declare(PlaceId(1))));
    distinct.functions[0].blocks[2].instructions[0].kind = InstructionKind::Protect(PlaceId(1));
    rejects(&distinct, "every incoming path");
    let mut cycle = p.clone();
    cycle.functions[0].blocks[3]
        .terminator
        .as_mut()
        .unwrap()
        .kind = TerminatorKind::Jump(BlockId(1));
    accepts(&cycle);
    cycle.functions[0].blocks[3].instructions.pop();
    rejects(&cycle, "already protected");
    let mut abandoned = p;
    abandoned.functions[0].blocks[3].instructions.pop();
    rejects(&abandoned, "protection at function return");
}
#[test]
fn duplicate_mismatched_and_abandoned_installations_reject() {
    let mut p = base();
    p.functions[0].blocks[0].instructions.push(store(0, 0, 1));
    rejects(&p, "protected destination");
    let mut p = base();
    p.functions[0].places.push(place(Type::I32, 0));
    p.functions[0].blocks[0]
        .instructions
        .insert(0, op(0, InstructionKind::Declare(PlaceId(1))));
    p.functions[0].blocks[0]
        .instructions
        .last_mut()
        .unwrap()
        .kind = InstructionKind::Store {
        place: PlaceId(1),
        value: ValueId(1),
    };
    rejects(&p, "protection at function return");
    let mut p = base();
    p.functions[0].blocks[0].instructions.pop();
    rejects(&p, "protection at function return");
    // Unreachable instructions still require valid operand identities; reachable ownership is separate.
    let mut p = base();
    p.functions[0].blocks.push(block(
        vec![op(0, InstructionKind::Protect(PlaceId(999)))],
        0,
        TerminatorKind::Return(None),
    ));
    rejects(&p, "place");
}
fn borrowed() -> Program {
    let mut p = base();
    let f = &mut p.functions[0];
    let ty = Type::I32.reference(true).unwrap();
    f.places.push(place(ty, 0));
    let b = &mut f.blocks[0].instructions;
    b.splice(
        3..4,
        [
            op(0, InstructionKind::Declare(PlaceId(1))),
            value(
                0,
                2,
                ty,
                InstructionKind::Borrow {
                    place: PlaceId(0),
                    field: ProjectionPath::EMPTY,
                    mutable: true,
                },
            ),
            store(0, 1, 2),
            op(0, InstructionKind::ProtectRef(PlaceId(1))),
        ],
    );
    b.last_mut().unwrap().kind = InstructionKind::WriteRef {
        reference: PlaceId(1),
        field: ProjectionPath::EMPTY,
        value: ValueId(1),
    };
    p
}
#[test]
fn protected_reference_and_referent_dependencies_survive_only_valid_exits() {
    let p = borrowed();
    accepts(&p);
    for (kind, ty) in [
        (
            InstructionKind::Move(PlaceId(1)),
            Some(Type::I32.reference(true).unwrap()),
        ),
        (InstructionKind::Destroy(PlaceId(1)), None),
        (InstructionKind::Destroy(PlaceId(0)), None),
    ] {
        let mut q = p.clone();
        q.functions[0].blocks[0].instructions.insert(
            8,
            match ty {
                Some(ty) => value(1, 3, ty, kind),
                None => op(1, kind),
            },
        );
        if let Some(ty) = ty {
            q.functions[0].places.push(place(ty, 1));
            q.functions[0].blocks[0]
                .instructions
                .insert(8, op(1, InstructionKind::Declare(PlaceId(2))));
            q.functions[0].blocks[0]
                .instructions
                .insert(10, store(1, 2, 3));
        }
        rejects(
            &q,
            if ty.is_some()
                || matches!(
                    q.functions[0].blocks[0].instructions[8].kind,
                    InstructionKind::Destroy(PlaceId(1))
                )
            {
                "protected"
            } else {
                "conflicting access"
            },
        );
    }
    let mut q = p.clone();
    let b = &mut q.functions[0].blocks[0].instructions;
    b.insert(
        8,
        value(
            1,
            3,
            Type::I32.reference(true).unwrap(),
            InstructionKind::Borrow {
                place: PlaceId(0),
                field: ProjectionPath::EMPTY,
                mutable: true,
            },
        ),
    );
    b.insert(9, store(1, 1, 3));
    rejects(&q, "protected reference descriptor");
}

#[test]
fn required_descriptor_scope_cannot_end_with_pending_write() {
    let mut p = borrowed();
    p.functions[0].places[1].scope = 1;
    let b = &mut p.functions[0].blocks[0].instructions;
    let enter = b.remove(7);
    b.insert(3, enter);
    for i in &mut b[4..8] {
        i.scope = 1;
    }
    b.pop(); // No invalid out-of-scope use to mask the abandoned protection.
    rejects(&p, "protection at scope exit");
    let mut good = p;
    let b = &mut good.functions[0].blocks[0].instructions;
    b.insert(10, integer(1, 4));
    b.insert(
        11,
        op(
            1,
            InstructionKind::WriteRef {
                reference: PlaceId(1),
                field: ProjectionPath::EMPTY,
                value: ValueId(4),
            },
        ),
    );
    accepts(&good);
}
