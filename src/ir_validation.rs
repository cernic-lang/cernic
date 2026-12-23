//! Independent validation of raw IR, including a finite must-initialization
//! fixed point. No source AST or lowering assumptions are consulted here.
use crate::aggregate::ProjectionPath;
use crate::{ir::*, semantic::Type};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError(pub String);
impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ValidationError {}
fn require(ok: bool, message: &str) -> Result<(), ValidationError> {
    if ok {
        Ok(())
    } else {
        Err(ValidationError(message.into()))
    }
}

pub fn validate(program: &Program) -> Result<(), ValidationError> {
    let selection_edges =
        program
            .functions
            .iter()
            .flat_map(|f| &f.blocks)
            .try_fold(0usize, |n, b| {
                let n = b.instructions.iter().try_fold(n, |n, i| {
                    n.checked_add(match &i.kind {
                        InstructionKind::EnumBind { bindings, .. } => bindings.len(),
                        _ => 0,
                    })
                })?;
                n.checked_add(match b.terminator.as_ref().map(|t| &t.kind) {
                    Some(TerminatorKind::EnumSwitch { targets, .. }) => targets.len(),
                    _ => 0,
                })
            });
    require(
        selection_edges.is_some_and(|n| n <= crate::enum_resources::MAX_WORK),
        "match selection metadata resource limit exceeded (262144)",
    )?;
    let count = program
        .functions
        .iter()
        .flat_map(|f| &f.blocks)
        .try_fold(0usize, |n, b| n.checked_add(b.instructions.len()))
        .ok_or_else(|| ValidationError("generated IR instruction limit exceeded".into()))?;
    require(
        count <= crate::lowering::MAX_GENERATED_INSTRUCTIONS,
        "generated IR instruction limit exceeded (262144)",
    )?;
    crate::advanced_ir::metadata(program).map_err(ValidationError)?;
    let shapes = crate::aggregate::validate_graph(program.types())
        .map_err(|(id, msg)| ValidationError(format!("aggregate #{id}: {msg}")))?;
    let capabilities = crate::aggregate::Capabilities::derive(program.types())
        .map_err(|(id, msg)| ValidationError(format!("struct #{id}: {msg}")))?;
    crate::static_data::validate(&program.statics, program.types(), &capabilities)
        .map_err(ValidationError)?;
    // Resolve every contract before any body or call is analyzed (also forward calls).
    for f in &program.functions {
        crate::aggregate::validate_signature(&f.parameters, f.result, &shapes, program.types())
            .map_err(|msg| ValidationError(format!("function {}: {msg}", f.name)))?;
        crate::semantic::validate_return_contract(
            &f.parameters,
            f.result,
            f.borrowed_return,
            &program.statics,
            program.types(),
        )
        .map_err(|message| ValidationError(format!("function {}: {message}", f.name)))?;
    }
    let mut type_names = HashSet::new();
    let mut destructors = HashSet::new();
    for (sid, structure) in program.structs.iter().enumerate() {
        if let Some(id) = structure.destructor {
            require(destructors.insert(id), "duplicate destructor association")?;
            let f = program
                .functions
                .get(id)
                .ok_or_else(|| ValidationError("invalid destructor identity".into()))?;
            require(
                f.parameters == [Type::Struct(sid)] && f.result == Type::Unit,
                "invalid destructor signature",
            )?;
            require(
                f.places
                    .iter()
                    .filter(|p| p.kind == PlaceKind::Receiver)
                    .count()
                    == 1,
                "destructor requires restricted receiver",
            )?;
        }
        require(type_names.insert(&structure.name), "duplicate nominal type")?;
        require(
            structure.variants.is_some() || !structure.fields.is_empty(),
            "empty struct",
        )?;
        let mut fields = HashSet::new();
        for (name, ty) in &structure.fields {
            require(fields.insert(name), "duplicate field")?;
            require(ty.referent().is_none(), "unsupported aggregate field type")?;
        }
    }
    let mut names: HashSet<_> = program.statics.iter().map(|s| &s.name).collect();
    for (id, function) in program.functions.iter().enumerate() {
        require(
            destructors.contains(&id)
                || function
                    .places
                    .iter()
                    .all(|p| p.kind != PlaceKind::Receiver),
            "receiver outside destructor",
        )?;
        require(names.insert(&function.name), "duplicate function name")?;
        validate_function(program, function, &capabilities)
            .map_err(|e| ValidationError(format!("function #{id} ({}): {e}", function.name)))?;
    }
    crate::enum_resources::validate(program, &shapes, &capabilities)
        .map_err(|(_, e)| ValidationError(e))?;
    Ok(())
}
fn validate_function(
    program: &Program,
    f: &Function,
    capabilities: &crate::aggregate::Capabilities,
) -> Result<(), ValidationError> {
    let mut pattern_work = crate::patterns::Budget::default();
    require(f.entry.0 < f.blocks.len(), "invalid entry block")?;
    for ty in f.parameters.iter().chain(std::iter::once(&f.result)) {
        require(
            program.types().valid(*ty),
            "invalid nominal type or array identity",
        )?;
    }
    require(!f.scopes.is_empty(), "missing function scope")?;
    for (id, scope) in f.scopes.iter().enumerate() {
        require(
            if id == 0 {
                scope.parent.is_none()
            } else {
                scope.parent.is_some_and(|p| p < id)
            },
            "invalid lexical scope parent",
        )?;
        require(scope.span.start <= scope.span.end, "invalid scope span")?;
    }
    let mut parameter_places = HashSet::new();
    for place in &f.places {
        if let Type::EnumObservation(n) = place.ty {
            require(
                place.kind == PlaceKind::Internal && program.types().valid(Type::Enum(n)),
                "invalid place type or exposed enum observation",
            )?;
        } else {
            require(
                program.types().valid(place.ty),
                "invalid nominal type or array identity",
            )?;
        }
        require(place.scope < f.scopes.len(), "invalid place scope")?;
        if let PlaceKind::Parameter(i) = place.kind {
            require(
                f.parameters.get(i) == Some(&place.ty),
                "parameter place type/index mismatch",
            )?;
            require(parameter_places.insert(i), "duplicate parameter place")?;
            require(
                !place.mutable && place.scope == 0,
                "invalid parameter place metadata",
            )?;
        }
        if place.kind == PlaceKind::Receiver {
            require(
                f.parameters == [place.ty] && !place.mutable && place.scope == 0,
                "invalid receiver metadata",
            )?;
            require(
                parameter_places.insert(0),
                "duplicate receiver/parameter place",
            )?;
        }
        if place.kind == PlaceKind::Internal {
            require(
                place.name.is_none(),
                "internal place exposes a source binding",
            )?;
        }
    }
    require(
        parameter_places.len() == f.parameters.len(),
        "missing parameter place",
    )?;
    require(
        f.accesses.len() <= crate::lowering::MAX_GENERATED_INSTRUCTIONS,
        "checked access plan resource limit exceeded",
    )?;
    for plan in &f.accesses {
        plan.shape(f, program.types()).map_err(ValidationError)?;
    }
    let mut all_values = HashSet::new();
    let mut parameters = HashSet::new();
    for (bid, block) in f.blocks.iter().enumerate() {
        let mut values: HashMap<ValueId, Type> = HashMap::new();
        let mut consumed = HashSet::new();
        for instruction in &block.instructions {
            require(
                instruction.scope < f.scopes.len(),
                "invalid instruction scope",
            )?;
            require(
                instruction.span.start <= instruction.span.end,
                "invalid instruction span",
            )?;
            let value_type = |v: ValueId| {
                values.get(&v).copied().ok_or_else(|| ValidationError(format!("bb{bid}: temporary %{} is undefined, used before definition, or belongs to another block", v.0)))
            };
            let place_type = |p: PlaceId| {
                f.places
                    .get(p.0)
                    .map(|p| p.ty)
                    .ok_or_else(|| ValidationError("invalid place reference".into()))
            };
            let result = instruction.result.map(|r| r.ty);
            let expected = match &instruction.kind {
                InstructionKind::MatchCapture(c) => {
                    let selected =
                        crate::advanced_ir::source_type(f, &c.source, program.types(), &value_type)
                            .map_err(ValidationError)?;
                    require(
                        selected == c.ty
                            && program.types().valid(c.ty)
                            && c.ty.referent().is_none(),
                        "invalid match capture type",
                    )?;
                    require(
                        (c.mode == crate::patterns::Mode::Consume)
                            == matches!(c.source, crate::enums::ObservationSource::Value(_)),
                        "owned capture requires complete ownership transfer",
                    )?;
                    crate::advanced_ir::mutable_source(f, c).map_err(ValidationError)?;
                    None
                }
                InstructionKind::MatchProbe { capture, candidate } => {
                    crate::advanced_ir::candidate(f, *capture, *candidate)
                        .map_err(ValidationError)?;
                    Some(Type::Bool)
                }
                InstructionKind::MatchGuard {
                    capture,
                    candidate,
                    condition,
                } => {
                    crate::advanced_ir::candidate(f, *capture, *candidate)
                        .map_err(ValidationError)?;
                    require(
                        value_type(*condition)? == Type::Bool,
                        "match guard requires bool",
                    )?;
                    None
                }
                InstructionKind::MatchBind {
                    capture,
                    candidate,
                    tentative,
                    bindings,
                } => {
                    crate::advanced_ir::binding_types(
                        f,
                        *capture,
                        *candidate,
                        *tentative,
                        bindings,
                        program.types(),
                        (capabilities, &mut pattern_work),
                    )
                    .map_err(ValidationError)?;
                    None
                }
                InstructionKind::MatchFail(c) => {
                    crate::advanced_ir::capture(f, *c).map_err(ValidationError)?;
                    None
                }
                InstructionKind::EnumConstruct { variant, fields } => {
                    let declaration = variant.declaration(program.types()).ok_or_else(|| {
                        ValidationError("invalid enum variant construction".into())
                    })?;
                    require(
                        fields.len() == declaration.fields.len(),
                        "incorrect enum payload arity",
                    )?;
                    for (value, (_, ty)) in fields.iter().zip(&declaration.fields) {
                        require(
                            value_type(*value)? == *ty,
                            "enum payload initializer type mismatch",
                        )?;
                    }
                    Some(Type::Enum(variant.nominal))
                }
                InstructionKind::EnumBind { .. } => None,
                InstructionKind::EnumObserve(source)
                | InstructionKind::EnumSelect { source, .. } => {
                    use crate::enums::ObservationSource as S;
                    let selected = match **source {
                        S::Value(v) => value_type(v)?,
                        S::Place { place, field } => crate::semantic::projected_type(
                            place_type(place)?,
                            field,
                            program.types(),
                        )
                        .map_err(|s| ValidationError(s.into()))?,
                        S::Reference { reference, field } => {
                            let ty = place_type(reference)?.referent().ok_or_else(|| {
                                ValidationError(
                                    "enum observation requires reference descriptor".into(),
                                )
                            })?;
                            crate::semantic::projected_type(ty, field, program.types())
                                .map_err(|s| ValidationError(s.into()))?
                        }
                        S::Indexed(id) => {
                            f.accesses
                                .get(id.0)
                                .ok_or_else(|| {
                                    ValidationError("invalid indexed observation identity".into())
                                })?
                                .shape(f, program.types())
                                .map_err(ValidationError)?
                                .0
                        }
                    };
                    let Type::Enum(n) = selected else {
                        return Err(ValidationError("observation requires an enum value".into()));
                    };
                    require(
                        program.types().valid(selected),
                        "invalid enum observation identity",
                    )?;
                    if let InstructionKind::EnumSelect { consuming, .. } = instruction.kind {
                        require(
                            !consuming || matches!(**source, S::Value(_)),
                            "consuming selection requires transferred value",
                        )?;
                        require(
                            consuming || !matches!(**source, S::Value(_)),
                            "fresh enum value requires consuming selection",
                        )?;
                        Some(Type::EnumSelection(n, consuming))
                    } else {
                        require(
                            !program.types().has_payload(selected),
                            "payload enum equality observation is unsupported",
                        )?;
                        Some(Type::EnumObservation(n))
                    }
                }
                InstructionKind::BeginIndexed(id)
                | InstructionKind::ReadIndexed(id)
                | InstructionKind::ProtectIndexed(id)
                | InstructionKind::WriteIndexed { access: id, .. }
                | InstructionKind::CheckIndex { access: id, .. } => {
                    let plan = f
                        .accesses
                        .get(id.0)
                        .ok_or_else(|| ValidationError("invalid indexed access identity".into()))?;
                    let (selected, arrays) =
                        plan.shape(f, program.types()).map_err(ValidationError)?;
                    let root = &f.places[plan.root.0];
                    match instruction.kind {
                        InstructionKind::CheckIndex { step, value, .. } => {
                            require(step < arrays.len(), "invalid indexed bounds step")?;
                            require(
                                value_type(value)?.is_integer(),
                                "runtime array index requires an integer",
                            )?;
                            None
                        }
                        InstructionKind::ReadIndexed(_) => {
                            require(
                                capabilities.get(selected).copy,
                                "runtime-indexed extraction requires Copy",
                            )?;
                            require(
                                root.kind != PlaceKind::Receiver
                                    || (!selected.is_aggregate()
                                        && !matches!(selected, Type::Enum(_))),
                                "restricted receiver indexed extraction",
                            )?;
                            Some(selected)
                        }
                        InstructionKind::ProtectIndexed(_)
                        | InstructionKind::WriteIndexed { .. } => {
                            require(
                                root.kind != PlaceKind::Receiver
                                    && match root.ty {
                                        Type::Reference { mutable, .. } => mutable,
                                        _ => root.mutable,
                                    },
                                "indexed write requires mutable owner or exclusive reference",
                            )?;
                            require(
                                !selected.is_aggregate()
                                    && !matches!(selected, Type::Enum(_))
                                    && selected.referent().is_none(),
                                "indexed assignment requires primitive subobject",
                            )?;
                            if let InstructionKind::WriteIndexed { value, .. } = instruction.kind {
                                require(
                                    value_type(value)? == selected,
                                    "indexed write type mismatch",
                                )?;
                            }
                            None
                        }
                        _ => None,
                    }
                }
                InstructionKind::StaticRef { storage, field } => {
                    let s = program.statics.get(storage.0).ok_or_else(|| {
                        ValidationError("invalid static-reference identity".into())
                    })?;
                    let ty = crate::semantic::projected_type(s.ty, *field, program.types())
                        .map_err(|e| ValidationError(e.into()))?;
                    ty.reference(false)
                }
                InstructionKind::Length(p) => {
                    let ty = place_type(*p)?;
                    require(
                        matches!(ty.referent().unwrap_or(ty), Type::Array(_)),
                        "length requires an array binding",
                    )?;
                    require(
                        matches!(
                            f.places[p.0].kind,
                            PlaceKind::Local | PlaceKind::Parameter(_)
                        ),
                        "length requires a named binding",
                    )?;
                    Some(Type::U64)
                }
                InstructionKind::Array { array, elements } => {
                    let a = program
                        .arrays
                        .get(*array)
                        .ok_or_else(|| ValidationError("invalid array identity".into()))?;
                    require(
                        elements.len() == a.length,
                        "array initializer count mismatch",
                    )?;
                    for value in elements {
                        require(
                            value_type(*value)? == a.element,
                            "array initializer type mismatch",
                        )?;
                    }
                    Some(Type::Array(*array))
                }

                InstructionKind::Borrow {
                    field,
                    place,
                    mutable,
                } => {
                    let ty = place_type(*place)?;
                    require(
                        f.places[place.0].kind != PlaceKind::Receiver,
                        "cannot borrow destructor receiver",
                    )?;
                    require(
                        !*mutable || f.places[place.0].mutable,
                        "exclusive borrow requires mutable owner",
                    )?;
                    Some(
                        crate::semantic::projected_type(ty, *field, program.types())
                            .map_err(|e| ValidationError(e.into()))?
                            .reference(*mutable)
                            .ok_or_else(|| {
                                ValidationError("cannot borrow reference descriptor storage".into())
                            })?,
                    )
                }
                InstructionKind::Reborrow {
                    field,
                    parent,
                    mutable,
                } => {
                    let Type::Reference {
                        mutable: permission,
                        to,
                    } = place_type(*parent)?
                    else {
                        return Err(ValidationError("reborrow requires reference".into()));
                    };
                    require(
                        !*mutable || permission,
                        "cannot derive exclusive access from shared reference",
                    )?;
                    crate::semantic::projected_type(to.ty(), *field, program.types())
                        .map_err(|e| ValidationError(e.into()))?
                        .reference(*mutable)
                }
                InstructionKind::ReadRef { reference, field } => Some(reference_target(
                    program,
                    capabilities,
                    place_type(*reference)?,
                    *field,
                    false,
                )?),
                InstructionKind::ProtectField { place, field }
                | InstructionKind::WriteField {
                    owner: place,
                    field,
                    ..
                } => {
                    require(
                        f.places
                            .get(place.0)
                            .is_some_and(|p| p.mutable && p.kind != PlaceKind::Receiver),
                        "direct field write requires mutable owner",
                    )?;
                    let ty = crate::semantic::projected_type(
                        place_type(*place)?,
                        *field,
                        program.types(),
                    )
                    .map_err(|e| ValidationError(e.into()))?;
                    require(
                        !field.is_empty()
                            && !matches!(
                                ty,
                                Type::Struct(_)
                                    | Type::Enum(_)
                                    | Type::EnumObservation(_)
                                    | Type::Array(_)
                                    | Type::Reference { .. }
                            ),
                        "aggregate-field replacement is unsupported",
                    )?;
                    if let InstructionKind::WriteField { value, .. } = instruction.kind {
                        require(value_type(value)? == ty, "field write type mismatch")?;
                    }
                    None
                }
                InstructionKind::ProtectRefField { reference, field } => {
                    reference_target(program, capabilities, place_type(*reference)?, *field, true)?;
                    None
                }
                InstructionKind::ProtectRef(p) => {
                    require(
                        matches!(place_type(*p)?, Type::Reference { mutable: true, .. }),
                        "borrowed mutation requires exclusive reference",
                    )?;
                    None
                }
                InstructionKind::WriteRef {
                    reference,
                    field,
                    value,
                } => {
                    require(
                        reference_target(
                            program,
                            capabilities,
                            place_type(*reference)?,
                            *field,
                            true,
                        )? == value_type(*value)?,
                        "borrowed write type mismatch",
                    )?;
                    None
                }
                InstructionKind::EndExpression => {
                    require(
                        values
                            .iter()
                            .all(|(v, t)| capabilities.get(*t).copy || consumed.contains(v)),
                        "outstanding owned intermediate at full-expression boundary",
                    )?;
                    None
                }
                InstructionKind::Receiver(p) => {
                    place_type(*p)?;
                    require(
                        f.places[p.0].kind == PlaceKind::Receiver && bid == f.entry.0,
                        "invalid receiver initialization",
                    )?;
                    require(parameters.insert(0), "duplicate receiver initialization")?;
                    None
                }
                InstructionKind::Destroy(p)
                | InstructionKind::Cleanup(p)
                | InstructionKind::CleanupIf(p) => {
                    place_type(*p)?;
                    require(
                        f.places[p.0].kind != PlaceKind::Receiver,
                        "cannot destroy restricted receiver",
                    )?;
                    None
                }
                #[cfg(test)]
                InstructionKind::Trace(v) => {
                    require(value_type(*v)? == Type::I32, "trace requires i32")?;
                    None
                }
                InstructionKind::Declare(p) => {
                    place_type(*p)?;
                    require(
                        f.places[p.0].kind == PlaceKind::Local,
                        "declaration requires local place",
                    )?;
                    None
                }
                InstructionKind::EnterScope(scope) | InstructionKind::ExitScope(scope) => {
                    require(
                        *scope > 0 && *scope == instruction.scope,
                        "invalid scope entry",
                    )?;
                    if matches!(instruction.kind, InstructionKind::ExitScope(_)) {
                        let outgoing = block.terminator.as_ref().and_then(|t| match t.kind {
                            TerminatorKind::Return(v) => v,
                            _ => None,
                        });
                        require(
                            values.iter().all(|(v, t)| {
                                capabilities.get(*t).copy
                                    || consumed.contains(v)
                                    || outgoing == Some(*v)
                            }),
                            "outstanding owned intermediate at scope exit",
                        )?;
                    }
                    None
                }
                InstructionKind::Parameter(i) => {
                    require(
                        !f.places.iter().any(|p| p.kind == PlaceKind::Receiver),
                        "receiver is not an owned parameter",
                    )?;
                    require(bid == f.entry.0, "parameter value outside entry block")?;
                    require(parameters.insert(*i), "duplicate incoming parameter value")?;
                    Some(
                        *f.parameters
                            .get(*i)
                            .ok_or_else(|| ValidationError("invalid parameter index".into()))?,
                    )
                }
                InstructionKind::Const(constant) => {
                    let ty =
                        result.ok_or_else(|| ValidationError("constant has no result".into()))?;
                    let valid = match (*constant, ty) {
                        (Constant::Enum(v), Type::Enum(n)) => {
                            v.nominal == n
                                && v.declaration(program.types())
                                    .is_some_and(|d| d.fields.is_empty())
                        }
                        (Constant::Integer(n), ty) => ty.integer().is_some_and(|i| i.contains(n)),
                        (Constant::Boolean(_), Type::Bool) | (Constant::Unit, Type::Unit) => true,
                        _ => false,
                    };
                    require(valid, "constant is not representable in its declared type")?;
                    Some(ty)
                }
                InstructionKind::Load(p) => {
                    let ty = place_type(*p)?;
                    require(capabilities.get(ty).copy, "cannot copy non-Copy owner")?;
                    Some(ty)
                }
                InstructionKind::Move(p) => {
                    let ty = place_type(*p)?;
                    require(
                        f.places[p.0].kind != PlaceKind::Receiver,
                        "cannot move restricted receiver",
                    )?;
                    Some(ty)
                }
                InstructionKind::Protect(p) => {
                    place_type(*p)?;
                    None
                }
                InstructionKind::Construct { nominal, fields } => {
                    let structure = program
                        .structs
                        .get(*nominal)
                        .ok_or_else(|| ValidationError("invalid nominal type".into()))?;
                    require(
                        structure.variants.is_none(),
                        "struct construction cannot fabricate an enum",
                    )?;
                    require(
                        fields.len() == structure.fields.len(),
                        "incomplete aggregate construction",
                    )?;
                    for (v, (_, ty)) in fields.iter().zip(&structure.fields) {
                        require(value_type(*v)? == *ty, "field initializer type mismatch")?;
                    }
                    Some(Type::Struct(*nominal))
                }
                InstructionKind::Field { owner, field } => {
                    let ty = crate::semantic::projected_type(
                        place_type(*owner)?,
                        *field,
                        program.types(),
                    )
                    .map_err(|e| ValidationError(e.into()))?;
                    require(
                        !field.is_empty() && capabilities.get(ty).copy,
                        "non-Copy aggregate field extraction is unsupported",
                    )?;
                    require(
                        f.places[owner.0].kind != PlaceKind::Receiver
                            || (!ty.is_aggregate() && !matches!(ty, Type::Enum(_))),
                        "restricted receiver permits only primitive field inspection",
                    )?;
                    Some(ty)
                }
                InstructionKind::Store { place, value }
                | InstructionKind::Initialize { place, value }
                | InstructionKind::Replace { place, value, .. } => {
                    require(
                        f.places
                            .get(place.0)
                            .is_none_or(|p| p.kind != PlaceKind::Receiver),
                        "cannot store to restricted receiver",
                    )?;
                    require(
                        place_type(*place)? == value_type(*value)?,
                        "store type mismatch",
                    )?;
                    None
                }
                InstructionKind::Convert {
                    value, destination, ..
                } => {
                    require(
                        value_type(*value)?.is_integer(),
                        "conversion requires an integer operand",
                    )?;
                    require(
                        destination.is_integer(),
                        "conversion requires an integer destination",
                    )?;
                    Some(*destination)
                }
                InstructionKind::Widen(v) => {
                    let from = value_type(*v)?;
                    let to = result.ok_or_else(|| ValidationError("widen has no result".into()))?;
                    require(from.widens_to(to), "invalid widening conversion")?;
                    Some(to)
                }
                InstructionKind::Unary { op, value } => {
                    let ty = value_type(*value)?;
                    require(
                        match op {
                            UnaryOp::Complement => ty.is_integer(),
                            UnaryOp::Not => ty == Type::Bool,
                            UnaryOp::Neg => ty.signed(),
                        },
                        "invalid unary operand type",
                    )?;
                    Some(ty)
                }
                InstructionKind::Binary {
                    op: BinaryOp::ShiftLeft | BinaryOp::ShiftRight,
                    left,
                    right,
                } => {
                    let ty = value_type(*left)?;
                    require(ty.is_integer(), "shift left operand must be an integer")?;
                    require(
                        value_type(*right)?.is_integer(),
                        "shift count must be an integer",
                    )?;
                    Some(ty)
                }
                InstructionKind::Binary { op, left, right } => {
                    let ty = value_type(*left)?;
                    require(ty == value_type(*right)?, "binary operand type mismatch")?;
                    let equality = matches!(op, BinaryOp::Eq | BinaryOp::Ne);
                    require(
                        ty.is_integer()
                            || (equality && matches!(ty, Type::Bool | Type::EnumObservation(_))),
                        "invalid binary operand type",
                    )?;
                    Some(
                        if matches!(
                            op,
                            BinaryOp::BitAnd
                                | BinaryOp::BitOr
                                | BinaryOp::BitXor
                                | BinaryOp::Add
                                | BinaryOp::Sub
                                | BinaryOp::Mul
                                | BinaryOp::Div
                                | BinaryOp::Rem
                        ) {
                            ty
                        } else {
                            Type::Bool
                        },
                    )
                }
                InstructionKind::Call {
                    function,
                    arguments,
                } => {
                    let callee = program
                        .functions
                        .get(function.0)
                        .ok_or_else(|| ValidationError("invalid function reference".into()))?;
                    require(
                        !program
                            .structs
                            .iter()
                            .any(|s| s.destructor == Some(function.0)),
                        "destructor is not an ordinary callable function",
                    )?;
                    require(
                        arguments.len() == callee.parameters.len(),
                        "call argument count mismatch",
                    )?;
                    for (arg, ty) in arguments.iter().zip(&callee.parameters) {
                        require(value_type(*arg)? == *ty, "call argument type mismatch")?;
                    }
                    Some(callee.result)
                }
            };
            require(
                result == expected,
                "instruction result type/presence mismatch",
            )?;
            let operands: Vec<ValueId> = match &instruction.kind {
                InstructionKind::MatchCapture(c) => match c.source {
                    crate::enums::ObservationSource::Value(v) => vec![v],
                    _ => vec![],
                },
                InstructionKind::EnumObserve(source)
                | InstructionKind::EnumSelect { source, .. } => match **source {
                    crate::enums::ObservationSource::Value(v) => vec![v],
                    _ => vec![],
                },
                InstructionKind::Store { value, .. }
                | InstructionKind::Initialize { value, .. }
                | InstructionKind::Replace { value, .. } => vec![*value],
                InstructionKind::Call { arguments, .. } => arguments.clone(),
                InstructionKind::Construct { fields, .. }
                | InstructionKind::EnumConstruct { fields, .. } => fields.clone(),
                InstructionKind::Array { elements, .. } => elements.clone(),
                _ => vec![],
            };
            for operand in operands {
                if !capabilities.get(value_type(operand)?).copy {
                    require(consumed.insert(operand), "owned temporary consumed twice")?;
                }
            }
            if let Some(value) = instruction.result {
                require(all_values.insert(value.id), "duplicate temporary identity")?;
                values.insert(value.id, value.ty);
            }
        }
        let term = block
            .terminator
            .as_ref()
            .ok_or_else(|| ValidationError(format!("bb{bid}: missing terminator")))?;
        require(term.scope < f.scopes.len(), "invalid terminator scope")?;
        require(term.span.start <= term.span.end, "invalid terminator span")?;
        let value_type = |v: ValueId| {
            values.get(&v).copied().ok_or_else(|| {
                ValidationError("terminator uses undefined or cross-block temporary".into())
            })
        };
        match term.kind {
            TerminatorKind::EnumSwitch { selection, .. } => require(
                matches!(value_type(selection)?, Type::EnumSelection(..)),
                "switch requires enum selection",
            )?,
            TerminatorKind::Return(value) => {
                let ty = if let Some(v) = value {
                    value_type(v)?
                } else {
                    Type::Unit
                };
                require(ty == f.result, "return type mismatch")?;
                if let Some(v) = value
                    && !capabilities.get(ty).copy
                {
                    require(consumed.insert(v), "owned temporary consumed twice")?;
                }
            }
            TerminatorKind::Branch { condition, .. } => require(
                value_type(condition)? == Type::Bool,
                "branch condition must be bool",
            )?,
            TerminatorKind::Jump(_) => {}
        }
        for (value, ty) in &values {
            if !capabilities.get(*ty).copy {
                require(
                    consumed.contains(value),
                    "owned temporary has no transfer or destruction",
                )?;
            }
        }
        for successor in term.kind.successors() {
            require(successor.0 < f.blocks.len(), "invalid successor block")?;
            // ABI inputs belong to one invocation, not to a repeatable CFG
            // iteration. Check every edge, including unreachable predecessors.
            require(
                successor != f.entry,
                "entry block cannot have CFG predecessors",
            )?;
        }
    }
    require(
        parameters.len() == f.parameters.len(),
        "missing incoming parameter value",
    )?;
    crate::advanced_ir::validate(f, program.types(), capabilities).map_err(ValidationError)?;
    crate::match_ir::validate(f, program.types(), capabilities).map_err(ValidationError)?;
    crate::indexed::validate(f, program.types()).map_err(ValidationError)?;
    let facts = crate::binding_analysis::analyze(f, Some(capabilities))
        .map_err(|d| ValidationError(d.message))?;
    crate::loan_analysis::analyze(program, f, &facts, capabilities)
        .map_err(|d| ValidationError(d.message))
}

fn reference_target(
    program: &Program,
    capabilities: &crate::aggregate::Capabilities,
    ty: Type,
    field: ProjectionPath,
    write: bool,
) -> Result<Type, ValidationError> {
    let Type::Reference { mutable, to } = ty else {
        return Err(ValidationError(
            "dereference requires reference type".into(),
        ));
    };
    require(!write || mutable, "cannot mutate through shared reference")?;
    let ty = crate::semantic::projected_type(to.ty(), field, program.types())
        .map_err(|e| ValidationError(e.into()))?;
    require(
        if write {
            !ty.is_aggregate() && !matches!(ty, Type::Enum(_))
        } else {
            capabilities.get(ty).copy
        },
        if write {
            "whole-aggregate dereference access is unsupported"
        } else {
            "cannot copy non-Copy referent"
        },
    )?;
    Ok(ty)
}
