use cernic::{ir::*, semantic::Type, source::Source};

fn lower(text: &str) -> Program {
    cernic::lowering::lower(&cernic::check(&Source::new("ir-test", text)).unwrap())
        .unwrap()
        .program()
        .clone()
}
fn instructions(f: &Function) -> impl Iterator<Item = &Instruction> {
    f.blocks.iter().flat_map(|b| &b.instructions)
}
fn reachable(f: &Function, start: BlockId, target: BlockId) -> bool {
    let mut seen = vec![false; f.blocks.len()];
    let mut work = vec![start];
    while let Some(b) = work.pop() {
        if b == target {
            return true;
        }
        if seen[b.0] {
            continue;
        }
        seen[b.0] = true;
        work.extend(f.blocks[b.0].terminator.as_ref().unwrap().kind.successors());
    }
    false
}

#[test]
fn widening_happens_after_i32_addition_before_i64_operand() {
    let program = lower("fn f(a: i32, b: i64) -> i64 { return (a + a) + b; }");
    let f = &program.functions[0];
    let inst = &f.blocks[0].instructions;
    let adds: Vec<_> = inst
        .iter()
        .enumerate()
        .filter(|(_, i)| {
            matches!(
                i.kind,
                InstructionKind::Binary {
                    op: BinaryOp::Add,
                    ..
                }
            )
        })
        .collect();
    let (widen_index, widen) = inst
        .iter()
        .enumerate()
        .find(|(_, i)| matches!(i.kind, InstructionKind::Widen(_)))
        .unwrap();
    assert_eq!(adds[0].1.result.unwrap().ty, Type::I32);
    assert_eq!(widen.result.unwrap().ty, Type::I64);
    assert_eq!(adds[1].1.result.unwrap().ty, Type::I64);
    assert!(adds[0].0 < widen_index && widen_index < adds[1].0);
    let InstructionKind::Widen(input) = widen.kind else {
        panic!()
    };
    assert_eq!(input, adds[0].1.result.unwrap().id);
    let load_b = inst
        .iter()
        .position(|i| matches!(i.kind, InstructionKind::Load(PlaceId(1))))
        .unwrap();
    assert!(widen_index < load_b);
}

#[test]
fn signed_minima_are_constants_and_other_negation_remains_an_instruction() {
    let p = lower(
        "fn a() -> i32 { return -2147483648; } fn b() -> i64 { return -9223372036854775808; } fn c(x: i32) -> i32 { return -x; }",
    );
    for (f, n) in p.functions[..2]
        .iter()
        .zip([i32::MIN as i128, i64::MIN as i128])
    {
        let inst: Vec<_> = instructions(f).collect();
        assert_eq!(inst.len(), 1);
        assert!(matches!(inst[0].kind, InstructionKind::Const(Constant::Integer(v)) if v == n));
    }
    assert!(instructions(&p.functions[2]).any(|i| matches!(
        i.kind,
        InstructionKind::Unary {
            op: UnaryOp::Neg,
            ..
        }
    )));
    let p = lower("fn f() -> i32 { return -(1); }");
    assert!(instructions(&p.functions[0]).any(|i| matches!(
        i.kind,
        InstructionKind::Unary {
            op: UnaryOp::Neg,
            ..
        }
    )));
}

#[test]
fn complete_branches_have_no_join_and_partial_returns_keep_continuation() {
    let p = lower("fn f(b: bool) -> i32 { if b { return 1; } else { return 2; } return 99; }");
    let f = &p.functions[0];
    assert_eq!(f.blocks.len(), 3);
    assert_eq!(
        f.blocks
            .iter()
            .filter(|b| matches!(
                b.terminator.as_ref().unwrap().kind,
                TerminatorKind::Return(_)
            ))
            .count(),
        2
    );
    assert!(
        !instructions(f).any(|i| matches!(i.kind, InstructionKind::Const(Constant::Integer(99))))
    );
    let p = lower("fn f(b: bool) -> i32 { if b { return 1; } return 2; }");
    let f = &p.functions[0];
    let TerminatorKind::Branch {
        then_block,
        else_block,
        ..
    } = f.blocks[0].terminator.as_ref().unwrap().kind
    else {
        panic!()
    };
    assert!(matches!(
        f.blocks[then_block.0].terminator.as_ref().unwrap().kind,
        TerminatorKind::Return(_)
    ));
    assert!(matches!(
        f.blocks[else_block.0].terminator.as_ref().unwrap().kind,
        TerminatorKind::Jump(_)
    ));
}

#[test]
fn both_fallthrough_branches_store_outer_place_and_join() {
    let p =
        lower("fn f(b: bool) -> i32 { var x: i32 = 0; if b { x = 1; } else { x = 2; } return x; }");
    let f = &p.functions[0];
    assert_eq!(f.blocks.len(), 4);
    let TerminatorKind::Branch {
        then_block,
        else_block,
        ..
    } = f.blocks[0].terminator.as_ref().unwrap().kind
    else {
        panic!()
    };
    let mut joins = vec![];
    for b in [then_block, else_block] {
        assert!(f.blocks[b.0].instructions.iter().any(|i| matches!(
            i.kind,
            InstructionKind::Store {
                place: PlaceId(1),
                ..
            }
        )));
        let TerminatorKind::Jump(join) = f.blocks[b.0].terminator.as_ref().unwrap().kind else {
            panic!()
        };
        joins.push(join);
    }
    assert_eq!(joins[0], joins[1]);
    assert!(
        f.blocks[joins[0].0]
            .instructions
            .iter()
            .any(|i| matches!(i.kind, InstructionKind::Load(PlaceId(1))))
    );
}

#[test]
fn short_circuit_calls_exist_only_on_required_successor() {
    for (op, rhs_on_true) in [("&&", true), ("||", false)] {
        let p = lower(&format!(
            "fn expensive() -> bool {{ return true; }} fn f() -> bool {{ return false {op} expensive(); }}"
        ));
        let f = &p.functions[1];
        let TerminatorKind::Branch {
            then_block,
            else_block,
            ..
        } = f.blocks[0].terminator.as_ref().unwrap().kind
        else {
            panic!()
        };
        let call_block = BlockId(
            f.blocks
                .iter()
                .position(|b| {
                    b.instructions.iter().any(|i| {
                        matches!(
                            i.kind,
                            InstructionKind::Call {
                                function: FunctionId(0),
                                ..
                            }
                        )
                    })
                })
                .unwrap(),
        );
        let (rhs, skipped) = if rhs_on_true {
            (then_block, else_block)
        } else {
            (else_block, then_block)
        };
        assert!(reachable(f, rhs, call_block));
        assert!(!reachable(f, skipped, call_block));
        assert_eq!(
            f.places
                .iter()
                .filter(|p| p.kind == PlaceKind::Internal && p.ty == Type::Bool)
                .count(),
            1
        );
    }
}

#[test]
fn surrounding_calls_and_arguments_preserve_written_order_across_branches() {
    let p = lower(
        "fn a() -> bool { return true; } fn b() -> bool { return false; } fn c() -> bool { return true; } fn consume(x: bool, y: bool, z: bool) -> bool { return x; } fn f() -> bool { return consume(a(), b() && c(), a()); }",
    );
    let f = &p.functions[4];
    let calls: Vec<_> = f.blocks[0]
        .instructions
        .iter()
        .filter_map(|i| {
            if let InstructionKind::Call { function, .. } = i.kind {
                Some(function.0)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(calls, [0, 1]);
    let final_block = f
        .blocks
        .iter()
        .find(|b| {
            b.instructions.iter().any(|i| {
                matches!(
                    i.kind,
                    InstructionKind::Call {
                        function: FunctionId(3),
                        ..
                    }
                )
            })
        })
        .unwrap();
    let calls: Vec<_> = final_block
        .instructions
        .iter()
        .filter_map(|i| {
            if let InstructionKind::Call { function, .. } = i.kind {
                Some(function.0)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(calls, [0, 3]);
    let InstructionKind::Call { arguments, .. } = &final_block.instructions.last().unwrap().kind
    else {
        panic!()
    };
    assert_eq!(arguments.len(), 3);
    for argument in arguments {
        assert!(
            final_block
                .instructions
                .iter()
                .any(|i| i.result.is_some_and(|v| v.id == *argument)
                    && matches!(i.kind, InstructionKind::Load(_)))
        );
    }
}

#[test]
fn unit_values_never_become_integer_constants() {
    let p =
        lower("fn u() -> unit { return; } fn f() -> unit { let x: unit = u(); u(); return x; }");
    assert!(
        instructions(&p.functions[1])
            .filter(|i| matches!(i.kind, InstructionKind::Call { .. }))
            .all(|i| i.result.unwrap().ty == Type::Unit)
    );
    assert!(
        !p.functions
            .iter()
            .flat_map(instructions)
            .any(|i| matches!(i.kind, InstructionKind::Const(Constant::Integer(_))))
    );
}

#[test]
fn nested_short_circuit_results_cross_blocks_only_through_places() {
    let p =
        lower("fn f(a: bool, b: bool, c: bool) -> bool { return (a && b) == (b || (c && a)); }");
    cernic::ir_validation::validate(&p).unwrap();
    assert_eq!(
        p.functions[0]
            .blocks
            .iter()
            .filter(|b| matches!(
                b.terminator.as_ref().unwrap().kind,
                TerminatorKind::Branch { .. }
            ))
            .count(),
        3
    );
}

#[test]
fn repetitions_keep_one_initializer_and_zero_execution_arm() {
    for count in [0, 1, 3] {
        let p = lower(&format!(
            "fn value()->i32{{return 42;}}fn f()->[i32;{count}]{{return [value();{count}];}}"
        ));
        let f = &p.functions[1];
        assert_eq!(
            instructions(f)
                .filter(|i| matches!(i.kind, InstructionKind::Call { .. }))
                .count(),
            1
        );
        let array = instructions(f)
            .find_map(|i| {
                if let InstructionKind::Array { elements, .. } = &i.kind {
                    Some(elements)
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(array.len(), count);
        if count == 0 {
            let block = &f.blocks[f.entry.0];
            let TerminatorKind::Branch {
                condition,
                then_block,
                else_block,
            } = block.terminator.as_ref().unwrap().kind
            else {
                panic!()
            };
            assert!(
                block
                    .instructions
                    .iter()
                    .any(|i| i.result.is_some_and(|v| v.id == condition)
                        && matches!(i.kind, InstructionKind::Const(Constant::Boolean(false))))
            );
            let call = f
                .blocks
                .iter()
                .position(|b| {
                    b.instructions
                        .iter()
                        .any(|i| matches!(i.kind, InstructionKind::Call { .. }))
                })
                .unwrap();
            assert!(reachable(f, then_block, BlockId(call)));
            assert!(!reachable(f, else_block, BlockId(call)));
            assert!(!reachable(f, BlockId(call), else_block));
        }
    }
    let p = lower("fn f()->unit{return ();}");
    assert!(
        instructions(&p.functions[0])
            .any(|i| matches!(i.kind, InstructionKind::Const(Constant::Unit)))
    );
}
