use cernic::{
    check,
    indexed::{AccessId, Step},
    ir::*,
    ir_validation::validate,
    lowering,
    semantic::Type,
    source::Source,
};
fn raw(text: &str) -> Program {
    lowering::lower(&check(&Source::new("raw-index", text)).unwrap())
        .unwrap()
        .program()
        .clone()
}
fn read() -> Program {
    raw("fn f(i:i32)->i32{let a:[i32;2]=[20,42];return a[i];}")
}
fn write() -> Program {
    raw("fn f(i:i32)->i32{var a:[i32;2]=[20,0];a[i]=42;return a[1];}")
}
fn reject(p: Program, reason: &str) {
    let e = validate(&p).unwrap_err();
    assert!(e.0.contains(reason), "{e}; expected {reason}");
}
fn instruction(p: &mut Program, test: impl Fn(&InstructionKind) -> bool) -> &mut Instruction {
    p.functions[0]
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.instructions)
        .find(|i| test(&i.kind))
        .unwrap()
}
#[test]
fn valid_checked_ir_has_explicit_plan_and_bounds_operations() {
    for p in [
        read(),
        write(),
        raw("fn f(a:&[unit;0],i:u64)->unit{let u:unit=a[i];return;}"),
    ] {
        validate(&p).unwrap();
        assert_eq!(p.functions[0].accesses.len(), 1);
    }
}
#[test]
fn invalid_roots_paths_and_index_identities_are_controlled() {
    let mut p = read();
    p.functions[0].accesses[0].root = PlaceId(999);
    reject(p, "root identity");
    let mut p = read();
    instruction(&mut p, |k| matches!(k, InstructionKind::ReadIndexed(_))).kind =
        InstructionKind::ReadIndexed(AccessId(99));
    reject(p, "access identity");
    let mut p = read();
    p.functions[0].accesses[0].path = vec![Step::Runtime; 65].into_boxed_slice();
    reject(p, "depth");
    let mut p = read();
    p.functions[0].accesses[0].path = vec![
        Step::Fixed(cernic::aggregate::ProjectionStep::Index(99)),
        Step::Runtime,
    ]
    .into_boxed_slice();
    reject(p, "out of bounds");
    let mut p = read();
    p.functions[0].accesses[0].root = PlaceId(0);
    reject(p, "requires an array");
}
#[test]
fn index_operands_and_selected_types_are_independently_checked() {
    let mut p = read();
    if let InstructionKind::CheckIndex { value, .. } =
        &mut instruction(&mut p, |k| matches!(k, InstructionKind::CheckIndex { .. })).kind
    {
        *value = ValueId(999);
    }
    reject(p, "undefined");
    let mut p = read();
    let i = instruction(&mut p, |k| matches!(k, InstructionKind::Load(PlaceId(0))));
    i.kind = InstructionKind::Const(Constant::Boolean(true));
    i.result.as_mut().unwrap().ty = Type::Bool;
    reject(p, "requires an integer");
    let mut p = read();
    instruction(&mut p, |k| matches!(k, InstructionKind::ReadIndexed(_)))
        .result
        .as_mut()
        .unwrap()
        .ty = Type::U64;
    reject(p, "result type");
    let mut p = write();
    let i = instruction(&mut p, |k| {
        matches!(k, InstructionKind::Const(Constant::Integer(42)))
    });
    i.result.as_mut().unwrap().ty = Type::U64;
    reject(p, "write type mismatch");
}
#[test]
fn bounds_evidence_cannot_be_missing_repeated_or_misattributed() {
    let mut p = read();
    p.functions[0].blocks[0]
        .instructions
        .retain(|i| !matches!(i.kind, InstructionKind::CheckIndex { .. }));
    reject(p, "complete bounds evidence");
    let mut p = read();
    if let InstructionKind::CheckIndex { step, .. } =
        &mut instruction(&mut p, |k| matches!(k, InstructionKind::CheckIndex { .. })).kind
    {
        *step = 1;
    }
    reject(p, "bounds step");
    let mut p = read();
    let i = instruction(&mut p, |k| matches!(k, InstructionKind::CheckIndex { .. })).clone();
    let at = p.functions[0].blocks[0]
        .instructions
        .iter()
        .position(|i| matches!(i.kind, InstructionKind::ReadIndexed(_)))
        .unwrap();
    p.functions[0].blocks[0].instructions.insert(at, i);
    reject(p, "bounds evidence");
    let mut p =
        raw("fn f(i:i32)->i32{let a:[i32;2]=[20,42];let b:[i32;2]=[1,2];return a[i]+b[i];}");
    if let InstructionKind::CheckIndex { access, .. } =
        &mut instruction(&mut p, |k| matches!(k, InstructionKind::CheckIndex { .. })).kind
    {
        *access = AccessId(1);
    }
    reject(p, "bounds evidence");
}
#[test]
fn destination_establishment_and_consumption_are_mandatory() {
    let mut p = write();
    p.functions[0].blocks[0]
        .instructions
        .retain(|i| !matches!(i.kind, InstructionKind::ProtectIndexed(_)));
    reject(p, "fresh protected destination");
    let mut p = write();
    let i = instruction(&mut p, |k| {
        matches!(k, InstructionKind::WriteIndexed { .. })
    })
    .clone();
    let at = p.functions[0].blocks[0]
        .instructions
        .iter()
        .position(|i| matches!(i.kind, InstructionKind::WriteIndexed { .. }))
        .unwrap();
    p.functions[0].blocks[0].instructions.insert(at, i);
    reject(p, "fresh protected destination");
    let mut p = read();
    p.functions[0].blocks[0]
        .instructions
        .retain(|i| !matches!(i.kind, InstructionKind::BeginIndexed(_)));
    reject(p, "exactly one begin");
}
#[test]
fn pending_destinations_cannot_be_invalidated_or_cross_inconsistent_joins() {
    let mut p = read();
    let root = p.functions[0].accesses[0].root;
    let ty = p.functions[0].places[root.0].ty;
    let at = p.functions[0].blocks[0]
        .instructions
        .iter()
        .position(|i| matches!(i.kind, InstructionKind::CheckIndex { .. }))
        .unwrap();
    let mut i = p.functions[0].blocks[0].instructions[at].clone();
    i.kind = InstructionKind::Move(root);
    i.result = Some(Value {
        id: ValueId(999),
        ty,
    });
    p.functions[0].blocks[0].instructions.insert(at, i);
    reject(p, "invalidate storage");
    let mut p = raw("fn f(i:i32)->i32{var a:[bool;1]=[false];a[i]=true&&false;return 42;}");
    let b = &mut p.functions[0].blocks[0];
    let at = b
        .instructions
        .iter()
        .position(|i| matches!(i.kind, InstructionKind::ProtectIndexed(_)))
        .unwrap();
    let protection = b.instructions.remove(at);
    let TerminatorKind::Branch { then_block, .. } = b.terminator.as_ref().unwrap().kind else {
        panic!("expected short circuit");
    };
    p.functions[0].blocks[then_block.0]
        .instructions
        .insert(0, protection);
    reject(p, "state mismatch");
}
#[test]
fn indexed_permissions_and_copy_are_not_trusted() {
    let mut p = write();
    let root = p.functions[0].accesses[0].root;
    p.functions[0].places[root.0].mutable = false;
    reject(p, "mutable owner");
    let mut p = raw("fn f(a:&[i32;1],i:i32)->i32{return a[i];}");
    let i = instruction(&mut p, |k| matches!(k, InstructionKind::ReadIndexed(_)));
    i.kind = InstructionKind::ProtectIndexed(AccessId(0));
    i.result = None;
    reject(p, "exclusive reference");
    let mut p = raw("copy struct P{x:i32}fn f(a:&[P;1],i:i32)->P{return a[i];}");
    p.structs[0].copy = false;
    reject(p, "requires Copy");
}
#[test]
fn independent_instruction_and_plan_limits_reject_before_expansion() {
    let mut p = read();
    let mut i = p.functions[0].blocks[0].instructions[0].clone();
    i.kind = InstructionKind::EndExpression;
    i.result = None;
    p.functions[0].blocks[0].instructions = vec![i; 262145];
    reject(p, "generated IR instruction limit");
    let mut p = read();
    let plan = p.functions[0].accesses[0].clone();
    p.functions[0].accesses.push(plan);
    reject(p, "exactly one begin");
}

#[test]
fn active_destination_inspection_work_is_bounded_before_scanning() {
    let mut expression = "i".to_string();
    for _ in 0..60 {
        expression = format!("a[{expression}]");
    }
    let mut p = raw(&format!(
        "fn f(i:i32)->i32{{let a:[i32;1]=[0];return {expression};}}"
    ));
    validate(&p).unwrap();
    let b = &mut p.functions[0].blocks[0];
    let at = b
        .instructions
        .iter()
        .position(|i| matches!(i.kind, InstructionKind::CheckIndex { .. }))
        .unwrap();
    let span = b.instructions[at].span;
    let extra = (0..5000).map(|n| Instruction {
        result: Some(Value {
            id: ValueId(10000 + n),
            ty: Type::Unit,
        }),
        kind: InstructionKind::Const(Constant::Unit),
        scope: 0,
        span,
    });
    b.instructions.splice(at..at, extra);
    reject(p, "checked destination analysis resource limit");
}
