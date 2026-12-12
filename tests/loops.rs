use cernic::{diagnostics::Phase, ir::*, source::Source};

fn lower(text: &str) -> Program {
    let source = Source::new("loops.cernic", text);
    let checked = cernic::check(&source).unwrap_or_else(|e| panic!("{}", e.render(&source)));
    cernic::lowering::lower(&checked).unwrap().program().clone()
}

#[test]
fn loop_syntax_and_semantic_errors_keep_source_spans() {
    for (text, phase, message, span) in [
        (
            "fn f() -> unit { while 1 {} return; }",
            Phase::Semantic,
            "while condition requires bool",
            "1",
        ),
        (
            "fn f() -> unit { break; return; }",
            Phase::Semantic,
            "break outside",
            "break;",
        ),
        (
            "fn f() -> unit { continue; return; }",
            Phase::Semantic,
            "continue outside",
            "continue;",
        ),
        (
            "fn f() -> unit { loop { break 1; } return; }",
            Phase::Syntax,
            "expected Semi",
            "1",
        ),
        (
            "fn f() -> unit { loop { continue label; } }",
            Phase::Syntax,
            "expected Semi",
            "label",
        ),
        (
            "fn f() -> unit { loop { break label; } }",
            Phase::Syntax,
            "expected Semi",
            "label",
        ),
        (
            "fn f() -> unit { while true return; }",
            Phase::Syntax,
            "expected LBrace",
            "return",
        ),
        (
            "fn f() -> unit { loop true {} }",
            Phase::Syntax,
            "expected LBrace",
            "true",
        ),
        (
            "fn f() -> unit { while {} }",
            Phase::Syntax,
            "expected expression",
            "{",
        ),
        (
            "fn f() -> unit { loop { break } }",
            Phase::Syntax,
            "expected Semi",
            "}",
        ),
        (
            "fn f() -> unit { loop { continue } }",
            Phase::Syntax,
            "expected Semi",
            "}",
        ),
        (
            "fn f() -> i32 { while false { let x: i32 = 1; } return x; }",
            Phase::Semantic,
            "undefined identifier",
            "x",
        ),
        (
            "fn f() -> unit { loop { let x: i32 = 1; let x: i32 = 2; } }",
            Phase::Semantic,
            "duplicate declaration",
            "x",
        ),
        (
            "fn f() -> unit { loop { let x: i32 = 1; x = 2; } }",
            Phase::Semantic,
            "immutable binding",
            "x",
        ),
        (
            "fn f() -> unit { loop { continue; let x: i32 = false; } }",
            Phase::Semantic,
            "incompatible initializer",
            "false",
        ),
        (
            "fn f() -> unit { loop { break; missing(); } return; }",
            Phase::Semantic,
            "undefined function",
            "missing",
        ),
        (
            "fn f() -> unit { loop { return; while 1 {} } }",
            Phase::Semantic,
            "while condition",
            "1",
        ),
        (
            "fn f() -> unit { loop {} } fn g() -> unit { break; }",
            Phase::Semantic,
            "break outside",
            "break;",
        ),
    ] {
        let source = Source::new("invalid-loop.cernic", text);
        let error = cernic::check(&source).unwrap_err();
        assert_eq!(error.phase, phase, "{text}: {error:?}");
        assert!(error.message.contains(message), "{text}: {error:?}");
        assert_eq!(&source.text[error.span.start..error.span.end], span);
    }
}

#[test]
fn structural_outcomes_distinguish_loop_exits_and_noncompletion() {
    for body in [
        "while true { return 42; }",
        "loop { break; }",
        "loop { if true { break; } else { return 42; } }",
        "loop { while true { break; } break; }",
    ] {
        for ty in ["i32", "unit"] {
            let body = if ty == "unit" {
                body.replace("return 42;", "return;")
            } else {
                body.into()
            };
            let source = Source::new("missing-return", format!("fn f() -> {ty} {{ {body} }}"));
            assert!(
                cernic::check(&source)
                    .unwrap_err()
                    .message
                    .contains("reachable exit")
            );
        }
    }
    for body in [
        "loop {}",
        "loop { continue; break; }",
        "loop { return 42; break; }",
        "loop { loop { break; } }",
        "loop { if true { continue; } else { return 42; } break; }",
        "loop { loop {} break; }",
        "while true { return 42; } return 0;",
        "loop { break; } return 0;",
    ] {
        lower(&format!("fn f() -> i32 {{ {body} }}"));
    }
    let p = lower("fn f() -> i32 { loop { continue; break; } }");
    let f = &p.functions[0];
    assert_eq!(f.blocks.len(), 2);
    assert!(f.blocks.iter().all(|b| matches!(
        b.terminator.as_ref().unwrap().kind,
        TerminatorKind::Jump(BlockId(1))
    )));
}

#[test]
fn loop_nesting_and_truncated_syntax_are_bounded() {
    for prefix in ["while true {", "loop {"] {
        let text = format!(
            "fn f() -> unit {{ {}return;{} }}",
            prefix.repeat(200),
            "}".repeat(200)
        );
        assert!(
            cernic::check(&Source::new("deep", text))
                .unwrap_err()
                .message
                .contains("statement nesting")
        );
    }
    let text = "fn f() -> unit { while true { loop { if false { break; } continue; } } return; }";
    for end in 0..text.len() {
        let _ = cernic::check(&Source::new("truncated", &text[..end]));
    }
}

#[test]
fn nested_break_continue_and_short_circuit_back_edges_target_exact_entries() {
    let text = "fn test(n: i32) -> bool { return n < 3; } fn f() -> i32 { var n: i32 = 0; while test(n) && n < 3 { loop { if n == 1 { break; } n = n + 1; continue; } n = n + 1; continue; } return n; }";
    let p = lower(text);
    let f = &p.functions[1];
    let TerminatorKind::Jump(condition_entry) = f.blocks[0].terminator.as_ref().unwrap().kind
    else {
        panic!()
    };
    assert!(
        f.blocks[condition_entry.0]
            .instructions
            .iter()
            .any(|i| matches!(i.kind, InstructionKind::Call { .. }))
    );
    let loop_header = f
        .blocks
        .iter()
        .enumerate()
        .find(|(_, b)| {
            b.instructions
                .iter()
                .any(|i| matches!(i.kind, InstructionKind::EnterScope(2)))
        })
        .unwrap()
        .0;
    let controls: Vec<_> = f
        .blocks
        .iter()
        .filter_map(|b| {
            let t = b.terminator.as_ref().unwrap();
            let source = &text[t.span.start..t.span.end];
            if source == "break;" || source == "continue;" {
                let TerminatorKind::Jump(target) = t.kind else {
                    panic!()
                };
                Some((source, target, t.scope))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(controls.len(), 3);
    assert!(controls.contains(&("continue;", BlockId(loop_header), 2)));
    assert!(controls.contains(&("continue;", condition_entry, 1)));
    let exit = controls.iter().find(|(s, _, _)| *s == "break;").unwrap().1;
    assert_ne!(exit, condition_entry);
    assert_ne!(exit, BlockId(loop_header));
    assert!(f.blocks[exit.0].instructions.iter().any(|i| matches!(
        i.kind,
        InstructionKind::Store {
            place: PlaceId(0),
            ..
        }
    )));
}
