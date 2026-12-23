use cernic::{
    advanced_ir::{Binding, Candidate, Capture},
    aggregate::ProjectionPath,
    ast::Name,
    enums::ObservationSource,
    ir::*,
    ir_validation::validate,
    patterns::{Access, Kind, Mode, Node},
    semantic::{Scope, Type},
    source::Span,
};
use std::sync::Arc;
const S: Span = Span { start: 0, end: 1 };
fn inst(scope: usize, result: Option<Value>, kind: InstructionKind) -> Instruction {
    Instruction {
        scope,
        result,
        kind,
        span: S,
    }
}
fn val(id: usize, ty: Type) -> Option<Value> {
    Some(Value {
        id: ValueId(id),
        ty,
    })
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
// Authored directly; neither parsing nor source lowering supplies this protocol.
fn handbuilt() -> Program {
    let pattern = Arc::new(Node {
        ty: Type::I32,
        span: S,
        kind: Kind::Any {
            binding: Some(Name {
                text: "n".into(),
                span: S,
            }),
            access: Access::Value,
        },
    });
    Program {
        statics: vec![],
        arrays: vec![],
        structs: vec![],
        functions: vec![Function {
            name: "main".into(),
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
            ],
            places: vec![Place {
                name: Some("n".into()),
                ty: Type::I32,
                mutable: false,
                kind: PlaceKind::Local,
                scope: 1,
                span: S,
            }],
            blocks: vec![
                block(
                    vec![
                        inst(
                            0,
                            val(0, Type::I32),
                            InstructionKind::Const(Constant::Integer(42)),
                        ),
                        inst(
                            0,
                            None,
                            InstructionKind::MatchCapture(Box::new(Capture {
                                source: ObservationSource::Value(ValueId(0)),
                                ty: Type::I32,
                                mode: Mode::Consume,
                                candidates: vec![Candidate {
                                    pattern,
                                    arm: 0,
                                    test: BlockId(1),
                                    guard: false,
                                }],
                                failure: BlockId(3),
                            })),
                        ),
                    ],
                    TerminatorKind::Jump(BlockId(1)),
                ),
                block(
                    vec![inst(
                        0,
                        val(1, Type::Bool),
                        InstructionKind::MatchProbe {
                            capture: BlockId(0),
                            candidate: 0,
                        },
                    )],
                    TerminatorKind::Branch {
                        condition: ValueId(1),
                        then_block: BlockId(2),
                        else_block: BlockId(3),
                    },
                ),
                block(
                    vec![
                        inst(1, None, InstructionKind::EnterScope(1)),
                        inst(1, None, InstructionKind::Declare(PlaceId(0))),
                        inst(
                            1,
                            None,
                            InstructionKind::MatchBind {
                                capture: BlockId(0),
                                candidate: 0,
                                tentative: false,
                                bindings: vec![Binding {
                                    place: PlaceId(0),
                                    path: ProjectionPath::EMPTY,
                                    access: Access::Value,
                                }],
                            },
                        ),
                        inst(1, val(2, Type::I32), InstructionKind::Load(PlaceId(0))),
                        inst(1, None, InstructionKind::ExitScope(1)),
                    ],
                    TerminatorKind::Return(Some(ValueId(2))),
                ),
                block(
                    vec![inst(0, None, InstructionKind::MatchFail(BlockId(0)))],
                    TerminatorKind::Jump(BlockId(3)),
                ),
            ],
        }],
    }
}
fn accepted(p: &Program) {
    validate(p).unwrap();
    ValidatedProgram::new(p.clone()).unwrap();
}
fn rejected(p: &Program) {
    assert!(validate(p).is_err(), "unexpected valid IR: {p}");
    assert!(ValidatedProgram::new(p.clone()).is_err());
}
#[test]
fn authored_capture_test_commit_has_valid_counterpart() {
    accepted(&handbuilt());
}
#[test]
fn forged_capture_and_candidate_identities_reject() {
    for case in 0..5 {
        let mut p = handbuilt();
        match case {
            0 => {
                p.functions[0].blocks[1].instructions[0].kind = InstructionKind::MatchProbe {
                    capture: BlockId(9),
                    candidate: 0,
                }
            }
            1 => {
                p.functions[0].blocks[1].instructions[0].kind = InstructionKind::MatchProbe {
                    capture: BlockId(0),
                    candidate: 1,
                }
            }
            2 => {
                p.functions[0].blocks[2].instructions[2].kind = InstructionKind::MatchBind {
                    capture: BlockId(1),
                    candidate: 0,
                    tentative: false,
                    bindings: vec![],
                }
            }
            3 => p.functions[0].blocks[1].instructions[0].result = val(1, Type::I32),
            _ => p.functions[0].blocks[0].instructions[0].result = val(0, Type::Bool),
        }
        rejected(&p);
    }
}
#[test]
fn incomplete_duplicate_and_wrong_binding_authorization_reject() {
    for case in 0..6 {
        let mut p = handbuilt();
        let InstructionKind::MatchBind {
            bindings,
            tentative,
            ..
        } = &mut p.functions[0].blocks[2].instructions[2].kind
        else {
            panic!()
        };
        match case {
            0 => bindings.clear(),
            1 => bindings.push(bindings[0].clone()),
            2 => bindings[0].place = PlaceId(9),
            3 => bindings[0].path = ProjectionPath::single(0),
            4 => bindings[0].access = Access::Exclusive,
            _ => *tentative = true,
        }
        rejected(&p);
    }
}
#[test]
fn additional_unreachable_predecessors_and_stale_backedges_reject() {
    for target in [1, 2, 3] {
        let mut p = handbuilt();
        p.functions[0]
            .blocks
            .push(block(vec![], TerminatorKind::Jump(BlockId(target))));
        rejected(&p);
    }
    let mut p = handbuilt();
    p.functions[0].blocks[2].terminator.as_mut().unwrap().kind = TerminatorKind::Jump(BlockId(1));
    rejected(&p);
    let mut p = handbuilt();
    p.functions[0].entry = BlockId(2);
    rejected(&p);
}
#[test]
fn incomplete_and_malformed_independent_pattern_domains_reject() {
    for case in 0..6 {
        let mut p = handbuilt();
        let InstructionKind::MatchCapture(c) = &mut p.functions[0].blocks[0].instructions[1].kind
        else {
            panic!()
        };
        c.candidates[0].pattern = Arc::new(match case {
            0 => Node {
                ty: Type::I32,
                span: S,
                kind: Kind::Interval { lo: 0, hi: 42 },
            },
            1 => Node {
                ty: Type::Bool,
                span: S,
                kind: Kind::Interval { lo: 0, hi: 2 },
            },
            2 => Node {
                ty: Type::I32,
                span: S,
                kind: Kind::Interval { lo: 43, hi: 42 },
            },
            3 => Node {
                ty: Type::I32,
                span: S,
                kind: Kind::Product {
                    variant: Some(0),
                    fields: vec![],
                },
            },
            4 => Node {
                ty: Type::Enum(usize::MAX),
                span: S,
                kind: Kind::Any {
                    binding: None,
                    access: Access::Value,
                },
            },
            _ => Node {
                ty: Type::Struct(usize::MAX),
                span: S,
                kind: Kind::Product {
                    variant: None,
                    fields: vec![],
                },
            },
        });
        rejected(&p);
    }
}
fn generated(text: &str) -> Program {
    cernic::lowering::lower(
        &cernic::check(&cernic::source::Source::new("raw counterpart", text)).unwrap(),
    )
    .unwrap()
    .program()
    .clone()
}
#[test]
fn guards_require_selected_evidence_and_cleanup_before_commit() {
    let original =
        generated("enum E{V(i32)}fn f(e:E)->i32{return match e{E::V(n) if n>0=>n,E::V(_)=>0};}");
    accepted(&original);
    for case in 0..5 {
        let mut p = original.clone();
        let f = &mut p.functions[0];
        match case {
            0 => {
                for b in &mut f.blocks {
                    if let Some(i) = b
                        .instructions
                        .iter_mut()
                        .find(|i| matches!(i.kind, InstructionKind::MatchGuard { .. }))
                    {
                        i.kind = InstructionKind::EndExpression;
                        break;
                    }
                }
            }
            1 => {
                for b in &mut f.blocks {
                    if let Some(i) = b.instructions.iter_mut().find(|i| {
                        matches!(
                            i.kind,
                            InstructionKind::MatchBind {
                                tentative: true,
                                ..
                            }
                        )
                    }) {
                        if let InstructionKind::MatchBind { tentative, .. } = &mut i.kind {
                            *tentative = false;
                        }
                        break;
                    }
                }
            }
            2 => {
                let target = f
                    .blocks
                    .iter()
                    .position(|b| {
                        b.instructions.iter().any(|i| {
                            matches!(
                                i.kind,
                                InstructionKind::MatchBind {
                                    tentative: false,
                                    ..
                                }
                            )
                        })
                    })
                    .unwrap();
                f.blocks
                    .push(block(vec![], TerminatorKind::Jump(BlockId(target))));
            }
            3 => {
                for b in &mut f.blocks {
                    if let Some(i) = b
                        .instructions
                        .iter_mut()
                        .find(|i| matches!(i.kind, InstructionKind::MatchCapture(_)))
                    {
                        let InstructionKind::MatchCapture(c) = &mut i.kind else {
                            unreachable!()
                        };
                        c.candidates[1].arm = 0;
                        break;
                    }
                }
            }
            _ => {
                for b in &mut f.blocks {
                    if let Some(i) = b
                        .instructions
                        .iter_mut()
                        .find(|i| matches!(i.kind, InstructionKind::MatchGuard { .. }))
                    {
                        i.scope = 1;
                        break;
                    }
                }
            }
        }
        rejected(&p);
    }
}
#[test]
fn payload_permissions_and_lexical_escape_are_independently_checked() {
    let original = generated("enum E{V(i32)}fn f(e:&E)->i32{return match *e{E::V(ref n)=>*n};}");
    accepted(&original);
    for case in 0..3 {
        let mut p = original.clone();
        let f = &mut p.functions[0];
        for b in &mut f.blocks {
            if let Some(i) = b
                .instructions
                .iter_mut()
                .find(|i| matches!(i.kind, InstructionKind::MatchBind { .. }))
            {
                let InstructionKind::MatchBind { bindings, .. } = &mut i.kind else {
                    unreachable!()
                };
                match case {
                    0 => bindings[0].access = Access::Exclusive,
                    1 => f.places[bindings[0].place.0].scope = 0,
                    _ => bindings[0].path = ProjectionPath::EMPTY,
                }
                break;
            }
        }
        rejected(&p);
    }
}

#[test]
fn independent_candidate_metadata_is_bounded_before_graph_expansion() {
    let mut p = handbuilt();
    let InstructionKind::MatchCapture(c) = &mut p.functions[0].blocks[0].instructions[1].kind
    else {
        panic!()
    };
    c.candidates = vec![c.candidates[0].clone(); cernic::patterns::MAX_WORK];
    let error = validate(&p).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("pattern analysis resource limit"),
        "{error}"
    );
    assert!(ValidatedProgram::new(p).is_err());
}

#[test]
fn consuming_nested_commitment_cannot_lose_or_duplicate_hidden_owners() {
    let original = generated(
        "struct R{x:i32}drop R(self){}enum E{V(R,R)}fn f(e:E)->i32{return match move e{E::V(_,r)=>42};}",
    );
    accepted(&original);
    for case in 0..4 {
        let mut p = original.clone();
        let f = p.functions.iter_mut().find(|f| f.name == "f").unwrap();
        let b = f
            .blocks
            .iter_mut()
            .find(|b| {
                b.instructions.iter().any(|i| {
                    matches!(
                        i.kind,
                        InstructionKind::MatchBind {
                            tentative: false,
                            ..
                        }
                    )
                })
            })
            .unwrap();
        let i = b
            .instructions
            .iter_mut()
            .find(|i| matches!(i.kind, InstructionKind::MatchBind { .. }))
            .unwrap();
        let InstructionKind::MatchBind {
            bindings,
            tentative,
            ..
        } = &mut i.kind
        else {
            panic!()
        };
        match case {
            0 => {
                bindings.remove(0);
            }
            1 => {
                bindings[1].place = bindings[0].place;
            }
            2 => {
                bindings[1].path = bindings[0].path;
            }
            _ => {
                *tentative = true;
            }
        }
        rejected(&p);
    }
}

#[test]
fn authored_reference_capture_rejects_origin_and_descriptor_invalidation() {
    // The source supplies a valid guard protocol; invalidation instructions
    // below are independently authored raw IR inserted before commitment.
    let valid = generated(
        "fn main()->i32{var owner:i32=42;var ancestor:&i32=&owner;var reference:&i32=&*ancestor;return match *reference{n if n>0=>n,_=>0};}",
    );
    accepted(&valid);
    for name in ["owner", "ancestor", "reference"] {
        for action in 0..2 {
            let mut bad = valid.clone();
            let f = &mut bad.functions[0];
            let place = f
                .places
                .iter()
                .position(|p| p.name.as_deref() == Some(name))
                .unwrap();
            let guard = f
                .blocks
                .iter()
                .position(|b| {
                    b.instructions
                        .iter()
                        .any(|i| matches!(i.kind, InstructionKind::MatchGuard { .. }))
                })
                .unwrap();
            let index = f.blocks[guard].instructions.len() - 1;
            let scope = f.blocks[guard].instructions[index].scope;
            let instruction = match action {
                0 => inst(
                    scope,
                    val(1000, f.places[place].ty),
                    InstructionKind::Move(PlaceId(place)),
                ),
                _ => inst(scope, None, InstructionKind::Destroy(PlaceId(place))),
            };
            f.blocks[guard].instructions.insert(index, instruction);
            let error = validate(&bad).unwrap_err().to_string();
            assert!(
                error.contains("pending match capture"),
                "{name}, action={action}: {error}"
            );
            rejected(&bad);
        }
    }
}

#[test]
fn guarded_reference_capture_retains_every_joined_origin() {
    let valid = generated(
        "enum E{V(i32)}fn f(flag:bool)->i32{let a:E=E::V(42);let b:E=E::V(7);var p:&E=&a;if flag{p=&b;}return match *p{E::V(n) if n>0=>n,_=>0};}fn main()->i32{return f(false);}",
    );
    accepted(&valid);
    for name in ["a", "b"] {
        let mut bad = valid.clone();
        let f = &mut bad.functions[0];
        let place = f
            .places
            .iter()
            .position(|p| p.name.as_deref() == Some(name))
            .unwrap();
        let guard = f
            .blocks
            .iter()
            .position(|b| {
                b.instructions
                    .iter()
                    .any(|i| matches!(i.kind, InstructionKind::MatchGuard { .. }))
            })
            .unwrap();
        let index = f.blocks[guard].instructions.len() - 1;
        let scope = f.blocks[guard].instructions[index].scope;
        f.blocks[guard].instructions.insert(
            index,
            inst(scope, None, InstructionKind::Destroy(PlaceId(place))),
        );
        let error = validate(&bad).unwrap_err().to_string();
        assert!(error.contains("pending match capture"), "{name}: {error}");
        rejected(&bad);
    }
}

#[test]
fn hand_authored_guarded_capture_rejects_ancestor_termination() {
    // Every instruction and CFG edge is authored here; source lowering does not
    // establish the reference, the guard protocol, or the invalid transition.
    let mut valid = handbuilt();
    let f = &mut valid.functions[0];
    let reference = Type::I32.reference(false).unwrap();
    f.places = [
        ("owner", Type::I32),
        ("ancestor", reference),
        ("capture_source", reference),
    ]
    .into_iter()
    .map(|(name, ty)| Place {
        name: Some(name.into()),
        ty,
        mutable: false,
        kind: PlaceKind::Local,
        scope: 0,
        span: S,
    })
    .collect();
    let any = Arc::new(Node {
        ty: Type::I32,
        span: S,
        kind: Kind::Any {
            binding: None,
            access: Access::Value,
        },
    });
    let capture = Capture {
        source: ObservationSource::Reference {
            reference: PlaceId(2),
            field: ProjectionPath::EMPTY,
        },
        ty: Type::I32,
        mode: Mode::Read,
        candidates: vec![
            Candidate {
                pattern: any.clone(),
                arm: 0,
                test: BlockId(1),
                guard: true,
            },
            Candidate {
                pattern: any,
                arm: 1,
                test: BlockId(5),
                guard: false,
            },
        ],
        failure: BlockId(7),
    };
    let bind = |candidate, tentative| InstructionKind::MatchBind {
        capture: BlockId(0),
        candidate,
        tentative,
        bindings: vec![],
    };
    f.blocks = vec![
        block(
            vec![
                inst(
                    0,
                    val(0, Type::I32),
                    InstructionKind::Const(Constant::Integer(42)),
                ),
                inst(0, None, InstructionKind::Declare(PlaceId(0))),
                inst(
                    0,
                    None,
                    InstructionKind::Store {
                        place: PlaceId(0),
                        value: ValueId(0),
                    },
                ),
                inst(
                    0,
                    val(1, reference),
                    InstructionKind::Borrow {
                        place: PlaceId(0),
                        field: ProjectionPath::EMPTY,
                        mutable: false,
                    },
                ),
                inst(0, None, InstructionKind::Declare(PlaceId(1))),
                inst(
                    0,
                    None,
                    InstructionKind::Store {
                        place: PlaceId(1),
                        value: ValueId(1),
                    },
                ),
                inst(
                    0,
                    val(2, reference),
                    InstructionKind::Reborrow {
                        parent: PlaceId(1),
                        field: ProjectionPath::EMPTY,
                        mutable: false,
                    },
                ),
                inst(0, None, InstructionKind::Declare(PlaceId(2))),
                inst(
                    0,
                    None,
                    InstructionKind::Store {
                        place: PlaceId(2),
                        value: ValueId(2),
                    },
                ),
                inst(0, None, InstructionKind::MatchCapture(Box::new(capture))),
            ],
            TerminatorKind::Jump(BlockId(1)),
        ),
        block(
            vec![inst(
                0,
                val(3, Type::Bool),
                InstructionKind::MatchProbe {
                    capture: BlockId(0),
                    candidate: 0,
                },
            )],
            TerminatorKind::Branch {
                condition: ValueId(3),
                then_block: BlockId(2),
                else_block: BlockId(5),
            },
        ),
        block(
            vec![
                inst(1, None, InstructionKind::EnterScope(1)),
                inst(1, None, bind(0, true)),
                inst(1, None, InstructionKind::ExitScope(1)),
            ],
            TerminatorKind::Jump(BlockId(3)),
        ),
        block(
            vec![
                inst(
                    0,
                    val(4, Type::Bool),
                    InstructionKind::Const(Constant::Boolean(false)),
                ),
                inst(
                    0,
                    None,
                    InstructionKind::MatchGuard {
                        capture: BlockId(0),
                        candidate: 0,
                        condition: ValueId(4),
                    },
                ),
            ],
            TerminatorKind::Branch {
                condition: ValueId(4),
                then_block: BlockId(4),
                else_block: BlockId(5),
            },
        ),
        block(
            vec![
                inst(1, None, InstructionKind::EnterScope(1)),
                inst(1, None, bind(0, false)),
                inst(
                    1,
                    val(5, Type::I32),
                    InstructionKind::Const(Constant::Integer(42)),
                ),
                inst(1, None, InstructionKind::ExitScope(1)),
            ],
            TerminatorKind::Return(Some(ValueId(5))),
        ),
        block(
            vec![inst(
                0,
                val(6, Type::Bool),
                InstructionKind::MatchProbe {
                    capture: BlockId(0),
                    candidate: 1,
                },
            )],
            TerminatorKind::Branch {
                condition: ValueId(6),
                then_block: BlockId(6),
                else_block: BlockId(7),
            },
        ),
        block(
            vec![
                inst(1, None, InstructionKind::EnterScope(1)),
                inst(1, None, bind(1, false)),
                inst(
                    1,
                    val(7, Type::I32),
                    InstructionKind::Const(Constant::Integer(42)),
                ),
                inst(1, None, InstructionKind::ExitScope(1)),
            ],
            TerminatorKind::Return(Some(ValueId(7))),
        ),
        block(
            vec![inst(0, None, InstructionKind::MatchFail(BlockId(0)))],
            TerminatorKind::Jump(BlockId(7)),
        ),
    ];
    accepted(&valid);
    for instruction in [
        inst(0, None, InstructionKind::Destroy(PlaceId(1))),
        inst(0, val(1000, reference), InstructionKind::Move(PlaceId(1))),
    ] {
        let mut bad = valid.clone();
        bad.functions[0].blocks[3]
            .instructions
            .insert(1, instruction);
        let error = validate(&bad).unwrap_err().to_string();
        assert!(error.contains("pending match capture"), "{error}");
        rejected(&bad);
    }
}
