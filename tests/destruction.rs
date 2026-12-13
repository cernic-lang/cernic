use cernic::{
    ir::*,
    ir_validation::validate,
    source::{Source, Span},
};

const PREFIX: &str = "struct R { id: i32 } drop R(self) { let id: i32 = self.id; } ";
fn raw(body: &str) -> Program {
    let source = Source::new("destruction-ir", format!("{PREFIX} {body}"));
    cernic::lowering::lower(&cernic::check(&source).unwrap())
        .unwrap()
        .program()
        .clone()
}
fn instructions(p: &mut Program) -> impl Iterator<Item = &mut Instruction> {
    p.functions[1]
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.instructions)
}
fn invalid(p: &Program, message: &str) {
    let error = validate(p).unwrap_err();
    assert!(error.0.contains(message), "{error}; expected {message}");
}

#[test]
fn incorrect_replacement_effects_are_rejected() {
    let original = raw("fn f() -> unit { var r: R = R { id: 1 }; r = R { id: 2 }; return; }");
    for generic in [false, true] {
        let mut p = original.clone();
        for i in instructions(&mut p) {
            if let InstructionKind::Replace { place, value, .. } = i.kind {
                i.kind = if generic {
                    InstructionKind::Store { place, value }
                } else {
                    InstructionKind::Initialize { place, value }
                };
            }
        }
        invalid(
            &p,
            if generic {
                "generic store"
            } else {
                "overwrite a live"
            },
        );
    }
    let mut p = original.clone();
    p.functions[1].blocks[0]
        .instructions
        .retain(|i| !matches!(i.kind, InstructionKind::Protect(_)));
    invalid(&p, "definite destination protection");
    let mut p = original.clone();
    for i in instructions(&mut p) {
        if let InstructionKind::Replace { conditional, .. } = &mut i.kind {
            *conditional = true;
        }
    }
    invalid(&p, "occupancy mode");
    let mut p = original;
    let block = &mut p.functions[1].blocks[0];
    let replace = block
        .instructions
        .iter()
        .position(|i| matches!(i.kind, InstructionKind::Replace { .. }))
        .unwrap();
    let mut premature = block.instructions[replace].clone();
    premature.kind = InstructionKind::Destroy(PlaceId(0));
    block.instructions.insert(replace, premature);
    invalid(&p, "destroy protected");
}

#[test]
fn conditional_cleanup_uses_only_its_own_occupancy() {
    let original = raw(
        "fn f(flag: bool) -> unit { let r: R; let vacant: R; if flag { r = R { id: 1 }; } return; }",
    );
    let mut p = original.clone();
    for i in instructions(&mut p) {
        if let InstructionKind::CleanupIf(place) = i.kind {
            i.kind = InstructionKind::Cleanup(place);
        }
    }
    invalid(&p, "uninitialized");
    let mut p = original.clone();
    for i in instructions(&mut p) {
        if matches!(i.kind, InstructionKind::CleanupIf(_)) {
            i.kind = InstructionKind::CleanupIf(PlaceId(2));
        }
    }
    invalid(&p, "mixed active occupancy");
    let mut p = original;
    for b in &mut p.functions[1].blocks {
        b.instructions
            .retain(|i| !matches!(i.kind, InstructionKind::CleanupIf(_)));
    }
    invalid(&p, "outstanding destruction");
    let mut p = raw(
        "fn f(flag: bool) -> unit { var r: R; if flag { r = R { id: 1 }; } r = R { id: 2 }; return; }",
    );
    for i in instructions(&mut p) {
        if let InstructionKind::Replace { conditional, .. } = &mut i.kind {
            *conditional = false;
        }
    }
    invalid(&p, "occupancy mode");
}

#[test]
fn omitted_scope_cleanup_and_stale_cyclic_occupancy_are_rejected() {
    for source in [
        "fn f() -> unit { { let r: R = R { id: 1 }; } return; }",
        "fn f(flag: bool) -> unit { while flag { let r: R; if flag { r = R { id: 1 }; } } return; }",
    ] {
        let mut p = raw(source);
        for b in &mut p.functions[1].blocks {
            b.instructions.retain(|i| {
                !matches!(
                    i.kind,
                    InstructionKind::Cleanup(_) | InstructionKind::CleanupIf(_)
                )
            });
        }
        invalid(&p, "outstanding destruction obligation at scope exit");
    }
    let mut p = raw("fn f(flag: bool) -> unit { while flag { let r: R = R { id: 1 }; } return; }");
    for b in &mut p.functions[1].blocks {
        b.instructions.retain(|i| {
            !matches!(
                i.kind,
                InstructionKind::EnterScope(_) | InstructionKind::ExitScope(_)
            )
        });
        for i in &mut b.instructions {
            i.scope = 0;
        }
        b.terminator.as_mut().unwrap().scope = 0;
    }
    for place in &mut p.functions[1].places {
        place.scope = 0;
    }
    invalid(&p, "already active");
}

#[test]
fn outgoing_and_intermediate_owners_cannot_be_lost_or_destroyed_twice() {
    let mut p = raw("fn f() -> R { let r: R = R { id: 1 }; return move r; }");
    let f = &mut p.functions[1];
    let span = f.span;
    f.blocks[0].instructions.push(Instruction {
        result: None,
        kind: InstructionKind::Destroy(PlaceId(0)),
        scope: 0,
        span,
    });
    invalid(&p, "moved-from");
    let mut p = raw("fn f() -> R { return R { id: 1 }; }");
    let f = &mut p.functions[1];
    let TerminatorKind::Return(Some(value)) = f.blocks[0].terminator.as_ref().unwrap().kind else {
        panic!()
    };
    let destination = PlaceId(f.places.len());
    f.places.push(Place {
        name: None,
        ty: cernic::semantic::Type::Struct(0),
        mutable: true,
        kind: PlaceKind::Internal,
        scope: 0,
        span: f.span,
    });
    f.blocks[0].instructions.push(Instruction {
        result: None,
        kind: InstructionKind::Initialize {
            place: destination,
            value,
        },
        scope: 0,
        span: f.span,
    });
    invalid(&p, "consumed twice");
    let mut p =
        raw("fn f() -> unit { create(); return; } fn create() -> R { return R { id: 1 }; }");
    for b in &mut p.functions[1].blocks {
        b.instructions
            .retain(|i| !matches!(i.kind, InstructionKind::Destroy(_)));
    }
    invalid(&p, "full-expression boundary");
}

#[test]
fn receiver_cannot_be_reclassified_consumed_or_reentered() {
    let original = raw("fn f() -> unit { return; }");
    let mut p = original.clone();
    let span = p.functions[0].span;
    p.functions[0].blocks[0].instructions.push(Instruction {
        result: None,
        kind: InstructionKind::Destroy(PlaceId(0)),
        scope: 0,
        span,
    });
    invalid(&p, "restricted receiver");
    let mut p = original.clone();
    p.functions[0].blocks[0].instructions.push(Instruction {
        result: Some(Value {
            id: ValueId(100),
            ty: cernic::semantic::Type::Struct(0),
        }),
        kind: InstructionKind::Move(PlaceId(0)),
        scope: 0,
        span,
    });
    invalid(&p, "restricted receiver");
    let mut p = original;
    // Directly constructed loop through the ABI receiver entry must not reset it.
    p.functions[0].blocks[0]
        .instructions
        .retain(|i| matches!(i.kind, InstructionKind::Receiver(_)));
    p.functions[0].blocks[0].terminator = Some(Terminator {
        kind: TerminatorKind::Jump(BlockId(0)),
        scope: 0,
        span: Span::new(0, 0),
    });
    invalid(&p, "entry block cannot have CFG predecessors");
}

#[test]
fn explicit_drop_and_protection_are_source_checked() {
    for body in [
        "let r: R; drop r; return;",
        "let r: R = R { id: 1 }; let s: R = move r; drop r; return;",
        "let r: R = R { id: 1 }; drop r; drop r; return;",
        "let r: R = R { id: 1 }; drop r; r = R { id: 2 }; return;",
        "var r: R = R { id: 1 }; r = move r; return;",
        "let r: R = R { id: 1 }; drop r.id; return;",
    ] {
        let text = format!("{PREFIX} fn f() -> unit {{ {body} }}");
        assert!(
            cernic::check(&Source::new("invalid-drop", text)).is_err(),
            "{body}"
        );
    }
}

#[test]
fn possible_protection_forbids_destruction_at_a_join() {
    let mut p = raw("fn f(flag: bool) -> unit { var r: R = R { id: 1 }; return; }");
    let f = &mut p.functions[1];
    let span = f.span;
    f.blocks[0]
        .instructions
        .retain(|i| !matches!(i.kind, InstructionKind::Cleanup(_)));
    f.blocks[0].instructions.push(Instruction {
        result: Some(Value {
            id: ValueId(100),
            ty: cernic::semantic::Type::Bool,
        }),
        kind: InstructionKind::Load(PlaceId(0)),
        scope: 0,
        span,
    });
    f.blocks[0].terminator = Some(Terminator {
        kind: TerminatorKind::Branch {
            condition: ValueId(100),
            then_block: BlockId(1),
            else_block: BlockId(2),
        },
        scope: 0,
        span,
    });
    for protected in [true, false] {
        f.blocks.push(BasicBlock {
            instructions: if protected {
                vec![Instruction {
                    result: None,
                    kind: InstructionKind::Protect(PlaceId(1)),
                    scope: 0,
                    span,
                }]
            } else {
                vec![]
            },
            terminator: Some(Terminator {
                kind: TerminatorKind::Jump(BlockId(3)),
                scope: 0,
                span,
            }),
        });
    }
    f.blocks.push(BasicBlock {
        instructions: vec![Instruction {
            result: None,
            kind: InstructionKind::Destroy(PlaceId(1)),
            scope: 0,
            span,
        }],
        terminator: Some(Terminator {
            kind: TerminatorKind::Return(None),
            scope: 0,
            span,
        }),
    });
    invalid(&p, "destroy protected");
}

#[test]
fn noncompleting_scope_has_no_artificial_cleanup_exit() {
    let p = raw("fn f() -> unit { let r: R = R { id: 1 }; loop {} }");
    assert!(
        p.functions[1]
            .blocks
            .iter()
            .all(|b| !b.instructions.iter().any(|i| matches!(
                i.kind,
                InstructionKind::Cleanup(_) | InstructionKind::CleanupIf(_)
            )))
    );
    validate(&p).unwrap();
}

#[test]
fn entry_edges_cannot_reacquire_owned_parameters() {
    let original =
        raw("fn f(r: R) -> unit { drop r; return; } fn consume(r: R) -> unit { return; }");
    for direct_transfer in [false, true] {
        for other_block in [false, true] {
            let mut p = original.clone();
            let f = &mut p.functions[1];
            let span = f.span;
            if direct_transfer {
                // Legal for a single invocation: transfer the incoming owned SSA
                // value directly to a callee, without initializing its place.
                f.blocks[0].instructions = vec![
                    Instruction {
                        result: Some(Value {
                            id: ValueId(0),
                            ty: cernic::semantic::Type::Struct(0),
                        }),
                        kind: InstructionKind::Parameter(0),
                        scope: 0,
                        span,
                    },
                    Instruction {
                        result: Some(Value {
                            id: ValueId(1),
                            ty: cernic::semantic::Type::Unit,
                        }),
                        kind: InstructionKind::Call {
                            function: FunctionId(2),
                            arguments: vec![ValueId(0)],
                        },
                        scope: 0,
                        span,
                    },
                ];
            }
            validate(&p).unwrap();
            let f = &mut p.functions[1];
            if other_block {
                f.blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Jump(BlockId(1));
                f.blocks.push(BasicBlock {
                    instructions: vec![],
                    terminator: Some(Terminator {
                        kind: TerminatorKind::Jump(f.entry),
                        scope: 0,
                        span,
                    }),
                });
            } else {
                f.blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Jump(f.entry);
            }
            invalid(&p, "entry block cannot have CFG predecessors");
        }
    }
}
