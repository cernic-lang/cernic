//! Hand-built IR: none of these fixtures depends on source lowering.
use cernic::semantic::ReturnOrigin;
fn parameter_origin(origin: ReturnOrigin) -> usize {
    match origin {
        ReturnOrigin::Parameter(p) => p,
        _ => panic!("parameter fixture"),
    }
}
use cernic::{
    ir::*,
    ir_validation::validate,
    semantic::{Scope, Type},
    source::Span,
};
const S: Span = Span { start: 0, end: 1 };
fn r(mutable: bool) -> Type {
    Type::I32.reference(mutable).unwrap()
}
fn inst(result: Option<(usize, Type)>, kind: InstructionKind) -> Instruction {
    Instruction {
        result: result.map(|(id, ty)| Value {
            id: ValueId(id),
            ty,
        }),
        kind,
        scope: 0,
        span: S,
    }
}
fn op(kind: InstructionKind) -> Instruction {
    inst(None, kind)
}
fn value(id: usize, ty: Type, kind: InstructionKind) -> Instruction {
    inst(Some((id, ty)), kind)
}
fn constant(id: usize) -> Instruction {
    value(id, Type::I32, InstructionKind::Const(Constant::Integer(42)))
}
fn store(p: usize, v: usize) -> Instruction {
    op(InstructionKind::Store {
        place: PlaceId(p),
        value: ValueId(v),
    })
}
fn borrow(v: usize, p: usize, mutable: bool) -> Instruction {
    value(
        v,
        r(mutable),
        InstructionKind::Borrow {
            field: cernic::aggregate::ProjectionPath::EMPTY,
            place: PlaceId(p),
            mutable,
        },
    )
}
fn read(v: usize, p: usize) -> Instruction {
    value(
        v,
        Type::I32,
        InstructionKind::ReadRef {
            reference: PlaceId(p),
            field: cernic::aggregate::ProjectionPath::EMPTY,
        },
    )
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
fn place(ty: Type) -> Place {
    Place {
        name: None,
        ty,
        mutable: true,
        kind: PlaceKind::Internal,
        scope: 0,
        span: S,
    }
}
fn base(mutable: bool) -> Program {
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
            places: vec![place(Type::I32), place(r(mutable)), place(r(mutable))],
            scopes: vec![Scope {
                parent: None,
                span: S,
            }],
            entry: BlockId(0),
            span: S,
            blocks: vec![block(
                vec![
                    constant(0),
                    store(0, 0),
                    borrow(1, 0, mutable),
                    store(1, 1),
                    read(2, 1),
                ],
                TerminatorKind::Return(Some(ValueId(2))),
            )],
        }],
    }
}
fn rejects(p: &Program, reason: &str) {
    let error = validate(p).unwrap_err();
    assert!(error.0.contains(reason), "{error}; expected {reason}");
    assert!(ValidatedProgram::new(p.clone()).is_err());
}

// Embed a hand-built fixture's nominal root in one more aggregate. Preserve
// whole capabilities and prepend the containment edge only to relative paths
// whose base is that root. No parser, checker, or lowering is involved.
fn nested_fixture(mut p: Program) -> Program {
    use cernic::aggregate::ProjectionPath as Path;
    let child = p.structs.len();
    let mut payload = p.structs[0].clone();
    payload.name = format!("Payload{child}");
    assert!(payload.destructor.is_none());
    p.structs.push(payload);
    p.structs[0].fields = vec![("nested".into(), Type::Struct(child))];
    let extend = |path: &mut Path| {
        if !path.is_empty() {
            *path = Path::single(0).append(*path).unwrap();
        }
    };
    for f in &mut p.functions {
        if let Some(contract) = &mut f.borrowed_return
            && f.parameters[parameter_origin(contract.origin)].referent() == Some(Type::Struct(0))
        {
            extend(&mut contract.field);
        }
        let mut next = f
            .blocks
            .iter()
            .flat_map(|b| &b.instructions)
            .filter_map(|i| i.result.map(|v| v.id.0))
            .max()
            .unwrap_or(0)
            + 1;
        for b in &mut f.blocks {
            let mut instructions = Vec::new();
            for mut i in std::mem::take(&mut b.instructions) {
                let target = match &mut i.kind {
                    InstructionKind::Borrow { place, field, .. }
                    | InstructionKind::ProtectField { place, field } => Some((*place, field)),
                    InstructionKind::Field { owner, field }
                    | InstructionKind::WriteField { owner, field, .. } => Some((*owner, field)),
                    InstructionKind::Reborrow { parent, field, .. } => Some((*parent, field)),
                    InstructionKind::ReadRef { reference, field }
                    | InstructionKind::WriteRef {
                        reference, field, ..
                    }
                    | InstructionKind::ProtectRefField { reference, field } => {
                        Some((*reference, field))
                    }
                    _ => None,
                };
                if let Some((place, path)) = target {
                    let ty = f.places[place.0].ty;
                    if ty.referent().unwrap_or(ty) == Type::Struct(0) {
                        extend(path);
                    }
                }
                if let InstructionKind::Construct { nominal: 0, fields } = &mut i.kind {
                    let mut inner = value(
                        next,
                        Type::Struct(child),
                        InstructionKind::Construct {
                            nominal: child,
                            fields: std::mem::take(fields),
                        },
                    );
                    inner.scope = i.scope;
                    instructions.push(inner);
                    *fields = vec![ValueId(next)];
                    next += 1;
                }
                instructions.push(i);
            }
            b.instructions = instructions;
        }
    }
    p
}
// Reinterpret a homogeneous nominal fixture root as a structural array. This
// preserves independent IR control flow while replacing each root Field step
// with an Index step; embedding first also exercises mixed paths.
fn array_fixture(mut p: Program) -> Program {
    use cernic::aggregate::{ProjectionPath as Path, ProjectionStep};
    let fields = &p.structs[0].fields;
    let element = fields[0].1;
    assert!(fields.iter().all(|(_, t)| *t == element));
    let array = p.arrays.len();
    p.arrays.push(cernic::semantic::ArrayType {
        element,
        length: fields.len(),
    });
    let convert = |ty: Type| match ty {
        Type::Struct(0) => Type::Array(array),
        Type::Reference {
            mutable,
            to: cernic::semantic::Referent::Struct(0),
        } => Type::Array(array).reference(mutable).unwrap(),
        _ => ty,
    };
    let path = |p: &mut Path| {
        let mut new = Path::EMPTY;
        for (i, step) in p.as_slice().iter().enumerate() {
            let step = if i == 0 {
                let ProjectionStep::Field(n) = step else {
                    panic!("nominal fixture");
                };
                ProjectionStep::Index(*n)
            } else {
                *step
            };
            new = new.append(Path::step(step)).unwrap();
        }
        *p = new;
    };
    for f in &mut p.functions {
        if let Some(c) = &mut f.borrowed_return
            && f.parameters[parameter_origin(c.origin)].referent() == Some(Type::Struct(0))
        {
            path(&mut c.field);
        }
        for b in &mut f.blocks {
            for i in &mut b.instructions {
                let target = match &mut i.kind {
                    InstructionKind::Borrow { place, field, .. }
                    | InstructionKind::ProtectField { place, field } => Some((*place, field)),
                    InstructionKind::Field { owner, field }
                    | InstructionKind::WriteField { owner, field, .. } => Some((*owner, field)),
                    InstructionKind::Reborrow { parent, field, .. } => Some((*parent, field)),
                    InstructionKind::ReadRef { reference, field }
                    | InstructionKind::WriteRef {
                        reference, field, ..
                    }
                    | InstructionKind::ProtectRefField { reference, field } => {
                        Some((*reference, field))
                    }
                    _ => None,
                };
                if let Some((place, p)) = target {
                    let ty = f.places[place.0].ty;
                    if ty.referent().unwrap_or(ty) == Type::Struct(0) {
                        path(p);
                    }
                }
                if let InstructionKind::Construct { nominal: 0, fields } = &mut i.kind {
                    i.kind = InstructionKind::Array {
                        array,
                        elements: std::mem::take(fields),
                    };
                }
                if let Some(v) = &mut i.result {
                    v.ty = convert(v.ty);
                }
            }
        }
        for ty in &mut f.parameters {
            *ty = convert(*ty);
        }
        f.result = convert(f.result);
        for p in &mut f.places {
            p.ty = convert(p.ty);
        }
    }
    p
}
fn deep_accepts(p: &Program) {
    validate(p).unwrap();
    validate(&array_fixture(p.clone())).unwrap();
    validate(&array_fixture(nested_fixture(p.clone()))).unwrap();
    let nested = nested_fixture(p.clone());
    validate(&nested).unwrap();
    validate(&nested_fixture(nested)).unwrap();
}
fn deep_rejects(p: &Program, reason: &str) {
    rejects(p, reason);
    let indexed_reason = if reason == "field" {
        "out of bounds"
    } else {
        reason
    };
    rejects(&array_fixture(p.clone()), indexed_reason);
    rejects(&array_fixture(nested_fixture(p.clone())), reason);
    let nested = nested_fixture(p.clone());
    rejects(&nested, reason);
    rejects(&nested_fixture(nested), reason);
}

#[test]
fn fabricated_origins_capabilities_and_reference_transfers() {
    for mutable in [false, true] {
        validate(&base(mutable)).unwrap();
    }
    let mut p = base(false);
    p.functions[0].blocks[0].instructions[2] =
        value(1, r(false), InstructionKind::Const(Constant::Integer(0)));
    rejects(&p, "constant is not representable");
    let mut p = base(false);
    p.functions[0].blocks[0].instructions.remove(1);
    rejects(&p, "uninitialized");
    let mut p = base(false);
    p.functions[0].places[0].kind = PlaceKind::Local;
    rejects(&p, "inactive");
    for kind in [
        InstructionKind::Destroy(PlaceId(0)),
        InstructionKind::Move(PlaceId(0)),
    ] {
        let mut p = base(false);
        let i = if matches!(kind, InstructionKind::Move(_)) {
            value(3, Type::I32, kind)
        } else {
            op(kind)
        };
        p.functions[0].blocks[0].instructions.insert(2, i);
        rejects(&p, "destroyed");
    }
    let mut p = base(true);
    p.functions[0].places[0].mutable = false;
    rejects(&p, "mutable owner");
    let mut p = base(true);
    p.functions[0].blocks[0]
        .instructions
        .insert(4, value(3, r(true), InstructionKind::Load(PlaceId(1))));
    rejects(&p, "cannot copy");
    let mut p = base(true);
    p.functions[0].blocks[0].instructions.insert(4, store(2, 1));
    rejects(&p, "consumed");
    let mut p = base(false);
    p.functions[0].blocks[0].instructions.insert(
        4,
        op(InstructionKind::WriteRef {
            reference: PlaceId(1),
            field: cernic::aggregate::ProjectionPath::EMPTY,
            value: ValueId(0),
        }),
    );
    rejects(&p, "shared reference");
    let mut p = base(false);
    p.functions[0].blocks[0].instructions.splice(
        4..4,
        [
            value(
                3,
                r(true),
                InstructionKind::Reborrow {
                    field: cernic::aggregate::ProjectionPath::EMPTY,
                    parent: PlaceId(1),
                    mutable: true,
                },
            ),
            store(2, 3),
        ],
    );
    p.functions[0].places[2].ty = r(true);
    rejects(&p, "derive exclusive");
    let mut p = base(false);
    p.functions[0].result = r(false);
    rejects(&p, "borrowed return");
}

#[test]
fn reference_origins_survive_internal_places_and_ancestor_delegation() {
    for operation in [
        op(InstructionKind::Destroy(PlaceId(0))),
        store(0, 0),
        value(4, Type::I32, InstructionKind::Move(PlaceId(0))),
    ] {
        let mut p = base(false);
        p.functions[0].blocks[0].instructions.splice(
            4..4,
            [
                value(3, r(false), InstructionKind::Load(PlaceId(1))),
                store(2, 3),
                operation,
            ],
        );
        p.functions[0].blocks[0]
            .instructions
            .last_mut()
            .unwrap()
            .kind = InstructionKind::ReadRef {
            reference: PlaceId(2),
            field: cernic::aggregate::ProjectionPath::EMPTY,
        };
        rejects(&p, "conflicting access");
    }
    let mut p = base(false);
    p.functions[0].places[2].ty = r(true);
    p.functions[0].blocks[0]
        .instructions
        .splice(4..4, [borrow(3, 0, true), store(2, 3)]);
    rejects(&p, "conflicting access");
    for access in [
        value(4, Type::I32, InstructionKind::Load(PlaceId(0))),
        read(4, 1),
    ] {
        let mut p = base(true);
        p.functions[0].blocks[0].instructions.splice(
            4..4,
            [
                value(
                    3,
                    r(true),
                    InstructionKind::Reborrow {
                        field: cernic::aggregate::ProjectionPath::EMPTY,
                        parent: PlaceId(1),
                        mutable: true,
                    },
                ),
                store(2, 3),
                access,
            ],
        );
        p.functions[0].blocks[0]
            .instructions
            .last_mut()
            .unwrap()
            .kind = InstructionKind::ReadRef {
            reference: PlaceId(2),
            field: cernic::aggregate::ProjectionPath::EMPTY,
        };
        rejects(&p, "conflicting access");
    }
    // Even a shared descendant retains the independent exclusive ancestor.
    let mut p = base(true);
    p.functions[0].places[2].ty = r(false);
    p.functions[0].blocks[0].instructions.splice(
        4..4,
        [
            value(
                3,
                r(false),
                InstructionKind::Reborrow {
                    field: cernic::aggregate::ProjectionPath::EMPTY,
                    parent: PlaceId(1),
                    mutable: false,
                },
            ),
            store(2, 3),
            value(4, Type::I32, InstructionKind::Load(PlaceId(0))),
        ],
    );
    p.functions[0].blocks[0]
        .instructions
        .last_mut()
        .unwrap()
        .kind = InstructionKind::ReadRef {
        reference: PlaceId(2),
        field: cernic::aggregate::ProjectionPath::EMPTY,
    };
    rejects(&p, "conflicting access");
}

#[test]
fn borrowed_write_protection_is_definite_balanced_and_distinct() {
    let mut valid = base(true);
    valid.functions[0].blocks[0].instructions.splice(
        4..4,
        [
            op(InstructionKind::ProtectRef(PlaceId(1))),
            op(InstructionKind::WriteRef {
                reference: PlaceId(1),
                field: cernic::aggregate::ProjectionPath::EMPTY,
                value: ValueId(0),
            }),
        ],
    );
    validate(&valid).unwrap();
    let mut p = valid.clone();
    p.functions[0].blocks[0].instructions.remove(4);
    rejects(&p, "definite destination protection");
    let mut p = valid.clone();
    p.functions[0].blocks[0]
        .instructions
        .insert(4, op(InstructionKind::ProtectRef(PlaceId(1))));
    rejects(&p, "protected destination");
    let mut p = valid.clone();
    p.functions[0].blocks[0].instructions.remove(5);
    rejects(&p, "outstanding destination protection");
    let mut p = valid.clone();
    p.functions[0].blocks[0].instructions[5] = op(InstructionKind::Destroy(PlaceId(1)));
    rejects(&p, "protected assignment destination");
    let mut p = valid.clone();
    p.functions[0].blocks[0]
        .instructions
        .insert(5, borrow(4, 0, true));
    p.functions[0].blocks[0].instructions[6] = store(1, 4);
    rejects(&p, "protected reference descriptor");
    let mut p = valid.clone();
    p.functions[0].places[1].kind = PlaceKind::Local;
    p.functions[0].blocks[0]
        .instructions
        .insert(0, op(InstructionKind::Declare(PlaceId(1))));
    p.functions[0].blocks[0].instructions[5] = op(InstructionKind::Protect(PlaceId(1)));
    rejects(
        &p,
        "borrowed write requires definite destination protection",
    );
    // Protection established on just one predecessor cannot authorize a write.
    let mut p = base(true);
    p.functions[0].blocks[0].instructions.pop();
    p.functions[0].blocks[0].instructions.push(value(
        2,
        Type::Bool,
        InstructionKind::Const(Constant::Boolean(true)),
    ));
    p.functions[0].blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Branch {
        condition: ValueId(2),
        then_block: BlockId(1),
        else_block: BlockId(2),
    };
    p.functions[0].blocks.extend([
        block(
            vec![op(InstructionKind::ProtectRef(PlaceId(1)))],
            TerminatorKind::Jump(BlockId(3)),
        ),
        block(vec![], TerminatorKind::Jump(BlockId(3))),
        block(
            vec![
                constant(3),
                op(InstructionKind::WriteRef {
                    reference: PlaceId(1),
                    field: cernic::aggregate::ProjectionPath::EMPTY,
                    value: ValueId(3),
                }),
            ],
            TerminatorKind::Return(Some(ValueId(3))),
        ),
    ]);
    rejects(&p, "definite destination protection");
}

#[test]
fn cyclic_origins_scope_instances_and_entry_reference_parameters() {
    let mut p = base(false);
    p.functions[0].blocks[0].instructions.pop();
    p.functions[0].blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Jump(BlockId(1));
    p.functions[0]
        .blocks
        .push(block(vec![read(2, 1)], TerminatorKind::Jump(BlockId(1))));
    validate(&p).unwrap(); // Ordinary cyclic IR is valid.
    p.functions[0].blocks[1]
        .instructions
        .extend([constant(3), store(0, 3)]);
    rejects(&p, "conflicting access"); // Future iteration needs the old origin.

    let mut p = base(false);
    p.functions[0].scopes.push(Scope {
        parent: Some(0),
        span: S,
    });
    p.functions[0].places[0].scope = 1;
    let mut enter = op(InstructionKind::EnterScope(1));
    enter.scope = 1;
    let mut exit = op(InstructionKind::ExitScope(1));
    exit.scope = 1;
    let mut instructions = vec![enter];
    instructions.extend(
        p.functions[0].blocks[0].instructions[..4]
            .iter()
            .cloned()
            .map(|mut i| {
                i.scope = 1;
                i
            }),
    );
    instructions.extend([exit, read(2, 1)]);
    p.functions[0].blocks[0] = block(instructions, TerminatorKind::Jump(BlockId(1)));
    p.functions[0]
        .blocks
        .push(block(vec![], TerminatorKind::Jump(BlockId(0))));
    // First test scope invalidation without allowing entry reentry to mask it.
    p.functions[0].blocks[1].terminator.as_mut().unwrap().kind = TerminatorKind::Return(None);
    p.functions[0].result = Type::Unit;
    rejects(&p, "conflicting access");
    // The same static borrow executes repeatedly in an ordinary loop body.
    let body = p.functions[0].blocks.remove(0);
    p.functions[0].blocks = vec![block(vec![], TerminatorKind::Jump(BlockId(1))), body];
    p.functions[0].blocks[1].terminator.as_mut().unwrap().kind = TerminatorKind::Jump(BlockId(1));
    rejects(&p, "conflicting access");

    for other_block in [false, true] {
        let mut p = base(true);
        let f = &mut p.functions[0];
        f.parameters = vec![r(true)];
        f.places[1].kind = PlaceKind::Parameter(0);
        f.places[1].mutable = false;
        f.blocks[0].instructions = vec![
            value(0, r(true), InstructionKind::Parameter(0)),
            store(1, 0),
        ];
        f.blocks[0].terminator.as_mut().unwrap().kind =
            TerminatorKind::Jump(BlockId(usize::from(other_block)));
        if other_block {
            f.blocks
                .push(block(vec![], TerminatorKind::Jump(BlockId(0))));
        }
        rejects(&p, "entry block");
    }
}

#[test]
fn borrowed_call_argument_types_are_validated_independently() {
    let mut p = base(false);
    let mut callee = p.functions[0].clone();
    callee.name = "callee".into();
    callee.parameters = vec![r(true)];
    callee.places[1].ty = r(true);
    callee.places[1].kind = PlaceKind::Parameter(0);
    callee.places[1].mutable = false;
    callee.blocks[0].instructions = vec![
        value(0, r(true), InstructionKind::Parameter(0)),
        store(1, 0),
        read(2, 1),
    ];
    p.functions.push(callee);
    p.functions[0].blocks[0].instructions.push(value(
        3,
        Type::I32,
        InstructionKind::Call {
            function: FunctionId(1),
            arguments: vec![ValueId(1)],
        },
    ));
    rejects(&p, "call argument type mismatch");
}

#[test]
fn elaborated_cleanup_cannot_invalidate_a_live_borrow() {
    let mut p = base(false);
    p.structs.push(cernic::semantic::StructType {
        variants: None,
        copy: false,
        name: "R".into(),
        fields: vec![("id".into(), Type::I32)],
        destructor: Some(1),
    });
    let f = &mut p.functions[0];
    f.result = Type::Unit;
    f.scopes.push(Scope {
        parent: Some(0),
        span: S,
    });
    f.places[0].ty = Type::Struct(0);
    f.places[0].scope = 1;
    f.places[1].ty = Type::Struct(0).reference(false).unwrap();
    let mut instructions = vec![
        op(InstructionKind::EnterScope(1)),
        constant(0),
        value(
            1,
            Type::Struct(0),
            InstructionKind::Construct {
                nominal: 0,
                fields: vec![ValueId(0)],
            },
        ),
        op(InstructionKind::Initialize {
            place: PlaceId(0),
            value: ValueId(1),
        }),
        value(
            2,
            f.places[1].ty,
            InstructionKind::Borrow {
                field: cernic::aggregate::ProjectionPath::EMPTY,
                place: PlaceId(0),
                mutable: false,
            },
        ),
        store(1, 2),
        op(InstructionKind::Cleanup(PlaceId(0))),
        op(InstructionKind::ExitScope(1)),
    ];
    for i in &mut instructions {
        i.scope = 1;
    }
    instructions.push(value(
        3,
        Type::I32,
        InstructionKind::ReadRef {
            reference: PlaceId(1),
            field: cernic::aggregate::ProjectionPath::single(0),
        },
    ));
    f.blocks = vec![block(instructions, TerminatorKind::Return(None))];
    let mut receiver = place(Type::Struct(0));
    receiver.kind = PlaceKind::Receiver;
    receiver.mutable = false;
    p.functions.push(Function {
        accesses: Vec::new(),
        borrowed_return: None,
        name: "drop_R".into(),
        parameters: vec![Type::Struct(0)],
        result: Type::Unit,
        places: vec![receiver],
        scopes: vec![Scope {
            parent: None,
            span: S,
        }],
        entry: BlockId(0),
        span: S,
        blocks: vec![block(
            vec![op(InstructionKind::Receiver(PlaceId(0)))],
            TerminatorKind::Return(None),
        )],
    });
    rejects(&p, "conflicting access");
    // Move the last read before cleanup: the same independently built IR is valid.
    let mut outgoing = p.clone();
    let f = &mut outgoing.functions[0];
    f.result = f.places[1].ty;
    f.parameters.push(f.result);
    let mut parameter = place(f.result);
    parameter.kind = PlaceKind::Parameter(0);
    parameter.mutable = false;
    f.places.push(parameter);
    f.borrowed_return = Some(cernic::semantic::BorrowedReturnContract {
        field: cernic::aggregate::ProjectionPath::EMPTY,
        origin: ReturnOrigin::Parameter(0),
    });
    f.blocks[0].instructions.pop();
    f.blocks[0]
        .instructions
        .insert(0, value(10, f.result, InstructionKind::Parameter(0)));
    f.blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Return(Some(ValueId(2)));
    rejects(&outgoing, "conflicting access"); // Actual cleanup vs live return operand.
    outgoing.functions[0].blocks[0]
        .terminator
        .as_mut()
        .unwrap()
        .kind = TerminatorKind::Return(Some(ValueId(10)));
    validate(&outgoing).unwrap();
    let read = p.functions[0].blocks[0].instructions.pop().unwrap();
    let mut read = read;
    read.scope = 1;
    p.functions[0].blocks[0].instructions.insert(6, read);
    validate(&p).unwrap();
}

// The same static child has two possible exclusive parents (same or distinct
// origins). A possible parent must not restore access to a live descendant.
fn joined_reborrow(distinct: bool, conflicting: bool) -> Program {
    let mut p = base(true);
    let f = &mut p.functions[0];
    f.places = vec![
        place(Type::I32),
        place(Type::I32),
        place(r(true)),
        place(r(true)),
        place(r(true)),
        place(r(false)),
    ];
    f.blocks = vec![
        block(
            vec![
                constant(0),
                store(0, 0),
                store(1, 0),
                borrow(1, 0, true),
                store(2, 1),
                value(
                    2,
                    Type::Bool,
                    InstructionKind::Const(Constant::Boolean(true)),
                ),
            ],
            TerminatorKind::Branch {
                condition: ValueId(2),
                then_block: BlockId(1),
                else_block: BlockId(2),
            },
        ),
        block(
            vec![
                value(
                    3,
                    r(true),
                    InstructionKind::Reborrow {
                        field: cernic::aggregate::ProjectionPath::EMPTY,
                        parent: PlaceId(2),
                        mutable: true,
                    },
                ),
                store(3, 3),
            ],
            TerminatorKind::Jump(BlockId(3)),
        ),
        block(
            vec![
                if distinct {
                    borrow(4, 1, true)
                } else {
                    value(
                        4,
                        r(true),
                        InstructionKind::Reborrow {
                            field: cernic::aggregate::ProjectionPath::EMPTY,
                            parent: PlaceId(2),
                            mutable: true,
                        },
                    )
                },
                store(3, 4),
            ],
            TerminatorKind::Jump(BlockId(3)),
        ),
        block(
            vec![
                value(
                    5,
                    r(true),
                    InstructionKind::Reborrow {
                        field: cernic::aggregate::ProjectionPath::EMPTY,
                        parent: PlaceId(3),
                        mutable: true,
                    },
                ),
                store(4, 5),
                value(
                    6,
                    r(false),
                    InstructionKind::Reborrow {
                        field: cernic::aggregate::ProjectionPath::EMPTY,
                        parent: PlaceId(4),
                        mutable: false,
                    },
                ),
                store(5, 6),
            ],
            TerminatorKind::Return(Some(ValueId(8))),
        ),
    ];
    let tail = &mut f.blocks[3].instructions;
    if conflicting {
        tail.extend([read(7, 3), read(8, 5)]);
    } else {
        tail.extend([read(7, 5), read(8, 3)]);
    }
    p
}

#[test]
fn possible_parent_joins_do_not_release_live_nested_children() {
    for distinct in [false, true] {
        rejects(&joined_reborrow(distinct, true), "conflicting access");
        validate(&joined_reborrow(distinct, false)).unwrap();
    }
}

// Root-scope internal places deliberately avoid lexical scope-exit rejection.
// This graph has NO cyclic parent relationship: the repeated instruction is
// either a root Borrow or a Reborrow of a stable parameter-like root capability.
fn repeated_loan(reborrow: bool, mutable: bool, overlap: bool) -> Program {
    let mut p = base(mutable);
    let f = &mut p.functions[0];
    f.places = vec![
        place(Type::I32),
        place(Type::I32),
        place(r(mutable)),
        place(r(mutable)),
        place(r(mutable)),
    ];
    let mut entry = vec![
        constant(0),
        store(0, 0),
        store(1, 0),
        borrow(1, 1, mutable),
        store(3, 1),
    ];
    if reborrow {
        entry.extend([borrow(2, 0, mutable), store(2, 2)]);
    }
    let creation = if reborrow {
        value(
            4,
            r(mutable),
            InstructionKind::Reborrow {
                field: cernic::aggregate::ProjectionPath::EMPTY,
                parent: PlaceId(2),
                mutable,
            },
        )
    } else {
        borrow(4, 0, mutable)
    };
    let transfer = if mutable {
        InstructionKind::Move(PlaceId(4))
    } else {
        InstructionKind::Load(PlaceId(4))
    };
    f.blocks = vec![block(entry, TerminatorKind::Jump(BlockId(1)))];
    if overlap {
        f.blocks.extend([
            block(
                vec![
                    creation,
                    store(4, 4),
                    value(
                        5,
                        Type::Bool,
                        InstructionKind::Const(Constant::Boolean(true)),
                    ),
                ],
                TerminatorKind::Branch {
                    condition: ValueId(5),
                    then_block: BlockId(2),
                    else_block: BlockId(3),
                },
            ),
            block(
                vec![value(6, r(mutable), transfer), store(3, 6)],
                TerminatorKind::Jump(BlockId(1)),
            ),
            block(
                vec![read(7, 4), read(8, 3)],
                TerminatorKind::Return(Some(ValueId(8))),
            ),
        ]);
    } else {
        f.blocks.push(block(
            vec![
                read(3, 3),
                creation,
                store(4, 4),
                value(6, r(mutable), transfer),
                store(3, 6),
            ],
            TerminatorKind::Jump(BlockId(1)),
        ));
    }
    p
}

#[test]
fn repeated_static_instructions_do_not_equal_dynamic_exclusive_capabilities() {
    for reborrow in [false, true] {
        rejects(&repeated_loan(reborrow, true, true), "conflicting access");
        validate(&repeated_loan(reborrow, true, false)).unwrap();
        // Overlapping dynamic executions are legal for shared-only capabilities.
        validate(&repeated_loan(reborrow, false, true)).unwrap();
    }
}

#[test]
fn potential_access_identity_union_cannot_hide_parent_transfer() {
    // On the left q would hold root A while its child B remains live in c;
    // on the right q holds B and c is reinitialized to independent C. Thus
    // neither uninitialized nor moved-from state masks the attempted exemption
    // of B from accesses through q's possible {A,B} identities at the join.
    let mut p = base(true);
    let f = &mut p.functions[0];
    f.places = vec![
        place(Type::I32),
        place(r(true)),
        place(r(true)),
        place(r(true)),
        place(Type::I32),
    ];
    f.blocks[0].instructions.pop();
    f.blocks[0].instructions.extend([
        store(4, 0),
        value(
            3,
            r(true),
            InstructionKind::Reborrow {
                field: cernic::aggregate::ProjectionPath::EMPTY,
                parent: PlaceId(1),
                mutable: true,
            },
        ),
        store(2, 3),
        value(
            4,
            Type::Bool,
            InstructionKind::Const(Constant::Boolean(true)),
        ),
    ]);
    f.blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Branch {
        condition: ValueId(4),
        then_block: BlockId(1),
        else_block: BlockId(2),
    };
    f.blocks.extend([
        block(
            vec![
                value(5, r(true), InstructionKind::Move(PlaceId(1))),
                store(3, 5),
            ],
            TerminatorKind::Jump(BlockId(3)),
        ),
        block(
            vec![
                value(6, r(true), InstructionKind::Move(PlaceId(2))),
                store(3, 6),
                borrow(7, 4, true),
                store(2, 7),
            ],
            TerminatorKind::Jump(BlockId(3)),
        ),
        block(
            vec![read(8, 3), read(9, 2)],
            TerminatorKind::Return(Some(ValueId(9))),
        ),
    ]);
    rejects(&p, "parent reference");
    // The same possible {parent, child} identity union for projected roots
    // reaches descriptor authorization, with both joined descriptors initialized.
    let mut projected = p.clone();
    projected.structs.push(point_type());
    let f = &mut projected.functions[0];
    f.places[0].ty = Type::Struct(0);
    f.places[4].ty = Type::Struct(0);
    for b in &mut f.blocks {
        for i in &mut b.instructions {
            match &mut i.kind {
                InstructionKind::Store { place, value } if place.0 == 0 || place.0 == 4 => {
                    *value = ValueId(20)
                }
                InstructionKind::Borrow { place, field, .. } => {
                    *field = cernic::aggregate::ProjectionPath::single(usize::from(place.0 == 4))
                }
                _ => {}
            }
        }
    }
    f.blocks[0].instructions.insert(
        1,
        value(
            20,
            Type::Struct(0),
            InstructionKind::Construct {
                nominal: 0,
                fields: vec![ValueId(0), ValueId(0)],
            },
        ),
    );
    // Non-Copy aggregate needs an independent construction for the second owner.
    f.blocks[0].instructions.insert(
        5,
        value(
            21,
            Type::Struct(0),
            InstructionKind::Construct {
                nominal: 0,
                fields: vec![ValueId(0), ValueId(0)],
            },
        ),
    );
    f.blocks[0].instructions[6] = store(4, 21);
    deep_rejects(&projected, "parent reference");
    projected.functions[0].blocks[3].instructions[1] = constant(9);
    deep_accepts(&projected);
    p.functions.push(returned_function(true, false));
    for (bid, input, result) in [(1, 5, 15), (2, 6, 16)] {
        let instructions = &mut p.functions[0].blocks[bid].instructions;
        instructions.insert(1, call(result, r(true), input));
        instructions[2] = store(3, result);
    }
    rejects(&p, "parent reference"); // Returning either possible identity cannot authorize the transfer.
}

fn returned_function(mutable: bool, attenuate: bool) -> Function {
    let mut parameter = place(r(mutable));
    parameter.kind = PlaceKind::Parameter(0);
    parameter.mutable = false;
    let result = r(mutable && !attenuate);
    Function {
        accesses: Vec::new(),
        name: "returned".into(),
        parameters: vec![r(mutable)],
        result,
        borrowed_return: Some(cernic::semantic::BorrowedReturnContract {
            field: cernic::aggregate::ProjectionPath::EMPTY,
            origin: ReturnOrigin::Parameter(0),
        }),
        places: vec![parameter],
        scopes: vec![Scope {
            parent: None,
            span: S,
        }],
        entry: BlockId(0),
        span: S,
        blocks: vec![block(
            vec![
                value(0, r(mutable), InstructionKind::Parameter(0)),
                store(0, 0),
                value(
                    1,
                    result,
                    if attenuate {
                        InstructionKind::Reborrow {
                            field: cernic::aggregate::ProjectionPath::EMPTY,
                            parent: PlaceId(0),
                            mutable: false,
                        }
                    } else if mutable {
                        InstructionKind::Move(PlaceId(0))
                    } else {
                        InstructionKind::Load(PlaceId(0))
                    },
                ),
            ],
            TerminatorKind::Return(Some(ValueId(1))),
        )],
    }
}
fn returning_program(mutable: bool) -> Program {
    Program {
        statics: vec![],
        arrays: vec![],
        functions: vec![returned_function(mutable, false)],
        structs: vec![],
    }
}
fn call(v: usize, ty: Type, argument: usize) -> Instruction {
    value(
        v,
        ty,
        InstructionKind::Call {
            function: FunctionId(1),
            arguments: vec![ValueId(argument)],
        },
    )
}

#[test]
fn raw_return_contracts_and_actual_origins_are_independent() {
    for mutable in [false, true] {
        let p = returning_program(mutable);
        validate(&p).unwrap();
        let mut bad = p.clone();
        bad.functions[0].borrowed_return = None;
        rejects(&bad, "borrowed return requires");
        let mut bad = p.clone();
        bad.functions[0].borrowed_return.as_mut().unwrap().origin = ReturnOrigin::Parameter(1);
        rejects(&bad, "parameter index");
        let mut bad = p.clone();
        bad.functions[0].parameters[0] = Type::I32;
        rejects(&bad, "reference parameter");
        let mut bad = p.clone();
        bad.functions[0].result = Type::I32;
        rejects(&bad, "reference result");
        let mut bad = p.clone();
        bad.functions[0].result = Type::I64.reference(mutable).unwrap();
        rejects(&bad, "referent must match");
        let mut bad = p.clone();
        bad.functions[0].blocks[0].instructions[2] = constant(1);
        rejects(&bad, "return type mismatch");
        let mut bad = p.clone();
        bad.functions[0].blocks[0]
            .instructions
            .insert(2, op(InstructionKind::Destroy(PlaceId(0))));
        rejects(&bad, "destroyed");
        let mut bad = p.clone();
        bad.functions[0].blocks[0].instructions[2].kind =
            InstructionKind::Const(Constant::Integer(0));
        rejects(&bad, "constant is not representable");
    }
    let mut p = returning_program(false);
    p.functions[0].result = r(true);
    rejects(&p, "exclusive access");

    for local in [false, true] {
        let mut p = returning_program(false);
        let f = &mut p.functions[0];
        if local {
            f.places.push(place(Type::I32));
            f.blocks[0]
                .instructions
                .extend([constant(2), store(1, 2), borrow(3, 1, false)]);
        } else {
            f.parameters.push(r(false));
            let mut parameter = place(r(false));
            parameter.kind = PlaceKind::Parameter(1);
            parameter.mutable = false;
            f.places.push(parameter);
            f.blocks[0]
                .instructions
                .insert(0, value(3, r(false), InstructionKind::Parameter(1)));
        }
        f.blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Return(Some(ValueId(3)));
        rejects(&p, "declared origin");
        if local {
            // Return operand liveness must reach the invalidation, even though
            // its only remaining use is the terminator, not an instruction.
            p.functions[0].blocks[0]
                .instructions
                .push(op(InstructionKind::Destroy(PlaceId(1))));
            rejects(&p, "conflicting access");
        }
    }
}

#[test]
fn raw_return_join_preserves_all_origins_through_internal_places() {
    for wrong in [false, true] {
        let mut p = returning_program(false);
        let f = &mut p.functions[0];
        f.parameters.push(r(false));
        f.places.extend([place(r(false)), place(r(false))]);
        f.places[1].kind = PlaceKind::Parameter(1);
        f.places[1].mutable = false;
        f.blocks[0].instructions = vec![
            value(0, r(false), InstructionKind::Parameter(0)),
            store(0, 0),
            value(1, r(false), InstructionKind::Parameter(1)),
            store(1, 1),
            value(
                2,
                Type::Bool,
                InstructionKind::Const(Constant::Boolean(true)),
            ),
        ];
        f.blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Branch {
            condition: ValueId(2),
            then_block: BlockId(1),
            else_block: BlockId(2),
        };
        f.blocks.extend([
            block(
                vec![
                    value(3, r(false), InstructionKind::Load(PlaceId(0))),
                    store(2, 3),
                ],
                TerminatorKind::Jump(BlockId(3)),
            ),
            block(
                vec![
                    value(
                        4,
                        r(false),
                        InstructionKind::Load(PlaceId(usize::from(wrong))),
                    ),
                    store(2, 4),
                ],
                TerminatorKind::Jump(BlockId(3)),
            ),
            block(
                vec![value(5, r(false), InstructionKind::Load(PlaceId(2)))],
                TerminatorKind::Return(Some(ValueId(5))),
            ),
        ]);
        if wrong {
            rejects(&p, "declared origin");
        } else {
            validate(&p).unwrap();
        }
    }
}

fn nested_outgoing(mutable: bool) -> Program {
    let mut p = returning_program(true);
    let f = &mut p.functions[0];
    f.scopes.push(Scope {
        parent: Some(0),
        span: S,
    });
    f.places.push(place(r(true)));
    f.places[1].scope = 1;
    f.result = r(mutable);
    f.blocks[0].instructions.pop();
    let mut inner = vec![
        op(InstructionKind::EnterScope(1)),
        value(
            1,
            r(true),
            InstructionKind::Reborrow {
                field: cernic::aggregate::ProjectionPath::EMPTY,
                parent: PlaceId(0),
                mutable: true,
            },
        ),
        store(1, 1),
        value(
            2,
            r(mutable),
            InstructionKind::Reborrow {
                field: cernic::aggregate::ProjectionPath::EMPTY,
                parent: PlaceId(1),
                mutable,
            },
        ),
        op(InstructionKind::ExitScope(1)),
    ];
    for i in &mut inner {
        i.scope = 1;
    }
    f.blocks[0].instructions.extend(inner);
    f.blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Return(Some(ValueId(2)));
    p
}

#[test]
fn raw_outgoing_transfer_only_relaxes_descriptor_exit_for_return_operand() {
    let p = nested_outgoing(true);
    validate(&p).unwrap();
    // Destroying the parent is not an outgoing scope exit.
    let mut bad = p.clone();
    let mut destroy = op(InstructionKind::Destroy(PlaceId(1)));
    destroy.scope = 1;
    bad.functions[0].blocks[0].instructions.insert(6, destroy);
    rejects(&bad, "parent reference");
    // Keeping an additional descendant for a later instruction still rejects.
    let mut bad = p.clone();
    let f = &mut bad.functions[0];
    f.result = r(false);
    f.places.push(place(r(false)));
    f.blocks[0].instructions[5] = value(
        2,
        r(false),
        InstructionKind::Reborrow {
            field: cernic::aggregate::ProjectionPath::EMPTY,
            parent: PlaceId(1),
            mutable: false,
        },
    );
    f.blocks[0].instructions[5].scope = 1;
    let mut saved = store(2, 2);
    saved.scope = 1;
    f.blocks[0].instructions.insert(6, saved);
    f.blocks[0].instructions.push(read(3, 2));
    rejects(&bad, "parent reference");
}

#[test]
fn returned_calls_preserve_raw_uniqueness_and_ancestor_checks() {
    for mutable in [false, true] {
        let mut p = base(mutable);
        p.functions.push(returned_function(mutable, false));
        let f = &mut p.functions[0];
        f.blocks[0].instructions.insert(3, call(10, r(mutable), 1));
        f.blocks[0].instructions[4] = store(1, 10);
        validate(&p).unwrap();
        let mut bad = p.clone();
        bad.functions[0].blocks[0]
            .instructions
            .insert(5, op(InstructionKind::Destroy(PlaceId(0))));
        rejects(&bad, "conflicting access");
        if mutable {
            let mut bad = p.clone();
            bad.functions[0].blocks[0]
                .instructions
                .insert(5, store(2, 10));
            rejects(&bad, "consumed twice");
        }
    }
    for distinct in [false, true] {
        for conflict in [false, true] {
            let mut p = joined_reborrow(distinct, conflict);
            p.functions.push(returned_function(true, false));
            let instructions = &mut p.functions[0].blocks[3].instructions;
            instructions.insert(1, call(10, r(true), 5));
            instructions[2] = store(4, 10);
            if conflict {
                rejects(&p, "conflicting access");
            } else {
                validate(&p).unwrap();
            }
        }
    }
}

#[test]
fn repeated_call_sites_do_not_resurrect_exclusive_capabilities() {
    for reborrow in [false, true] {
        for mutable in [false, true] {
            for overlap in [false, true] {
                let mut p = repeated_loan(reborrow, mutable, overlap);
                p.functions.push(returned_function(mutable, false));
                let instructions = &mut p.functions[0].blocks[1].instructions;
                let index = instructions
                    .iter()
                    .position(|i| i.result.is_some_and(|v| v.id == ValueId(4)))
                    .unwrap();
                instructions.insert(index + 1, call(10, r(mutable), 4));
                instructions[index + 2] = store(4, 10);
                if mutable && overlap {
                    rejects(&p, "conflicting access");
                } else {
                    validate(&p).unwrap();
                }
            }
        }
    }
    // An attenuated result retains exclusive ancestry across calls at one site.
    for overlap in [false, true] {
        let mut p = repeated_loan(true, true, overlap);
        p.functions.push(returned_function(true, true));
        let f = &mut p.functions[0];
        f.places[3].ty = r(false);
        f.places[4].ty = r(false);
        f.blocks[0].instructions[3] = borrow(1, 1, false);
        let instructions = &mut f.blocks[1].instructions;
        let index = instructions
            .iter()
            .position(|i| i.result.is_some_and(|v| v.id == ValueId(4)))
            .unwrap();
        instructions.insert(index + 1, call(10, r(false), 4));
        instructions[index + 2] = store(4, 10);
        for b in &mut f.blocks {
            for i in &mut b.instructions {
                if i.result.is_some_and(|v| v.id == ValueId(6)) {
                    i.result.as_mut().unwrap().ty = r(false);
                    i.kind = InstructionKind::Load(PlaceId(4));
                }
            }
        }
        if overlap {
            rejects(&p, "conflicting access");
        } else {
            validate(&p).unwrap();
        }
    }
}

#[test]
fn outgoing_exit_keeps_later_operations_constrained() {
    for mutable in [false, true] {
        let p = nested_outgoing(mutable);
        validate(&p).unwrap();

        // Ordinary work on unrelated storage after the exempted exit is valid.
        let mut valid = p.clone();
        valid.functions[0].places.push(place(Type::I32));
        valid.functions[0].blocks[0].instructions.extend([
            constant(3),
            store(2, 3),
            value(4, Type::I32, InstructionKind::Load(PlaceId(2))),
        ]);
        validate(&valid).unwrap();

        // Lexical validity is independently enforced before loan analysis.
        for operations in [
            vec![read(3, 1)],
            vec![
                value(3, r(true), InstructionKind::Move(PlaceId(0))),
                store(1, 3),
            ],
        ] {
            let mut bad = p.clone();
            bad.functions[0].blocks[0].instructions.extend(operations);
            rejects(&bad, "place outside its lexical scope");
        }

        // Reentry is structurally legal, but cannot reset an outgoing parent.
        // No reborrow or uninitialized read can mask this loan-analysis check.
        let mut reentry = p.clone();
        for kind in [
            InstructionKind::EnterScope(1),
            InstructionKind::ExitScope(1),
        ] {
            let mut i = op(kind);
            i.scope = 1;
            reentry.functions[0].blocks[0].instructions.push(i);
        }
        rejects(&reentry, "parent reference");
        let mut reinitialize = reentry.clone();
        let mut restore = vec![
            value(3, r(true), InstructionKind::Move(PlaceId(0))),
            store(1, 3),
        ];
        for i in &mut restore {
            i.scope = 1;
        }
        reinitialize.functions[0].blocks[0]
            .instructions
            .splice(8..8, restore);
        rejects(&reinitialize, "parent reference");
        // Reentering an unrelated sibling scope does not reset the parent.
        reentry.functions[0].scopes.push(Scope {
            parent: Some(0),
            span: S,
        });
        let instructions = &mut reentry.functions[0].blocks[0].instructions;
        let count = instructions.len();
        instructions[count - 2].scope = 2;
        instructions[count - 2].kind = InstructionKind::EnterScope(2);
        instructions[count - 1].scope = 2;
        instructions[count - 1].kind = InstructionKind::ExitScope(2);
        validate(&reentry).unwrap();

        // The outgoing child still restricts access through its live ancestor.
        let mut access = p.clone();
        access.functions[0].blocks[0].instructions.push(read(3, 0));
        rejects(&access, "conflicting access"); // The intermediate ancestor is exclusive.
        if !mutable {
            // With shared-only descendants, a compatible ancestor read is valid.
            access.functions[0].places[1].ty = r(false);
            access.functions[0].blocks[0].instructions[3]
                .result
                .as_mut()
                .unwrap()
                .ty = r(false);
            access.functions[0].blocks[0].instructions[3].kind = InstructionKind::Reborrow {
                field: cernic::aggregate::ProjectionPath::EMPTY,
                parent: PlaceId(0),
                mutable: false,
            };
            validate(&access).unwrap();
        }
        let mut write = p.clone();
        write.functions[0].blocks[0].instructions.extend([
            constant(4),
            op(InstructionKind::ProtectRef(PlaceId(0))),
            op(InstructionKind::WriteRef {
                reference: PlaceId(0),
                field: cernic::aggregate::ProjectionPath::EMPTY,
                value: ValueId(4),
            }),
        ]);
        rejects(&write, "conflicting access");

        // The remaining root descriptor cannot move while its child is outgoing.
        let mut transfer = p.clone();
        transfer.functions[0].places.push(place(r(true)));
        transfer.functions[0].blocks[0].instructions.extend([
            value(3, r(true), InstructionKind::Move(PlaceId(0))),
            store(2, 3),
        ]);
        rejects(&transfer, "parent reference");
    }
}

#[test]
fn post_exit_reference_uses_preserve_outgoing_liveness_and_consumption() {
    let mut p = nested_outgoing(false);
    p.functions[0].places.push(place(r(false)));
    p.functions.push(returned_function(false, false));
    p.functions[1].name = "observe".into();
    // A shared outgoing value can be copied/passed after its parent scope ends;
    // the underlying incoming origin remains valid and independently checked.
    p.functions[0].blocks[0]
        .instructions
        .extend([call(3, r(false), 2), store(2, 3), read(4, 2)]);
    validate(&p).unwrap();
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions.extend([
        constant(5),
        op(InstructionKind::ProtectRef(PlaceId(0))),
        op(InstructionKind::WriteRef {
            reference: PlaceId(0),
            field: cernic::aggregate::ProjectionPath::EMPTY,
            value: ValueId(5),
        }),
    ]);
    rejects(&bad, "conflicting access"); // Return operand is still needed after the copy's final use.

    let mut p = nested_outgoing(true);
    p.functions[0].places.push(place(r(true)));
    p.functions[0].blocks[0].instructions.push(store(2, 2));
    rejects(&p, "consumed twice"); // An exclusive result cannot be used and returned twice.

    let mut p = nested_outgoing(false);
    p.functions[0].places.push(place(r(false)));
    let instructions = &mut p.functions[0].blocks[0].instructions;
    let mut other = value(
        3,
        r(false),
        InstructionKind::Reborrow {
            field: cernic::aggregate::ProjectionPath::EMPTY,
            parent: PlaceId(1),
            mutable: false,
        },
    );
    other.scope = 1;
    let mut save = store(2, 3);
    save.scope = 1;
    instructions.splice(6..6, [other, save]);
    instructions.push(read(4, 2));
    rejects(&p, "parent reference"); // A separate live descendant is not exempted.
    let mut last_use = p.functions[0].blocks[0].instructions.pop().unwrap();
    last_use.scope = 1;
    p.functions[0].blocks[0].instructions.insert(8, last_use);
    validate(&p).unwrap(); // Its final use before exit ends that restriction.
}

#[test]
fn raw_signature_contracts_cover_nominal_identity_and_extreme_indices() {
    for mutable in [false, true] {
        let mut p = returning_program(mutable);
        p.functions[0].borrowed_return.as_mut().unwrap().origin =
            ReturnOrigin::Parameter(usize::MAX);
        rejects(&p, "parameter index");
    }
    // Exact referent identity is checked from raw types, including unit and
    // nominal types; no source name resolution or parser contract is consulted.
    for referent in [
        Type::I32,
        Type::I64,
        Type::U32,
        Type::U64,
        Type::Bool,
        Type::Unit,
        Type::Struct(0),
    ] {
        for (input_mutable, result_mutable) in [(false, false), (true, true), (true, false)] {
            let mut p = Program {
                statics: vec![],
                arrays: vec![],
                functions: vec![returned_function(
                    input_mutable,
                    input_mutable != result_mutable,
                )],
                structs: vec![],
            };
            p.structs.push(cernic::semantic::StructType {
                variants: None,
                copy: false,
                name: "A".into(),
                fields: vec![("n".into(), Type::I32)],
                destructor: None,
            });
            p.structs.push(cernic::semantic::StructType {
                variants: None,
                copy: false,
                name: "B".into(),
                fields: vec![("n".into(), Type::I32)],
                destructor: None,
            });
            let f = &mut p.functions[0];
            f.parameters[0] = referent.reference(input_mutable).unwrap();
            f.places[0].ty = f.parameters[0];
            f.result = referent.reference(result_mutable).unwrap();
            f.blocks[0].instructions[0].result.as_mut().unwrap().ty = f.parameters[0];
            f.blocks[0].instructions[2].result.as_mut().unwrap().ty = f.result;
            validate(&p).unwrap();
            if referent == Type::Struct(0) {
                let mut wrong = p.clone();
                wrong.functions[0].result = Type::Struct(1).reference(result_mutable).unwrap();
                rejects(&wrong, "referent must match");
                // Equal but nonexistent nominal identities are rejected by the
                // independent type validator, after the contract helper.
                let f = &mut p.functions[0];
                f.parameters[0] = Type::Struct(usize::MAX).reference(input_mutable).unwrap();
                f.result = Type::Struct(usize::MAX).reference(result_mutable).unwrap();
                rejects(&p, "invalid nominal type");
            }
        }
    }
}

fn point_type() -> cernic::semantic::StructType {
    cernic::semantic::StructType {
        variants: None,
        copy: false,
        name: "Point".into(),
        fields: vec![("x".into(), Type::I32), ("y".into(), Type::I32)],
        destructor: None,
    }
}
fn sr(mutable: bool) -> Type {
    Type::Struct(0).reference(mutable).unwrap()
}
fn field_borrow(v: usize, p: usize, field: usize, mutable: bool) -> Instruction {
    value(
        v,
        r(mutable),
        InstructionKind::Borrow {
            place: PlaceId(p),
            field: cernic::aggregate::ProjectionPath::single(field),
            mutable,
        },
    )
}
fn point_init() -> Vec<Instruction> {
    vec![
        constant(0),
        value(
            10,
            Type::Struct(0),
            InstructionKind::Construct {
                nominal: 0,
                fields: vec![ValueId(0), ValueId(0)],
            },
        ),
        store(0, 10),
    ]
}
fn field_program() -> Program {
    let mut p = base(true);
    p.structs.push(point_type());
    p.functions[0].places[0].ty = Type::Struct(0);
    let mut instructions = point_init();
    instructions.extend([
        field_borrow(1, 0, 0, true),
        store(1, 1),
        field_borrow(2, 0, 1, true),
        store(2, 2),
        read(3, 1),
        read(4, 2),
    ]);
    p.functions[0].blocks = vec![block(
        instructions,
        TerminatorKind::Return(Some(ValueId(4))),
    )];
    p
}
#[test]
fn raw_field_types_overlap_and_whole_owner_invalidation() {
    let p = field_program();
    validate(&p).unwrap();
    for field in [2, usize::MAX] {
        let mut bad = p.clone();
        bad.functions[0].blocks[0].instructions[3] = field_borrow(1, 0, field, true);
        rejects(&bad, "field");
    }
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions[5] = field_borrow(2, 0, 0, true);
    rejects(&bad, "conflicting access");
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions[3]
        .result
        .as_mut()
        .unwrap()
        .ty = Type::I64.reference(true).unwrap();
    rejects(&bad, "type");
    let mut bad = base(true);
    bad.functions[0].blocks[0].instructions[2] = field_borrow(1, 0, 0, true);
    rejects(&bad, "struct");
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions.drain(1..3);
    rejects(&bad, "uninitialized");
    let mut bad = p.clone();
    bad.functions[0].places[0].mutable = false;
    rejects(&bad, "mutable owner");
    let mut bad = p.clone();
    bad.functions[0].blocks[0]
        .instructions
        .insert(5, store(2, 1));
    rejects(&bad, "consumed");
    for kind in [
        InstructionKind::Destroy(PlaceId(0)),
        InstructionKind::Move(PlaceId(0)),
    ] {
        let mut bad = p.clone();
        let i = if matches!(kind, InstructionKind::Move(_)) {
            value(11, Type::Struct(0), kind)
        } else {
            op(kind)
        };
        if i.result.is_some() {
            bad.functions[0].places.push(place(Type::Struct(0)));
            bad.functions[0].blocks[0]
                .instructions
                .insert(7, store(3, 11));
        }
        bad.functions[0].blocks[0].instructions.insert(7, i);
        rejects(&bad, "conflicting access");
    }
    // A field capability cannot manufacture a nominal whole or project again.
    for (ty, field) in [(sr(true), None), (r(true), Some(1))] {
        let mut bad = p.clone();
        bad.functions[0].blocks[0].instructions.insert(
            5,
            value(
                11,
                ty,
                InstructionKind::Reborrow {
                    parent: PlaceId(1),
                    field: field.map_or(
                        cernic::aggregate::ProjectionPath::EMPTY,
                        cernic::aggregate::ProjectionPath::single,
                    ),
                    mutable: true,
                },
            ),
        );
        rejects(&bad, if field.is_none() { "type" } else { "struct" });
    }
    let mut bad = p.clone();
    bad.structs.push(cernic::semantic::StructType {
        variants: None,
        copy: false,
        name: "Other".into(),
        fields: vec![("z".into(), Type::Bool)],
        destructor: None,
    });
    bad.functions[0].places[0].ty = Type::Struct(1);
    rejects(&bad, "type");
}
fn projected_function(mutable: bool, output_mutable: bool) -> Function {
    let mut f = returned_function(mutable, mutable != output_mutable);
    f.parameters[0] = sr(mutable);
    f.places[0].ty = sr(mutable);
    f.result = r(output_mutable);
    f.borrowed_return.as_mut().unwrap().field = cernic::aggregate::ProjectionPath::single(0);
    f.blocks[0].instructions[0].result.as_mut().unwrap().ty = sr(mutable);
    f.blocks[0].instructions[2] = value(
        1,
        r(output_mutable),
        InstructionKind::Reborrow {
            parent: PlaceId(0),
            field: cernic::aggregate::ProjectionPath::single(0),
            mutable: output_mutable,
        },
    );
    f
}
#[test]
fn raw_projected_signature_and_actual_return_region() {
    for (input, output) in [(false, false), (true, false), (true, true)] {
        let p = Program {
            statics: vec![],
            arrays: vec![],
            structs: vec![point_type()],
            functions: vec![projected_function(input, output)],
        };
        deep_accepts(&p);
        let mut bad = p.clone();
        bad.functions[0].borrowed_return.as_mut().unwrap().field =
            cernic::aggregate::ProjectionPath::single(1);
        deep_rejects(&bad, "declared origin");
        let mut bad = p.clone();
        bad.functions[0].borrowed_return.as_mut().unwrap().field =
            cernic::aggregate::ProjectionPath::single(usize::MAX);
        deep_rejects(&bad, "field");
        let mut bad = p.clone();
        bad.functions[0].result = Type::I64.reference(output).unwrap();
        deep_rejects(&bad, "referent must match");
        let mut bad = p.clone();
        bad.functions[0].parameters[0] = Type::Struct(0);
        deep_rejects(&bad, "reference parameter");
        let mut bad = p.clone();
        bad.functions[0].parameters[0] = r(input);
        deep_rejects(&bad, "struct");
        let mut bad = p.clone();
        bad.functions[0].borrowed_return = None;
        deep_rejects(&bad, "contract");
    }
    let mut p = Program {
        statics: vec![],
        arrays: vec![],
        structs: vec![point_type()],
        functions: vec![projected_function(false, false)],
    };
    p.functions[0].result = r(true);
    deep_rejects(&p, "exclusive access");
    let mut p = field_program();
    p.functions[0].parameters.push(sr(false));
    p.functions[0].result = r(true);
    p.functions[0].borrowed_return = Some(cernic::semantic::BorrowedReturnContract {
        origin: ReturnOrigin::Parameter(0),
        field: cernic::aggregate::ProjectionPath::single(0),
    });
    // Shared input cannot contract an exclusive result even before body validation.
    deep_rejects(&p, "exclusive access");
    // With a valid signature, a local field must fail actual return provenance.
    let f = &mut p.functions[0];
    f.parameters[0] = sr(true);
    let mut parameter = place(sr(true));
    parameter.kind = PlaceKind::Parameter(0);
    parameter.mutable = false;
    f.places.push(parameter);
    f.blocks[0].instructions.splice(
        0..0,
        [
            value(20, sr(true), InstructionKind::Parameter(0)),
            store(3, 20),
        ],
    );
    f.blocks[0]
        .instructions
        .push(value(21, r(true), InstructionKind::Move(PlaceId(1))));
    f.blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Return(Some(ValueId(21)));
    deep_rejects(&p, "declared origin");
    p.functions[0].blocks[0]
        .instructions
        .last_mut()
        .unwrap()
        .kind = InstructionKind::Reborrow {
        parent: PlaceId(3),
        field: cernic::aggregate::ProjectionPath::single(0),
        mutable: true,
    };
    deep_accepts(&p);
}
#[test]
fn raw_projected_descendants_preserve_ancestors_and_descriptor_stability() {
    let mut p = field_program();
    let f = &mut p.functions[0];
    f.places.push(place(sr(true)));
    let mut instructions = point_init();
    instructions.extend([
        value(
            11,
            sr(true),
            InstructionKind::Borrow {
                place: PlaceId(0),
                field: cernic::aggregate::ProjectionPath::EMPTY,
                mutable: true,
            },
        ),
        store(3, 11),
        value(
            1,
            r(true),
            InstructionKind::Reborrow {
                parent: PlaceId(3),
                field: cernic::aggregate::ProjectionPath::single(0),
                mutable: true,
            },
        ),
        store(1, 1),
        value(
            2,
            r(true),
            InstructionKind::Reborrow {
                parent: PlaceId(3),
                field: cernic::aggregate::ProjectionPath::single(1),
                mutable: true,
            },
        ),
        store(2, 2),
        read(3, 1),
        read(4, 2),
    ]);
    f.blocks[0].instructions = instructions;
    deep_accepts(&p);
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions.insert(
        9,
        value(
            12,
            Type::I32,
            InstructionKind::Field {
                owner: PlaceId(0),
                field: cernic::aggregate::ProjectionPath::single(1),
            },
        ),
    );
    deep_rejects(&bad, "conflicting access");
    let mut bad = p.clone();
    bad.functions[0].places.push(place(sr(true)));
    bad.functions[0].blocks[0].instructions.splice(
        9..9,
        [
            value(12, sr(true), InstructionKind::Move(PlaceId(3))),
            store(4, 12),
        ],
    );
    deep_rejects(&bad, "parent reference");
    let mut bad = p.clone();
    bad.functions[0].places[3].ty = sr(false);
    bad.functions[0].blocks[0].instructions[3] = value(
        11,
        sr(false),
        InstructionKind::Borrow {
            place: PlaceId(0),
            field: cernic::aggregate::ProjectionPath::EMPTY,
            mutable: false,
        },
    );
    deep_rejects(&bad, "exclusive");
    // A projected call result retains the whole exclusive actual argument.
    let mut p = field_program();
    p.functions.push(projected_function(true, true));
    let f = &mut p.functions[0];
    let mut instructions = point_init();
    instructions.extend([
        value(
            11,
            sr(true),
            InstructionKind::Borrow {
                place: PlaceId(0),
                field: cernic::aggregate::ProjectionPath::EMPTY,
                mutable: true,
            },
        ),
        call(1, r(true), 11),
        store(1, 1),
        value(
            12,
            Type::I32,
            InstructionKind::Field {
                owner: PlaceId(0),
                field: cernic::aggregate::ProjectionPath::single(1),
            },
        ),
        read(3, 1),
    ]);
    f.blocks[0] = block(instructions, TerminatorKind::Return(Some(ValueId(3))));
    deep_rejects(&p, "conflicting access");
    p.functions[0].blocks[0].instructions.swap(6, 7);
    deep_accepts(&p);
}
#[test]
fn raw_projected_protection_requires_exact_identity_at_joins() {
    for borrowed in [false, true] {
        let mut p = field_program();
        let f = &mut p.functions[0];
        let mut instructions = point_init();
        let target = if borrowed {
            f.places.push(place(sr(true)));
            instructions.extend([
                value(
                    1,
                    sr(true),
                    InstructionKind::Borrow {
                        place: PlaceId(0),
                        field: cernic::aggregate::ProjectionPath::EMPTY,
                        mutable: true,
                    },
                ),
                store(3, 1),
            ]);
            3
        } else {
            0
        };
        let protect = |field| {
            let field = cernic::aggregate::ProjectionPath::single(field);
            if borrowed {
                op(InstructionKind::ProtectRefField {
                    reference: PlaceId(target),
                    field,
                })
            } else {
                op(InstructionKind::ProtectField {
                    place: PlaceId(target),
                    field,
                })
            }
        };
        let write = |field| {
            if borrowed {
                op(InstructionKind::WriteRef {
                    reference: PlaceId(target),
                    field: cernic::aggregate::ProjectionPath::single(field),
                    value: ValueId(20),
                })
            } else {
                op(InstructionKind::WriteField {
                    owner: PlaceId(target),
                    field: cernic::aggregate::ProjectionPath::single(field),
                    value: ValueId(20),
                })
            }
        };
        instructions.push(value(
            2,
            Type::Bool,
            InstructionKind::Const(Constant::Boolean(true)),
        ));
        f.blocks = vec![
            block(
                instructions,
                TerminatorKind::Branch {
                    condition: ValueId(2),
                    then_block: BlockId(1),
                    else_block: BlockId(2),
                },
            ),
            block(vec![protect(0)], TerminatorKind::Jump(BlockId(3))),
            block(vec![protect(0)], TerminatorKind::Jump(BlockId(3))),
            block(
                vec![constant(20), write(0)],
                TerminatorKind::Return(Some(ValueId(20))),
            ),
        ];
        deep_accepts(&p);
        let mut bad = p.clone();
        bad.functions[0].blocks[2].instructions[0] = protect(1);
        deep_rejects(&bad, "matching protected region");
        let mut bad = p.clone();
        bad.functions[0].blocks[3].instructions[1] = write(1);
        deep_rejects(&bad, "matching protected region");
        let mut bad = p.clone();
        bad.functions[0].blocks[2].instructions.clear();
        deep_rejects(&bad, "definite destination protection");
        // Possible protected regions restrict every path, not just definite ones.
        let mut bad = p.clone();
        bad.functions[0].blocks[2].instructions.clear();
        bad.functions[0].blocks[3].instructions = vec![
            if borrowed {
                value(
                    30,
                    r(true),
                    InstructionKind::Reborrow {
                        parent: PlaceId(target),
                        field: cernic::aggregate::ProjectionPath::single(0),
                        mutable: true,
                    },
                )
            } else {
                field_borrow(30, target, 0, true)
            },
            store(1, 30),
        ];
        bad.functions[0].blocks[3].terminator.as_mut().unwrap().kind =
            TerminatorKind::Jump(BlockId(3));
        deep_rejects(&bad, "protected destination");
    }
}
#[test]
fn raw_projected_outgoing_scope_exit_keeps_later_operations_constrained() {
    for mutable in [false, true] {
        let mut p = nested_outgoing(mutable);
        p.structs.push(point_type());
        let f = &mut p.functions[0];
        f.parameters[0] = sr(true);
        f.places[0].ty = sr(true);
        f.borrowed_return.as_mut().unwrap().field = cernic::aggregate::ProjectionPath::single(0);
        f.blocks[0].instructions[0].result.as_mut().unwrap().ty = sr(true);
        if let InstructionKind::Reborrow { field, .. } = &mut f.blocks[0].instructions[3].kind {
            *field = cernic::aggregate::ProjectionPath::single(0);
        }
        deep_accepts(&p);
        let mut valid = p.clone();
        valid.functions[0].blocks[0].instructions.push(value(
            3,
            Type::I32,
            InstructionKind::ReadRef {
                reference: PlaceId(0),
                field: cernic::aggregate::ProjectionPath::single(1),
            },
        ));
        deep_accepts(&valid);
        let mut bad = valid.clone();
        if let InstructionKind::ReadRef { field, .. } = &mut bad.functions[0].blocks[0]
            .instructions
            .last_mut()
            .unwrap()
            .kind
        {
            *field = cernic::aggregate::ProjectionPath::single(0);
        }
        deep_rejects(&bad, "conflicting access");
        let mut bad = p.clone();
        for kind in [
            InstructionKind::EnterScope(1),
            InstructionKind::ExitScope(1),
        ] {
            let mut i = op(kind);
            i.scope = 1;
            bad.functions[0].blocks[0].instructions.push(i);
        }
        deep_rejects(&bad, "parent reference");
        let mut bad = p.clone();
        bad.functions[0].places.push(place(sr(true)));
        bad.functions[0].blocks[0].instructions.extend([
            value(3, sr(true), InstructionKind::Move(PlaceId(0))),
            store(2, 3),
        ]);
        deep_rejects(&bad, "parent reference");
        if !mutable {
            let mut bad = p.clone();
            bad.functions[0].places.push(place(r(false)));
            let mut saved = store(2, 2);
            saved.scope = 1;
            bad.functions[0].blocks[0].instructions.insert(6, saved);
            bad.functions[0].blocks[0].instructions.push(read(3, 2));
            deep_rejects(&bad, "parent reference");
            let mut last = bad.functions[0].blocks[0].instructions.pop().unwrap();
            last.scope = 1;
            bad.functions[0].blocks[0].instructions.insert(7, last);
            deep_accepts(&bad);
        }
    }
}
#[test]
fn raw_repeated_projected_calls_and_branch_dependent_parents() {
    for mutable in [false, true] {
        for overlap in [false, true] {
            let mut p = repeated_loan(false, mutable, overlap);
            p.structs.push(point_type());
            p.functions.push(projected_function(mutable, mutable));
            let f = &mut p.functions[0];
            f.places[0].ty = Type::Struct(0);
            f.blocks[0].instructions[1] = store(0, 20);
            f.blocks[0].instructions.insert(
                1,
                value(
                    20,
                    Type::Struct(0),
                    InstructionKind::Construct {
                        nominal: 0,
                        fields: vec![ValueId(0), ValueId(0)],
                    },
                ),
            );
            let instructions = &mut f.blocks[1].instructions;
            let index = instructions
                .iter()
                .position(|i| i.result.is_some_and(|v| v.id == ValueId(4)))
                .unwrap();
            instructions[index].result.as_mut().unwrap().ty = sr(mutable);
            instructions.insert(index + 1, call(21, r(mutable), 4));
            instructions[index + 2] = store(4, 21);
            if mutable && overlap {
                deep_rejects(&p, "conflicting access");
            } else {
                deep_accepts(&p);
            }
        }
    }
    for conflicting in [false, true] {
        let mut p = joined_reborrow(false, conflicting);
        p.structs.push(point_type());
        let f = &mut p.functions[0];
        f.places[0].ty = Type::Struct(0);
        f.places[2].ty = sr(true);
        f.blocks[0].instructions[1] = store(0, 20);
        f.blocks[0].instructions[3].result.as_mut().unwrap().ty = sr(true);
        f.blocks[0].instructions.insert(
            1,
            value(
                20,
                Type::Struct(0),
                InstructionKind::Construct {
                    nominal: 0,
                    fields: vec![ValueId(0), ValueId(0)],
                },
            ),
        );
        for (b, field_index) in [(1, 0), (2, 1)] {
            if let InstructionKind::Reborrow { field, .. } = &mut f.blocks[b].instructions[0].kind {
                *field = cernic::aggregate::ProjectionPath::single(field_index);
            }
        }
        if conflicting {
            deep_rejects(&p, "conflicting access");
        } else {
            deep_accepts(&p);
        }
    }
}

#[test]
fn projected_scope_instances_and_entry_capabilities_do_not_revive() {
    let mut p = field_program();
    let f = &mut p.functions[0];
    f.scopes.push(Scope {
        parent: Some(0),
        span: S,
    });
    f.places[0].scope = 1;
    let mut body = vec![op(InstructionKind::EnterScope(1))];
    body.extend(f.blocks[0].instructions[..5].iter().cloned());
    body.push(op(InstructionKind::ExitScope(1)));
    for i in &mut body {
        i.scope = 1;
    }
    body.push(read(3, 1));
    f.blocks = vec![
        block(vec![], TerminatorKind::Jump(BlockId(1))),
        block(body, TerminatorKind::Jump(BlockId(1))),
    ];
    deep_rejects(&p, "conflicting access");
    let mut last = p.functions[0].blocks[1].instructions.pop().unwrap();
    last.scope = 1;
    p.functions[0].blocks[1].instructions.insert(6, last);
    deep_accepts(&p);
    let mut p = Program {
        statics: vec![],
        arrays: vec![],
        structs: vec![point_type()],
        functions: vec![projected_function(true, true)],
    };
    p.functions[0].blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Jump(BlockId(0));
    p.functions[0].places.push(place(r(true)));
    p.functions[0].blocks[0].instructions.push(store(1, 1));
    deep_rejects(&p, "entry block");
}

// A containing owner has no custom destructor; its children do. Everything
// here is built directly so source cleanup elaboration cannot mask omissions.
fn recursive_owner() -> Program {
    let resource = Type::Struct(0);
    let outer = Type::Struct(1);
    let mut receiver = place(resource);
    receiver.kind = PlaceKind::Receiver;
    receiver.mutable = false;
    Program {
        statics: vec![],
        arrays: vec![],
        structs: vec![
            cernic::semantic::StructType {
                variants: None,
                copy: false,
                name: "Resource".into(),
                fields: vec![("id".into(), Type::I32)],
                destructor: Some(1),
            },
            cernic::semantic::StructType {
                variants: None,
                copy: false,
                name: "Outer".into(),
                fields: vec![("left".into(), resource), ("right".into(), resource)],
                destructor: None,
            },
        ],
        functions: vec![
            Function {
                accesses: Vec::new(),
                name: "owner".into(),
                parameters: vec![],
                result: Type::Unit,
                borrowed_return: None,
                places: vec![place(outer)],
                scopes: vec![Scope {
                    parent: None,
                    span: S,
                }],
                entry: BlockId(0),
                span: S,
                blocks: vec![block(
                    vec![
                        constant(0),
                        value(
                            1,
                            resource,
                            InstructionKind::Construct {
                                nominal: 0,
                                fields: vec![ValueId(0)],
                            },
                        ),
                        value(
                            2,
                            resource,
                            InstructionKind::Construct {
                                nominal: 0,
                                fields: vec![ValueId(0)],
                            },
                        ),
                        value(
                            3,
                            outer,
                            InstructionKind::Construct {
                                nominal: 1,
                                fields: vec![ValueId(1), ValueId(2)],
                            },
                        ),
                        op(InstructionKind::Initialize {
                            place: PlaceId(0),
                            value: ValueId(3),
                        }),
                        op(InstructionKind::Cleanup(PlaceId(0))),
                    ],
                    TerminatorKind::Return(None),
                )],
            },
            Function {
                accesses: Vec::new(),
                name: "drop_resource".into(),
                parameters: vec![resource],
                result: Type::Unit,
                borrowed_return: None,
                places: vec![receiver],
                scopes: vec![Scope {
                    parent: None,
                    span: S,
                }],
                entry: BlockId(0),
                span: S,
                blocks: vec![block(
                    vec![op(InstructionKind::Receiver(PlaceId(0)))],
                    TerminatorKind::Return(None),
                )],
            },
        ],
    }
}
#[test]
fn raw_nested_construct_consumes_each_owned_initializer_once() {
    let p = recursive_owner();
    validate(&p).unwrap();
    let mut bad = p.clone();
    if let InstructionKind::Construct { fields, .. } =
        &mut bad.functions[0].blocks[0].instructions[3].kind
    {
        fields[0] = ValueId(0);
    }
    rejects(&bad, "field initializer type");
    let mut bad = p.clone();
    if let InstructionKind::Construct { fields, .. } =
        &mut bad.functions[0].blocks[0].instructions[3].kind
    {
        fields.pop();
    }
    rejects(&bad, "incomplete aggregate");
    let mut bad = p.clone();
    if let InstructionKind::Construct { fields, .. } =
        &mut bad.functions[0].blocks[0].instructions[3].kind
    {
        fields[1] = ValueId(1);
    }
    rejects(&bad, "consumed twice");
    let mut bad = p.clone();
    bad.functions[0].places.push(place(Type::Struct(0)));
    bad.functions[0].blocks[0].instructions.insert(
        4,
        op(InstructionKind::Initialize {
            place: PlaceId(1),
            value: ValueId(1),
        }),
    );
    rejects(&bad, "consumed twice");
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions.truncate(3);
    rejects(&bad, "no transfer or destruction");
    bad.functions[0].blocks[0]
        .instructions
        .push(op(InstructionKind::EndExpression));
    rejects(&bad, "outstanding owned intermediate");
    // Explicitly moved inner owners transfer into the containing construction.
    let mut moved = p.clone();
    moved.functions[0].places.push(place(Type::Struct(0)));
    moved.functions[0].blocks[0].instructions.splice(
        2..2,
        [
            op(InstructionKind::Initialize {
                place: PlaceId(1),
                value: ValueId(1),
            }),
            value(4, Type::Struct(0), InstructionKind::Move(PlaceId(1))),
        ],
    );
    if let InstructionKind::Construct { fields, .. } =
        &mut moved.functions[0].blocks[0].instructions[5].kind
    {
        fields[0] = ValueId(4);
    }
    validate(&moved).unwrap();
    // Pending owned children can travel through internal places across edges.
    let mut pending = p;
    pending.functions[0]
        .places
        .extend([place(Type::Struct(0)), place(Type::Struct(0))]);
    let f = &mut pending.functions[0];
    f.blocks[0].instructions.truncate(3);
    f.blocks[0].instructions.extend([
        op(InstructionKind::Initialize {
            place: PlaceId(1),
            value: ValueId(1),
        }),
        op(InstructionKind::Initialize {
            place: PlaceId(2),
            value: ValueId(2),
        }),
    ]);
    f.blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Jump(BlockId(1));
    f.blocks.push(block(
        vec![
            value(4, Type::Struct(0), InstructionKind::Move(PlaceId(1))),
            value(5, Type::Struct(0), InstructionKind::Move(PlaceId(2))),
            value(
                6,
                Type::Struct(1),
                InstructionKind::Construct {
                    nominal: 1,
                    fields: vec![ValueId(4), ValueId(5)],
                },
            ),
            op(InstructionKind::Initialize {
                place: PlaceId(0),
                value: ValueId(6),
            }),
            op(InstructionKind::Cleanup(PlaceId(0))),
        ],
        TerminatorKind::Return(None),
    ));
    validate(&pending).unwrap();
    pending.functions[0].blocks[0]
        .instructions
        .push(op(InstructionKind::EndExpression));
    rejects(&pending, "outstanding temporary owner");
}
#[test]
fn raw_recursive_cleanup_obligations_are_whole_owner_effects() {
    let p = recursive_owner();
    validate(&p).unwrap();
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions[4] = store(0, 3);
    rejects(&bad, "generic store");
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions.pop();
    rejects(&bad, "outstanding destruction obligation");
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions[5] = op(InstructionKind::CleanupIf(PlaceId(0)));
    rejects(&bad, "mixed active occupancy");
    let mut valid = p.clone();
    valid.functions[0].blocks[0].instructions[5] = op(InstructionKind::Destroy(PlaceId(0)));
    valid.functions[0].blocks[0]
        .instructions
        .push(op(InstructionKind::EndExpression));
    validate(&valid).unwrap();
    let mut bad = p;
    bad.functions[0].blocks[0]
        .instructions
        .insert(5, op(InstructionKind::EndExpression));
    rejects(&bad, "outstanding temporary owner");

    let mut replacement = recursive_owner();
    let f = &mut replacement.functions[0];
    f.places[0].kind = PlaceKind::Local;
    f.places[0].name = Some("owner".into());
    f.blocks[0]
        .instructions
        .insert(0, op(InstructionKind::Declare(PlaceId(0))));
    f.blocks[0].instructions.splice(
        6..6,
        [
            op(InstructionKind::Protect(PlaceId(0))),
            value(
                4,
                Type::Struct(0),
                InstructionKind::Construct {
                    nominal: 0,
                    fields: vec![ValueId(0)],
                },
            ),
            value(
                5,
                Type::Struct(0),
                InstructionKind::Construct {
                    nominal: 0,
                    fields: vec![ValueId(0)],
                },
            ),
            value(
                6,
                Type::Struct(1),
                InstructionKind::Construct {
                    nominal: 1,
                    fields: vec![ValueId(4), ValueId(5)],
                },
            ),
            op(InstructionKind::Replace {
                place: PlaceId(0),
                value: ValueId(6),
                conditional: false,
            }),
        ],
    );
    validate(&replacement).unwrap();
    let mut bad = replacement.clone();
    bad.functions[0].blocks[0].instructions[10].kind = InstructionKind::Replace {
        place: PlaceId(0),
        value: ValueId(6),
        conditional: true,
    };
    rejects(&bad, "occupancy mode");
    let mut bad = replacement;
    bad.functions[0].blocks[0].instructions[10].kind = InstructionKind::Initialize {
        place: PlaceId(0),
        value: ValueId(6),
    };
    rejects(&bad, "overwrite a live owner");
}
#[test]
fn raw_nested_graphs_and_expansion_limits_precede_body_analysis() {
    let structure = |name: String, fields| cernic::semantic::StructType {
        variants: None,
        copy: false,
        name,
        fields,
        destructor: None,
    };
    let mut p = Program {
        statics: vec![],
        arrays: vec![],
        functions: vec![],
        structs: vec![structure(
            "A".into(),
            vec![("next".into(), Type::Struct(0))],
        )],
    };
    rejects(&p, "recursive by-value");
    p.structs.push(structure(
        "B".into(),
        vec![("next".into(), Type::Struct(0))],
    ));
    p.structs[0].fields[0].1 = Type::Struct(1);
    rejects(&p, "recursive by-value");
    p.structs[1].fields[0].1 = Type::Unit;
    validate(&p).unwrap();
    p.structs[1].fields[0].1 = Type::Struct(usize::MAX);
    rejects(&p, "invalid nominal");
    p.structs[1].fields[0].1 = Type::Unit.reference(false).unwrap();
    rejects(&p, "reference fields");
    p.structs.clear();
    for n in 0..64 {
        p.structs.push(structure(
            format!("N{n}"),
            vec![(
                "next".into(),
                if n == 0 {
                    Type::Unit
                } else {
                    Type::Struct(n - 1)
                },
            )],
        ));
    }
    validate(&p).unwrap();
    p.structs.push(structure(
        "TooDeep".into(),
        vec![("next".into(), Type::Struct(63))],
    ));
    rejects(&p, "depth resource limit");
    p.structs.truncate(1);
    for n in 1..=10 {
        p.structs.push(structure(
            format!("Pair{n}"),
            vec![
                ("left".into(), Type::Struct(n - 1)),
                ("right".into(), Type::Struct(n - 1)),
            ],
        ));
    }
    validate(&p).unwrap(); // 1024 unit leaves still have semantic cost.
    p.structs.push(structure(
        "TooWide".into(),
        vec![
            ("left".into(), Type::Struct(10)),
            ("right".into(), Type::Struct(10)),
        ],
    ));
    rejects(&p, "component resource limit");
    p.structs.truncate(1);
    // A long shared tail can exceed semantic subobject cost while its leaf
    // component count is small; count every contained instance independently.
    for n in 1..63 {
        p.structs.push(structure(
            format!("Tail{n}"),
            vec![("next".into(), Type::Struct(n - 1))],
        ));
    }
    p.structs.push(structure(
        "ManyTails".into(),
        (0..65)
            .map(|n| (format!("f{n}"), Type::Struct(62)))
            .collect(),
    ));
    rejects(&p, "subobject resource limit");
    let mut p = recursive_owner();
    p.functions[0].parameters = vec![Type::Unit; 1024];
    rejects(&p, "function component resource limit");
    assert!(cernic::aggregate::ProjectionPath::try_from(&[0; 65][..]).is_err());
    assert!(
        cernic::aggregate::ProjectionPath::try_from(&[0; 64][..])
            .unwrap()
            .append(cernic::aggregate::ProjectionPath::single(0))
            .is_err()
    );
}
#[test]
fn raw_intermediate_aggregate_reborrows_compose_relative_paths() {
    use cernic::aggregate::ProjectionPath as Path;
    let mut p = nested_fixture(field_program());
    let inner_ref = Type::Struct(1).reference(true).unwrap();
    let f = &mut p.functions[0];
    f.places.push(place(inner_ref));
    for i in &mut f.blocks[0].instructions {
        if let InstructionKind::Borrow { field, mutable, .. } = i.kind {
            i.kind = InstructionKind::Reborrow {
                parent: PlaceId(3),
                field: Path::step(field.as_slice()[1]),
                mutable,
            };
        }
    }
    f.blocks[0].instructions.splice(
        4..4,
        [
            value(
                30,
                inner_ref,
                InstructionKind::Borrow {
                    place: PlaceId(0),
                    field: Path::single(0),
                    mutable: true,
                },
            ),
            store(3, 30),
        ],
    );
    validate(&p).unwrap();
    let mut bad = p.clone();
    bad.functions[0].blocks[0]
        .instructions
        .insert(10, op(InstructionKind::Destroy(PlaceId(0))));
    rejects(&bad, "conflicting access");
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions[6].kind = InstructionKind::Reborrow {
        parent: PlaceId(3),
        field: Path::EMPTY,
        mutable: true,
    };
    bad.functions[0].blocks[0].instructions[6]
        .result
        .as_mut()
        .unwrap()
        .ty = sr(true);
    rejects(&bad, "type");
    let mut bad = p.clone();
    if let InstructionKind::Reborrow { field, .. } =
        &mut bad.functions[0].blocks[0].instructions[8].kind
    {
        *field = Path::single(0);
    } else {
        panic!("fixture index");
    }
    rejects(&bad, "conflicting access");
    let mut bad = p.clone();
    if let InstructionKind::Reborrow { field, .. } =
        &mut bad.functions[0].blocks[0].instructions[6].kind
    {
        *field = Path::try_from(&[0, 0][..]).unwrap();
    }
    rejects(&bad, "struct");
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions[6].kind = InstructionKind::Field {
        owner: PlaceId(0),
        field: Path::single(0),
    };
    bad.functions[0].blocks[0].instructions[6]
        .result
        .as_mut()
        .unwrap()
        .ty = Type::Struct(1);
    rejects(&bad, "aggregate field extraction");
    let mut p = nested_fixture(Program {
        statics: vec![],
        arrays: vec![],
        structs: vec![point_type()],
        functions: vec![projected_function(true, true)],
    });
    let f = &mut p.functions[0];
    f.result = inner_ref;
    f.borrowed_return.as_mut().unwrap().field = Path::single(0);
    f.blocks[0].instructions[2].result.as_mut().unwrap().ty = inner_ref;
    if let InstructionKind::Reborrow { field, .. } = &mut f.blocks[0].instructions[2].kind {
        *field = Path::single(0);
    }
    validate(&p).unwrap();
    p.structs.push(p.structs[1].clone());
    p.structs[2].name = "SameShapeDifferentIdentity".into();
    p.functions[0].result = Type::Struct(2).reference(true).unwrap();
    rejects(&p, "referent must match");
}

fn array_owner() -> Program {
    let mut p = recursive_owner();
    p.arrays.push(cernic::semantic::ArrayType {
        element: Type::Struct(0),
        length: 2,
    });
    let f = &mut p.functions[0];
    f.places[0].ty = Type::Array(0);
    f.blocks[0].instructions[3] = value(
        3,
        Type::Array(0),
        InstructionKind::Array {
            array: 0,
            elements: vec![ValueId(1), ValueId(2)],
        },
    );
    p
}
#[test]
fn raw_array_tables_require_canonical_valid_acyclic_bounded_types() {
    use cernic::semantic::ArrayType as A;
    let mut p = Program {
        statics: vec![],
        structs: vec![],
        functions: vec![],
        arrays: vec![A {
            element: Type::I32,
            length: 0,
        }],
    };
    validate(&p).unwrap();
    p.arrays.push(p.arrays[0]);
    rejects(&p, "noncanonical duplicate");
    p.arrays[1].element = Type::Bool;
    validate(&p).unwrap();
    for bad in [Type::Array(usize::MAX), Type::Struct(usize::MAX), r(false)] {
        p.arrays[0].element = bad;
        rejects(
            &p,
            if bad.referent().is_some() {
                "reference fields or array elements"
            } else {
                "invalid nominal"
            },
        );
    }
    p.arrays[0].element = Type::Array(0);
    rejects(&p, "recursive by-value");
    p.arrays[0].element = Type::Array(1);
    p.arrays[1].element = Type::Array(0);
    rejects(&p, "recursive by-value");
    p.arrays = vec![A {
        element: Type::Struct(0),
        length: 0,
    }];
    p.structs = vec![cernic::semantic::StructType {
        variants: None,
        copy: false,
        name: "Cycle".into(),
        fields: vec![("array".into(), Type::Array(0))],
        destructor: None,
    }];
    rejects(&p, "recursive by-value");
    p.structs[0].fields[0].1 = Type::I32;
    validate(&p).unwrap();
    p.arrays[0].length = usize::MAX;
    rejects(&p, "array length resource limit");
    p.arrays[0].length = 1025;
    rejects(&p, "component resource limit");
    p.arrays = vec![
        A {
            element: Type::Unit,
            length: 0,
        },
        A {
            element: Type::Array(0),
            length: 4095,
        },
    ];
    validate(&p).unwrap();
    p.arrays[1].length = 4096;
    rejects(&p, "array length resource limit");
    p.arrays[1].length = 4095;
    p.functions.push(base(false).functions.remove(0));
    p.functions[0].parameters = vec![Type::Array(0); 1024];
    rejects(&p, "function component resource limit");
}
#[test]
fn raw_array_construction_consumes_owned_and_zero_component_values() {
    let p = array_owner();
    validate(&p).unwrap();
    let mut bad = p.clone();
    let mut consumer = bad.functions[1].clone();
    consumer.name = "consume".into();
    consumer.places[0].kind = PlaceKind::Parameter(0);
    consumer.blocks[0].instructions = vec![
        value(0, Type::Struct(0), InstructionKind::Parameter(0)),
        op(InstructionKind::Initialize {
            place: PlaceId(0),
            value: ValueId(0),
        }),
        op(InstructionKind::Cleanup(PlaceId(0))),
    ];
    bad.functions.push(consumer);
    bad.functions[0].blocks[0].instructions.insert(
        4,
        value(
            4,
            Type::Unit,
            InstructionKind::Call {
                function: FunctionId(2),
                arguments: vec![ValueId(1)],
            },
        ),
    );
    rejects(&bad, "consumed twice");
    // A separately constructed argument is a valid counterpart.
    bad.functions[0].blocks[0].instructions.insert(
        4,
        value(
            5,
            Type::Struct(0),
            InstructionKind::Construct {
                nominal: 0,
                fields: vec![ValueId(0)],
            },
        ),
    );
    if let InstructionKind::Call { arguments, .. } =
        &mut bad.functions[0].blocks[0].instructions[5].kind
    {
        arguments[0] = ValueId(5);
    }
    validate(&bad).unwrap();

    for elements in [
        vec![],
        vec![ValueId(1)],
        vec![ValueId(1), ValueId(2), ValueId(1)],
    ] {
        let mut bad = p.clone();
        bad.functions[0].blocks[0].instructions[3].kind =
            InstructionKind::Array { array: 0, elements };
        rejects(&bad, "initializer count");
    }
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions[3].kind = InstructionKind::Array {
        array: 0,
        elements: vec![ValueId(0), ValueId(2)],
    };
    rejects(&bad, "initializer type");
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions[3].kind = InstructionKind::Array {
        array: 0,
        elements: vec![ValueId(1), ValueId(1)],
    };
    rejects(&bad, "consumed twice");
    let mut bad = p.clone();
    bad.functions[0].places.push(place(Type::Struct(0)));
    bad.functions[0].blocks[0].instructions.insert(
        4,
        op(InstructionKind::Initialize {
            place: PlaceId(1),
            value: ValueId(1),
        }),
    );
    rejects(&bad, "consumed twice");
    let mut bad = p.clone();
    bad.functions[0].result = Type::Struct(0);
    bad.functions[0].blocks[0].terminator.as_mut().unwrap().kind =
        TerminatorKind::Return(Some(ValueId(1)));
    rejects(&bad, "consumed twice");
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions.truncate(4);
    rejects(&bad, "no transfer or destruction");
    bad.functions[0].blocks[0]
        .instructions
        .push(op(InstructionKind::EndExpression));
    rejects(&bad, "outstanding owned intermediate");
    // Zero-length arrays still require their element type to be Copy.
    let mut empty = p;
    empty.arrays.push(cernic::semantic::ArrayType {
        element: Type::Struct(0),
        length: 0,
    });
    empty.arrays[0].element = Type::Array(1);
    for id in [1, 2] {
        empty.functions[0].blocks[0].instructions[id] = value(
            id,
            Type::Array(1),
            InstructionKind::Array {
                array: 1,
                elements: vec![],
            },
        );
    }
    empty.functions[0].blocks[0].instructions[4] = store(0, 3);
    empty.functions[0].blocks[0].instructions.pop();
    validate(&empty).unwrap();
    if let InstructionKind::Array { elements, .. } =
        &mut empty.functions[0].blocks[0].instructions[3].kind
    {
        elements[1] = ValueId(1);
    }
    rejects(&empty, "consumed twice");
    empty.arrays[1].element = Type::Unit;
    validate(&empty).unwrap();
}
#[test]
fn raw_array_cleanup_and_length_are_independent_of_machine_payload() {
    let p = array_owner();
    validate(&p).unwrap();
    let mut conditional = p.clone();
    let mut initialized = conditional.functions[0].blocks[0].instructions.clone();
    initialized.pop();
    conditional.functions[0].blocks = vec![
        block(
            vec![value(
                10,
                Type::Bool,
                InstructionKind::Const(Constant::Boolean(true)),
            )],
            TerminatorKind::Branch {
                condition: ValueId(10),
                then_block: BlockId(1),
                else_block: BlockId(2),
            },
        ),
        block(initialized, TerminatorKind::Jump(BlockId(3))),
        block(vec![], TerminatorKind::Jump(BlockId(3))),
        block(
            vec![op(InstructionKind::CleanupIf(PlaceId(0)))],
            TerminatorKind::Return(None),
        ),
    ];
    validate(&conditional).unwrap();
    conditional.functions[0].blocks[3].instructions[0].kind = InstructionKind::Cleanup(PlaceId(0));
    rejects(&conditional, "uninitialized");
    let mut replacement = p.clone();
    let f = &mut replacement.functions[0];
    f.places[0].kind = PlaceKind::Local;
    f.places[0].name = Some("array".into());
    f.blocks[0]
        .instructions
        .insert(0, op(InstructionKind::Declare(PlaceId(0))));
    f.blocks[0].instructions.splice(
        6..6,
        [
            op(InstructionKind::Protect(PlaceId(0))),
            value(
                4,
                Type::Struct(0),
                InstructionKind::Construct {
                    nominal: 0,
                    fields: vec![ValueId(0)],
                },
            ),
            value(
                5,
                Type::Struct(0),
                InstructionKind::Construct {
                    nominal: 0,
                    fields: vec![ValueId(0)],
                },
            ),
            value(
                6,
                Type::Array(0),
                InstructionKind::Array {
                    array: 0,
                    elements: vec![ValueId(4), ValueId(5)],
                },
            ),
            op(InstructionKind::Replace {
                place: PlaceId(0),
                value: ValueId(6),
                conditional: false,
            }),
        ],
    );
    validate(&replacement).unwrap();
    let mut bad = replacement.clone();
    bad.functions[0].blocks[0].instructions[10].kind = InstructionKind::Replace {
        place: PlaceId(0),
        value: ValueId(6),
        conditional: true,
    };
    rejects(&bad, "occupancy mode");
    replacement.functions[0].blocks[0].instructions[10].kind = InstructionKind::Initialize {
        place: PlaceId(0),
        value: ValueId(6),
    };
    rejects(&replacement, "overwrite a live owner");

    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions[4] = store(0, 3);
    rejects(&bad, "generic store");
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions.pop();
    rejects(&bad, "outstanding destruction obligation");
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions[5] = op(InstructionKind::CleanupIf(PlaceId(0)));
    rejects(&bad, "mixed active occupancy");
    let mut bad = p.clone();
    bad.functions[0].blocks[0]
        .instructions
        .insert(5, op(InstructionKind::EndExpression));
    rejects(&bad, "outstanding temporary owner");
    let mut empty = p;
    empty.arrays[0].length = 0;
    empty.functions[0].blocks[0].instructions = vec![
        value(
            0,
            Type::Array(0),
            InstructionKind::Array {
                array: 0,
                elements: vec![],
            },
        ),
        store(0, 0),
    ];
    validate(&empty).unwrap();
    empty.functions[0].blocks[0]
        .instructions
        .push(op(InstructionKind::Cleanup(PlaceId(0))));
    rejects(&empty, "invalid automatic cleanup owner");
    let mut length = empty;
    let f = &mut length.functions[0];
    f.places[0].kind = PlaceKind::Local;
    f.places[0].name = Some("array".into());
    f.result = Type::U64;
    f.blocks[0] = block(
        vec![
            op(InstructionKind::Declare(PlaceId(0))),
            value(0, Type::U64, InstructionKind::Length(PlaceId(0))),
        ],
        TerminatorKind::Return(Some(ValueId(0))),
    );
    validate(&length).unwrap();
    let mut bad = length.clone();
    bad.functions[0].blocks[0].instructions.remove(0);
    rejects(&bad, "inactive");
    let mut bad = length.clone();
    bad.functions[0].places[0].ty = Type::Array(0).reference(false).unwrap();
    rejects(&bad, "initialized reference descriptor");
    let mut bad = length.clone();
    bad.functions[0].places[0].ty = Type::I32;
    rejects(&bad, "length requires an array");
    length.functions[0].blocks[0].instructions[1]
        .result
        .as_mut()
        .unwrap()
        .ty = Type::I32;
    rejects(&length, "type");
}
#[test]
fn raw_typed_index_paths_reject_kind_bounds_and_parent_expansion() {
    use cernic::aggregate::ProjectionPath as P;
    let p = array_fixture(field_program());
    validate(&p).unwrap();
    for path in [
        P::single(0),
        P::index(2),
        P::index(usize::MAX),
        P::index(0).append(P::index(0)).unwrap(),
    ] {
        let mut bad = p.clone();
        if let InstructionKind::Borrow { field, .. } =
            &mut bad.functions[0].blocks[0].instructions[3].kind
        {
            *field = path;
        }
        rejects(
            &bad,
            if path == P::single(0) {
                "nominal struct"
            } else if path.as_slice().len() == 2 {
                "requires an array"
            } else {
                "out of bounds"
            },
        );
    }
    let mut bad = field_program();
    if let InstructionKind::Borrow { field, .. } =
        &mut bad.functions[0].blocks[0].instructions[3].kind
    {
        *field = P::index(0);
    }
    rejects(&bad, "requires an array");
    let mut bad = p.clone();
    bad.functions[0].blocks[0]
        .instructions
        .insert(7, op(InstructionKind::Destroy(PlaceId(0))));
    rejects(&bad, "conflicting access");
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions.insert(
        5,
        value(
            30,
            Type::Array(0).reference(true).unwrap(),
            InstructionKind::Reborrow {
                parent: PlaceId(1),
                field: P::EMPTY,
                mutable: true,
            },
        ),
    );
    rejects(&bad, "type");
    let mut bad = p;
    bad.functions[0].blocks[0].instructions[3]
        .result
        .as_mut()
        .unwrap()
        .ty = Type::I64.reference(true).unwrap();
    rejects(&bad, "type");
}

#[test]
fn raw_copy_declarations_require_independent_capability_validation() {
    let mut p = Program {
        statics: vec![],
        structs: vec![point_type()],
        arrays: vec![],
        functions: vec![],
    };
    p.structs[0].copy = true;
    validate(&p).unwrap();
    let mut bad = p.clone();
    bad.structs[0].destructor = Some(0);
    rejects(&bad, "custom destructor");
    p.structs.push(cernic::semantic::StructType {
        variants: None,
        copy: true,
        name: "Outer".into(),
        fields: vec![("p".into(), Type::Struct(0))],
        destructor: None,
    });
    validate(&p).unwrap();
    p.structs[0].copy = false;
    rejects(&p, "non-Copy field");
    p.arrays.push(cernic::semantic::ArrayType {
        element: Type::Struct(0),
        length: 0,
    });
    p.structs[1].fields[0].1 = Type::Array(0);
    rejects(&p, "non-Copy field");
    p.structs[0].copy = true;
    validate(&p).unwrap();
    p.structs[0].fields[0].1 = Type::Struct(1);
    rejects(&p, "recursive by-value");
}

fn copy_owner() -> Program {
    use cernic::{aggregate::ProjectionPath as Path, semantic::ArrayType};
    let row = Type::Array(0);
    let root = Type::Array(1);
    let mut p = base(false);
    p.arrays = vec![
        ArrayType {
            element: Type::I32,
            length: 2,
        },
        ArrayType {
            element: row,
            length: 2,
        },
    ];
    let f = &mut p.functions[0];
    f.result = row;
    f.places = vec![
        place(root),
        place(root.reference(true).unwrap()),
        place(row.reference(true).unwrap()),
    ];
    f.blocks[0] = block(
        vec![
            constant(0),
            value(
                1,
                row,
                InstructionKind::Array {
                    array: 0,
                    elements: vec![ValueId(0), ValueId(0)],
                },
            ),
            value(
                2,
                root,
                InstructionKind::Array {
                    array: 1,
                    elements: vec![ValueId(1), ValueId(1)],
                },
            ),
            store(0, 2),
            value(
                3,
                row,
                InstructionKind::Field {
                    owner: PlaceId(0),
                    field: Path::index(0),
                },
            ),
        ],
        TerminatorKind::Return(Some(ValueId(3))),
    );
    p
}
#[test]
fn raw_copy_reads_require_capability_type_and_whole_initialization() {
    use cernic::aggregate::ProjectionPath as Path;
    let p = copy_owner();
    validate(&p).unwrap();
    for path in [Path::index(2), Path::single(0)] {
        let mut bad = p.clone();
        bad.functions[0].blocks[0].instructions[4].kind = InstructionKind::Field {
            owner: PlaceId(0),
            field: path,
        };
        rejects(
            &bad,
            if path == Path::index(2) {
                "out of bounds"
            } else {
                "requires a nominal"
            },
        );
    }
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions[4]
        .result
        .as_mut()
        .unwrap()
        .ty = Type::I32;
    rejects(&bad, "type");
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions.remove(3);
    rejects(&bad, "uninitialized");
    for operation in [
        op(InstructionKind::Destroy(PlaceId(0))),
        value(4, Type::Array(1), InstructionKind::Move(PlaceId(0))),
    ] {
        let mut bad = p.clone();
        bad.functions[0].blocks[0].instructions.insert(4, operation);
        rejects(&bad, "moved-from or destroyed");
    }
    let mut whole = p.clone();
    whole.functions[0].result = Type::Array(1);
    whole.functions[0].blocks[0].instructions[4] =
        value(3, Type::Array(1), InstructionKind::Load(PlaceId(0)));
    validate(&whole).unwrap();
    // Reuse of a Copy temporary is valid; explicit movement still vacates its binding.
    whole.functions[0].blocks[0].instructions.push(store(0, 3));
    validate(&whole).unwrap();
    let mut empty = copy_owner();
    empty.structs = vec![point_type()];
    empty.arrays = vec![cernic::semantic::ArrayType {
        element: Type::Struct(0),
        length: 0,
    }];
    let f = &mut empty.functions[0];
    f.places = vec![place(Type::Array(0))];
    f.blocks[0] = block(
        vec![
            value(
                0,
                Type::Array(0),
                InstructionKind::Array {
                    array: 0,
                    elements: vec![],
                },
            ),
            store(0, 0),
            value(1, Type::Array(0), InstructionKind::Load(PlaceId(0))),
        ],
        TerminatorKind::Return(Some(ValueId(1))),
    );
    rejects(&empty, "non-Copy owner");
    empty.structs[0].copy = true;
    validate(&empty).unwrap();
}
fn copy_through_parent() -> Program {
    use cernic::aggregate::ProjectionPath as Path;
    let mut p = copy_owner();
    let f = &mut p.functions[0];
    f.blocks[0].instructions.truncate(4);
    f.blocks[0].instructions.extend([
        value(
            3,
            Type::Array(1).reference(true).unwrap(),
            InstructionKind::Borrow {
                place: PlaceId(0),
                field: Path::EMPTY,
                mutable: true,
            },
        ),
        store(1, 3),
        value(
            4,
            Type::Array(0).reference(true).unwrap(),
            InstructionKind::Reborrow {
                parent: PlaceId(1),
                field: Path::index(0),
                mutable: true,
            },
        ),
        store(2, 4),
        value(
            5,
            Type::Array(0),
            InstructionKind::ReadRef {
                reference: PlaceId(1),
                field: Path::index(1),
            },
        ),
        op(InstructionKind::Destroy(PlaceId(2))),
    ]);
    f.blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Return(Some(ValueId(5)));
    p
}
#[test]
fn raw_aggregate_copy_preserves_regions_ancestors_and_liveness() {
    use cernic::aggregate::ProjectionPath as Path;
    let p = copy_through_parent();
    validate(&p).unwrap();
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions[8].kind = InstructionKind::ReadRef {
        reference: PlaceId(1),
        field: Path::index(0),
    };
    rejects(&bad, "conflicting access");
    let mut bad = p.clone();
    bad.functions[0].blocks[0].instructions[8].kind = InstructionKind::Field {
        owner: PlaceId(0),
        field: Path::index(1),
    };
    rejects(&bad, "conflicting access");
    // Shared children still retain their exclusive ancestor's full region.
    bad.functions[0].places[2].ty = Type::Array(0).reference(false).unwrap();
    bad.functions[0].blocks[0].instructions[6] = value(
        4,
        Type::Array(0).reference(false).unwrap(),
        InstructionKind::Reborrow {
            parent: PlaceId(1),
            field: Path::index(0),
            mutable: false,
        },
    );
    rejects(&bad, "conflicting access");
    // Copy result itself carries no reference provenance: destruction after the final read is valid.
    let mut good = p.clone();
    good.functions[0].blocks[0].instructions.truncate(8);
    good.functions[0].blocks[0].instructions.extend([
        value(
            5,
            Type::Array(0),
            InstructionKind::ReadRef {
                reference: PlaceId(2),
                field: Path::EMPTY,
            },
        ),
        op(InstructionKind::Destroy(PlaceId(0))),
    ]);
    validate(&good).unwrap();
    let mut bad = good.clone();
    bad.functions[0].blocks[0].instructions.swap(8, 9);
    rejects(&bad, "conflicting access");
    for operation in [
        op(InstructionKind::Destroy(PlaceId(2))),
        value(
            6,
            Type::Array(0).reference(true).unwrap(),
            InstructionKind::Move(PlaceId(2)),
        ),
    ] {
        let mut bad = good.clone();
        bad.functions[0].blocks[0].instructions.insert(8, operation);
        if matches!(
            bad.functions[0].blocks[0].instructions[8].kind,
            InstructionKind::Move(_)
        ) {
            bad.functions[0].blocks[0]
                .instructions
                .insert(9, store(2, 6));
            validate(&bad).unwrap(); // Restoring the descriptor is a valid counterpart.
            // Use a separate same-typed destination so this reaches binding-state validation.
            bad.functions[0]
                .places
                .push(place(Type::Array(0).reference(true).unwrap()));
            bad.functions[0].blocks[0].instructions[9] = store(3, 6);
        }
        rejects(&bad, "moved-from or destroyed");
    }
}

#[test]
fn raw_copy_control_flow_joins_and_protection_remain_definite() {
    use cernic::aggregate::ProjectionPath as Path;
    let mut p = copy_owner();
    let f = &mut p.functions[0];
    f.places[1].ty = Type::Array(0).reference(false).unwrap();
    f.blocks[0].instructions.truncate(4);
    f.blocks[0].instructions.push(value(
        3,
        Type::Bool,
        InstructionKind::Const(Constant::Boolean(true)),
    ));
    f.blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Branch {
        condition: ValueId(3),
        then_block: BlockId(1),
        else_block: BlockId(2),
    };
    for (id, index) in [(4, 0), (5, 1)] {
        f.blocks.push(block(
            vec![
                value(
                    id,
                    Type::Array(0).reference(false).unwrap(),
                    InstructionKind::Borrow {
                        place: PlaceId(0),
                        field: Path::index(index),
                        mutable: false,
                    },
                ),
                store(1, id),
            ],
            TerminatorKind::Jump(BlockId(3)),
        ));
    }
    f.blocks.push(block(
        vec![
            value(
                6,
                Type::Array(0),
                InstructionKind::ReadRef {
                    reference: PlaceId(1),
                    field: Path::EMPTY,
                },
            ),
            op(InstructionKind::Destroy(PlaceId(0))),
        ],
        TerminatorKind::Return(Some(ValueId(6))),
    ));
    validate(&p).unwrap();
    let mut bad = p.clone();
    bad.functions[0].blocks[3].instructions.swap(0, 1);
    rejects(&bad, "conflicting access");
    let mut bad = p.clone();
    bad.functions[0].blocks[2].instructions.clear();
    rejects(&bad, "uninitialized");
    // Both incoming paths must establish protection before installing a copied value.
    let mut p = copy_owner();
    let f = &mut p.functions[0];
    f.places.push(place(Type::Array(0)));
    f.places[3].kind = PlaceKind::Local;
    f.places[3].name = Some("destination".into());
    f.blocks[0].instructions.truncate(4);
    f.blocks[0].instructions.extend([
        op(InstructionKind::Declare(PlaceId(3))),
        store(3, 1),
        value(
            3,
            Type::Bool,
            InstructionKind::Const(Constant::Boolean(true)),
        ),
    ]);
    f.blocks[0].terminator.as_mut().unwrap().kind = TerminatorKind::Branch {
        condition: ValueId(3),
        then_block: BlockId(1),
        else_block: BlockId(2),
    };
    for _ in 0..2 {
        f.blocks.push(block(
            vec![op(InstructionKind::Protect(PlaceId(3)))],
            TerminatorKind::Jump(BlockId(3)),
        ));
    }
    f.blocks.push(block(
        vec![
            value(
                4,
                Type::Array(0),
                InstructionKind::Field {
                    owner: PlaceId(0),
                    field: Path::index(0),
                },
            ),
            store(3, 4),
        ],
        TerminatorKind::Return(Some(ValueId(4))),
    ));
    validate(&p).unwrap();
    p.functions[0].blocks[2].instructions.clear();
    rejects(&p, "protection");
}

#[test]
fn raw_borrowed_copy_reconstructs_element_capabilities_even_without_payload() {
    use cernic::aggregate::ProjectionPath as Path;
    for mutable in [false, true] {
        let mut p = base(mutable);
        p.structs = vec![point_type()];
        p.arrays = vec![cernic::semantic::ArrayType {
            element: Type::Struct(0),
            length: 0,
        }];
        let array = Type::Array(0);
        let reference = array.reference(mutable).unwrap();
        let f = &mut p.functions[0];
        f.parameters = vec![reference];
        f.result = array;
        f.places = vec![place(reference)];
        f.places[0].mutable = false;
        f.places[0].kind = PlaceKind::Parameter(0);
        f.blocks[0] = block(
            vec![
                value(0, reference, InstructionKind::Parameter(0)),
                store(0, 0),
                value(
                    1,
                    array,
                    InstructionKind::ReadRef {
                        reference: PlaceId(0),
                        field: Path::EMPTY,
                    },
                ),
            ],
            TerminatorKind::Return(Some(ValueId(1))),
        );
        rejects(&p, "non-Copy referent");
        p.structs[0].copy = true;
        validate(&p).unwrap();
        p.functions[0].blocks[0]
            .instructions
            .insert(2, op(InstructionKind::Destroy(PlaceId(0))));
        rejects(&p, "moved-from or destroyed");
    }
    // A repeated opted-in nominal operand is legal; removing opt-in restores unique consumption.
    let mut p = copy_owner();
    p.structs = vec![point_type()];
    p.structs[0].copy = true;
    p.arrays[0].element = Type::Struct(0);
    p.functions[0].blocks[0].instructions.insert(
        1,
        value(
            7,
            Type::Struct(0),
            InstructionKind::Construct {
                nominal: 0,
                fields: vec![ValueId(0), ValueId(0)],
            },
        ),
    );
    p.functions[0].blocks[0].instructions[2].kind = InstructionKind::Array {
        array: 0,
        elements: vec![ValueId(7), ValueId(7)],
    };
    validate(&p).unwrap();
    p.structs[0].copy = false;
    rejects(&p, "consumed twice");
}
