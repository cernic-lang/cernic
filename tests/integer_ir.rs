use cernic::{check, ir::*, ir_validation::validate, lowering, semantic::Type, source::Source};
fn fixture(text: &str) -> Program {
    lowering::lower(&check(&Source::new("integer IR", text)).unwrap())
        .unwrap()
        .program()
        .clone()
}
fn conversion(p: &mut Program) -> &mut Instruction {
    p.functions[0]
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.instructions)
        .find(|i| matches!(i.kind, InstructionKind::Convert { .. }))
        .unwrap()
}
fn invalid(p: Program, reason: &str) {
    let e = validate(&p).unwrap_err();
    assert!(e.0.contains(reason), "{e:?}; expected {reason}");
}
#[test]
fn conversion_operand_availability_and_exact_destination_are_independent() {
    let source = "fn f(a:i32)->u8{return u8.checked(a);}";
    validate(&fixture(source)).unwrap();
    let mut p = fixture(source);
    if let InstructionKind::Convert { value, .. } = &mut conversion(&mut p).kind {
        *value = ValueId(usize::MAX);
    }
    invalid(p, "undefined");
    let mut p = fixture(source);
    if let InstructionKind::Convert { destination, .. } = &mut conversion(&mut p).kind {
        *destination = Type::U16;
    }
    invalid(p, "result type");
    let mut p = fixture(source);
    if let InstructionKind::Convert { destination, .. } = &mut conversion(&mut p).kind {
        *destination = Type::Bool;
    }
    invalid(p, "integer destination");
    let mut p = fixture(source);
    conversion(&mut p).result = None;
    invalid(p, "result");
}
#[test]
fn conversion_rejects_noninteger_operands_without_trusting_source() {
    let mut p = fixture("fn f()->u8{return u8.checked(1);}");
    let v = p.functions[0]
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.instructions)
        .find(|i| matches!(i.kind, InstructionKind::Const(Constant::Integer(_))))
        .unwrap();
    v.kind = InstructionKind::Const(Constant::Boolean(true));
    v.result.as_mut().unwrap().ty = Type::Bool;
    invalid(p, "integer operand");
}
#[test]
fn raw_constants_and_static_initializers_enforce_all_narrow_ranges() {
    for (ty, name, lo, hi) in [
        (Type::I8, "i8", -128, 127),
        (Type::U8, "u8", 0, 255),
        (Type::I16, "i16", -32768, 32767),
        (Type::U16, "u16", 0, 65535),
    ] {
        for n in [lo, hi] {
            validate(&fixture(&format!(
                "static S:{name}={n};fn f()->{name}{{return {n};}}"
            )))
            .unwrap();
        }
        for n in [lo - 1, hi + 1] {
            let mut p = fixture(&format!("fn f()->{name}{{return 0;}}"));
            let v = p.functions[0]
                .blocks
                .iter_mut()
                .flat_map(|b| &mut b.instructions)
                .find(|i| matches!(i.kind, InstructionKind::Const(_)))
                .unwrap();
            v.kind = InstructionKind::Const(Constant::Integer(n));
            v.result.as_mut().unwrap().ty = ty;
            invalid(p, "not representable");
            let mut p = fixture(&format!("static S:{name}=0;"));
            p.statics[0].initializer[0].primitive = Some(Constant::Integer(n));
            invalid(p, "static primitive");
        }
    }
}
#[test]
fn explicit_conversion_does_not_authorize_lossy_widen_instructions() {
    for policy in ["checked", "wrapping", "saturating"] {
        let mut p = fixture(&format!("fn f(a:i32)->u8{{return u8.{policy}(a);}}"));
        validate(&p).unwrap();
        let i = conversion(&mut p);
        let InstructionKind::Convert { value, .. } = i.kind else {
            unreachable!()
        };
        i.kind = InstructionKind::Widen(value);
        invalid(p, "invalid widening");
    }
}

#[test]
fn narrow_arithmetic_bitwise_comparisons_and_indices_reject_malformed_types() {
    for op in ["+", "|", "=="] {
        let result = if op == "==" { "bool" } else { "u8" };
        let source = format!("fn f(a:u8,b:u8)->{result}{{return a{op}b;}}");
        let mut p = fixture(&source);
        validate(&p).unwrap();
        let i = p.functions[0]
            .blocks
            .iter_mut()
            .flat_map(|b| &mut b.instructions)
            .find(|i| matches!(i.kind, InstructionKind::Binary { .. }))
            .unwrap();
        i.result.as_mut().unwrap().ty = Type::U16;
        invalid(p, "result type");
        let mut p = fixture(&source);
        let i = p.functions[0]
            .blocks
            .iter_mut()
            .flat_map(|b| &mut b.instructions)
            .find(|i| matches!(i.kind, InstructionKind::Binary { .. }))
            .unwrap();
        let InstructionKind::Binary { left, .. } = i.kind else {
            unreachable!()
        };
        let operand = p.functions[0]
            .blocks
            .iter_mut()
            .flat_map(|b| &mut b.instructions)
            .find(|i| i.result.is_some_and(|v| v.id == left))
            .unwrap();
        operand.kind = InstructionKind::Const(Constant::Integer(1));
        operand.result.as_mut().unwrap().ty = Type::U16;
        invalid(p, "binary operand type mismatch");
    }
    let mut p = fixture("fn f(i:u8)->i32{let b:bool=true;let a:[i32;1]=[42];return a[i];}");
    let boolean = p.functions[0]
        .blocks
        .iter()
        .flat_map(|b| &b.instructions)
        .find(|i| matches!(i.kind, InstructionKind::Const(Constant::Boolean(_))))
        .unwrap()
        .result
        .unwrap()
        .id;
    let index = p.functions[0]
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.instructions)
        .find(|i| matches!(i.kind, InstructionKind::CheckIndex { .. }))
        .unwrap();
    if let InstructionKind::CheckIndex { value, .. } = &mut index.kind {
        *value = boolean;
    }
    invalid(p, "integer");
}
