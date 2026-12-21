use cernic::{check, ir::*, ir_validation::validate, lowering, semantic::Type, source::Source};
fn fixture(text: &str) -> Program {
    lowering::lower(&check(&Source::new("shift IR", text)).unwrap())
        .unwrap()
        .program()
        .clone()
}
fn shift(p: &mut Program) -> &mut Instruction {
    p.functions[0]
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.instructions)
        .find(|i| {
            matches!(
                i.kind,
                InstructionKind::Binary {
                    op: BinaryOp::ShiftLeft | BinaryOp::ShiftRight,
                    ..
                }
            )
        })
        .unwrap()
}
fn reject(p: Program, reason: &str) {
    let e = validate(&p).unwrap_err();
    assert!(e.0.contains(reason), "{e:?}, expected {reason}");
}
#[test]
fn mixed_shift_operand_types_are_valid_but_results_are_exact() {
    for (left, right) in [("u8", "i64"), ("i16", "u64"), ("u32", "u8"), ("i64", "i16")] {
        for op in ["<<", ">>"] {
            let source = format!("fn f(a:{left},b:{right})->{left}{{return a{op}b;}}");
            validate(&fixture(&source)).unwrap();
            let mut p = fixture(&source);
            shift(&mut p).result.as_mut().unwrap().ty = Type::Bool;
            reject(p, "result type");
            let mut p = fixture(&source);
            shift(&mut p).result = None;
            reject(p, "result");
        }
    }
    // Invalid values remain well-typed operations with mandatory runtime checks.
    for e in ["1<<32", "1>>-1"] {
        validate(&fixture(&format!("fn f()->i32{{return {e};}}"))).unwrap();
    }
}
#[test]
fn shift_operands_require_availability_in_their_own_block() {
    for left in [true, false] {
        let mut p = fixture("fn f(a:u8,b:i64)->u8{return a<<b;}");
        if let InstructionKind::Binary {
            left: a, right: b, ..
        } = &mut shift(&mut p).kind
        {
            if left {
                *a = ValueId(usize::MAX)
            } else {
                *b = ValueId(usize::MAX)
            };
        }
        reject(p, "undefined");
    }
    let mut p = fixture("fn f(c:bool)->i32{if c{return 1<<2;}return 3>>1;}");
    let first = shift(&mut p).result.unwrap().id;
    let last = p.functions[0]
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.instructions)
        .filter(|i| matches!(i.kind, InstructionKind::Binary { .. }))
        .last()
        .unwrap();
    if let InstructionKind::Binary { right, .. } = &mut last.kind {
        *right = first;
    }
    reject(p, "belongs to another block");
}
#[test]
fn noninteger_left_and_count_values_are_independently_rejected() {
    let source = "struct S{x:i32}fn f()->i32{let b:bool=true;let u:unit=();let s:S=S{x:1};let a:[i32;1]=[1];let r:&i32=&s.x;return 1<<1;}";
    for left in [true, false] {
        for which in 0..5 {
            let mut p = fixture(source);
            let bad = p.functions[0]
                .blocks
                .iter()
                .flat_map(|b| &b.instructions)
                .filter_map(|i| i.result)
                .find(|v| match which {
                    0 => v.ty == Type::Bool,
                    1 => v.ty == Type::Unit,
                    2 => matches!(v.ty, Type::Struct(_)),
                    3 => matches!(v.ty, Type::Array(_)),
                    _ => matches!(v.ty, Type::Reference { .. }),
                })
                .unwrap()
                .id;
            if let InstructionKind::Binary {
                left: a, right: b, ..
            } = &mut shift(&mut p).kind
            {
                if left {
                    *a = bad
                } else {
                    *b = bad
                };
            }
            reject(
                p,
                if left {
                    "shift left operand"
                } else {
                    "shift count"
                },
            );
        }
    }
}
#[test]
fn shifts_charge_active_destination_inspection() {
    let mut e = "i".to_owned();
    for _ in 0..60 {
        e = format!("a[{e}]");
    }
    let mut p = fixture(&format!(
        "fn f(i:i32)->i32{{let a:[i32;1]=[0];return {e};}}"
    ));
    validate(&p).unwrap();
    let b = &mut p.functions[0].blocks[0];
    let at = b
        .instructions
        .iter()
        .position(|i| matches!(i.kind, InstructionKind::CheckIndex { .. }))
        .unwrap();
    let zero = b.instructions[..at]
        .iter()
        .find(|i| matches!(i.kind, InstructionKind::Const(Constant::Integer(0))))
        .unwrap()
        .result
        .unwrap()
        .id;
    let span = b.instructions[at].span;
    b.instructions.splice(
        at..at,
        (0..5000).map(|n| Instruction {
            result: Some(Value {
                id: ValueId(10000 + n),
                ty: Type::I32,
            }),
            kind: InstructionKind::Binary {
                op: BinaryOp::ShiftLeft,
                left: zero,
                right: zero,
            },
            scope: 0,
            span,
        }),
    );
    reject(p, "checked destination analysis resource limit");
}
