//! Finite forward reference provenance and backward value liveness. Neither
//! analysis uses machine addresses or assumes a static loan is a dynamic epoch.
use crate::{
    binding_analysis,
    diagnostics::{Diagnostic, Phase},
    ir::*,
    semantic::Type,
    source::Span,
};
use std::collections::{BTreeMap, BTreeSet};
type Set = BTreeSet<usize>;
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Place(usize),
    Value(usize),
}
type Live = BTreeSet<Key>;
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Origin {
    Place(usize),
    Parameter(usize),
}
struct Loan {
    mutable: bool,
    origin: Option<Origin>,
    parents: Set,
    parent_place: Option<usize>,
    span: Span,
}
fn error(span: Span, text: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Phase::Semantic, span, text)
}
fn within(f: &Function, place: usize, scope: usize) -> bool {
    let mut current = Some(f.places[place].scope);
    while let Some(s) = current {
        if s == scope {
            return true;
        }
        current = f.scopes[s].parent;
    }
    false
}
fn reference(f: &Function, p: PlaceId) -> bool {
    f.places[p.0].ty.referent().is_some()
}

fn returned_reference(f: &Function, block: &BasicBlock) -> Option<ValueId> {
    match block.terminator.as_ref().unwrap().kind {
        TerminatorKind::Return(value) if f.result.referent().is_some() => value,
        _ => None,
    }
}

fn validate_outgoing(
    f: &Function,
    ids: &Set,
    loans: &BTreeMap<usize, Loan>,
    span: Span,
) -> Result<(), Diagnostic> {
    let contract = f
        .borrowed_return
        .ok_or_else(|| error(span, "borrowed return requires an explicit origin contract"))?;
    let required = BTreeSet::from([Origin::Parameter(contract.origin_parameter)]);
    if ids.is_empty() || ids.iter().any(|id| origins(*id, loans) != required) {
        let actual: BTreeSet<_> = ids.iter().flat_map(|id| origins(*id, loans)).collect();
        let describe = |origin| match origin {
            Origin::Parameter(p) => {
                let name = f
                    .places
                    .iter()
                    .find(|place| place.kind == PlaceKind::Parameter(p))
                    .and_then(|place| place.name.as_deref())
                    .unwrap_or("unnamed");
                format!("parameter #{p} ('{name}')")
            }
            Origin::Place(p) => format!(
                "local place #{p} ('{}')",
                f.places[p].name.as_deref().unwrap_or("internal")
            ),
        };
        let actual = if actual.is_empty() {
            "unknown origin".into()
        } else {
            actual
                .into_iter()
                .map(describe)
                .collect::<Vec<_>>()
                .join(", ")
        };
        return Err(error(
            span,
            format!(
                "borrowed return must derive exclusively from declared origin {}; returned {} derives from {actual}",
                describe(Origin::Parameter(contract.origin_parameter)),
                f.result,
            ),
        ));
    }
    Ok(())
}

fn backwards(f: &Function, i: &Instruction, live: &mut Live) {
    if let Some(v) = i.result {
        live.remove(&Key::Value(v.id.0));
    }
    match i.kind {
        InstructionKind::Store { place, value }
        | InstructionKind::Initialize { place, value }
        | InstructionKind::Replace { place, value, .. }
            if reference(f, place) =>
        {
            live.remove(&Key::Place(place.0));
            live.insert(Key::Value(value.0));
        }
        InstructionKind::Move(p) | InstructionKind::Load(p) | InstructionKind::Destroy(p)
            if reference(f, p) =>
        {
            live.insert(Key::Place(p.0));
        }
        InstructionKind::ReadRef { reference, .. }
        | InstructionKind::WriteRef { reference, .. }
        | InstructionKind::ProtectRef(reference)
        | InstructionKind::Reborrow {
            parent: reference, ..
        } => {
            live.insert(Key::Place(reference.0));
        }
        InstructionKind::Declare(p) => {
            live.remove(&Key::Place(p.0));
        }
        InstructionKind::EnterScope(s) | InstructionKind::ExitScope(s) => {
            live.retain(|key| !matches!(key, Key::Place(p) if within(f, *p, s)));
        }
        InstructionKind::Call { ref arguments, .. } => {
            live.extend(arguments.iter().map(|v| Key::Value(v.0)));
        }
        _ => {}
    }
}
fn forward(
    program: &Program,
    f: &Function,
    i: &Instruction,
    places: &mut [Set],
    values: &mut BTreeMap<usize, Set>,
    loans: &mut BTreeMap<usize, Loan>,
) -> bool {
    let mut changed = false;
    let result = match i.kind {
        InstructionKind::Borrow { .. } | InstructionKind::Parameter(_)
            if i.result.is_some_and(|v| v.ty.referent().is_some()) =>
        {
            Set::from([i.result.unwrap().id.0])
        }
        InstructionKind::Reborrow { parent, .. } => {
            let id = i.result.unwrap().id.0;
            let loan = loans.get_mut(&id).unwrap();
            let before = loan.parents.len();
            loan.parents.extend(&places[parent.0]);
            changed = loan.parents.len() != before;
            Set::from([id])
        }
        InstructionKind::Load(p) | InstructionKind::Move(p) => places[p.0].clone(),
        InstructionKind::Call {
            function,
            ref arguments,
        } => {
            if let Some(contract) = program.functions[function.0].borrowed_return {
                let input = values
                    .get(&arguments[contract.origin_parameter].0)
                    .cloned()
                    .unwrap_or_default();
                let id = i.result.unwrap().id.0;
                if let Some(loan) = loans.get_mut(&id) {
                    // Explicit attenuation in the callee creates a shared view
                    // retaining the transferred exclusive capability as ancestor.
                    let before = loan.parents.len();
                    loan.parents.extend(input);
                    changed = loan.parents.len() != before;
                    Set::from([id])
                } else {
                    // Equal capabilities transfer/copy the argument's identity.
                    // No call-site identity or callee-local descriptor escapes.
                    input
                }
            } else {
                Set::new()
            }
        }
        _ => Set::new(),
    };
    match i.kind {
        InstructionKind::Store { place, value }
        | InstructionKind::Initialize { place, value }
        | InstructionKind::Replace { place, value, .. } => {
            places[place.0] = values.get(&value.0).cloned().unwrap_or_default()
        }
        InstructionKind::Declare(p)
        | InstructionKind::Move(p)
        | InstructionKind::Destroy(p)
        | InstructionKind::Cleanup(p)
        | InstructionKind::CleanupIf(p) => places[p.0].clear(),
        InstructionKind::EnterScope(s) | InstructionKind::ExitScope(s) => {
            for (p, set) in places.iter_mut().enumerate() {
                if within(f, p, s) {
                    set.clear();
                }
            }
        }
        _ => {}
    }
    if let Some(v) = i.result {
        values.insert(v.id.0, result);
    }
    changed
}
fn lineage(id: usize, loans: &BTreeMap<usize, Loan>) -> Set {
    let mut result = Set::new();
    let mut pending = vec![id];
    while let Some(id) = pending.pop() {
        if result.insert(id) {
            pending.extend(&loans[&id].parents);
        }
    }
    result
}
fn origins(id: usize, loans: &BTreeMap<usize, Loan>) -> BTreeSet<Origin> {
    lineage(id, loans)
        .iter()
        .filter_map(|id| loans[id].origin)
        .collect()
}
fn active(live: &Live, places: &[Set], values: &BTreeMap<usize, Set>) -> Set {
    live.iter()
        .flat_map(|key| match key {
            Key::Place(p) => places[*p].clone(),
            Key::Value(v) => values.get(v).cloned().unwrap_or_default(),
        })
        .collect()
}
fn conflict(span: Span, id: usize, loans: &BTreeMap<usize, Loan>) -> Diagnostic {
    let loan = &loans[&id];
    error(
        span,
        format!(
            "conflicting access: origin remains {}-borrowed by loan at {}..{} because a reference or descendant is still needed",
            if loan.mutable {
                "exclusively"
            } else {
                "shared"
            },
            loan.span.start,
            loan.span.end
        ),
    )
}
fn owner_access(
    p: usize,
    write: bool,
    active: &Set,
    loans: &BTreeMap<usize, Loan>,
    span: Span,
) -> Result<(), Diagnostic> {
    for id in active {
        if origins(*id, loans).contains(&Origin::Place(p)) && (write || loans[id].mutable) {
            return Err(conflict(span, *id, loans));
        }
    }
    Ok(())
}
fn reference_access(
    access: &Set,
    write: bool,
    active: &Set,
    loans: &BTreeMap<usize, Loan>,
    span: Span,
) -> Result<(), Diagnostic> {
    if access.is_empty() {
        return Err(error(span, "reference has no authorized origin"));
    }
    for id in access {
        let ancestors = lineage(*id, loans);
        let origin = origins(*id, loans);
        if origin.is_empty() {
            return Err(error(span, "reference has no authorized origin"));
        }
        for other in active {
            if access.contains(other) || ancestors.contains(other) {
                continue;
            }
            if !origin.is_disjoint(&origins(*other, loans)) && (write || loans[other].mutable) {
                return Err(conflict(span, *other, loans));
            }
        }
    }
    Ok(())
}
fn end_descriptor(
    p: usize,
    active: &Set,
    loans: &BTreeMap<usize, Loan>,
    span: Span,
) -> Result<(), Diagnostic> {
    for id in active {
        if lineage(*id, loans)
            .iter()
            .any(|id| loans[id].parent_place == Some(p))
        {
            return Err(error(
                span,
                "conservative restriction: cannot end, move or reassign a parent reference with a live descendant",
            ));
        }
    }
    Ok(())
}

pub(crate) fn analyze(
    program: &Program,
    f: &Function,
    facts: &binding_analysis::Analysis,
) -> Result<(), Diagnostic> {
    let mut loans = BTreeMap::new();
    for (bid, block) in f.blocks.iter().enumerate() {
        if !facts.reachable[bid] {
            continue;
        }
        for i in &block.instructions {
            let loan = match i.kind {
                InstructionKind::Borrow { place, mutable } => Some(Loan {
                    mutable,
                    origin: Some(Origin::Place(place.0)),
                    parents: Set::new(),
                    parent_place: None,
                    span: i.span,
                }),
                InstructionKind::Reborrow { parent, mutable } => Some(Loan {
                    mutable,
                    origin: None,
                    parents: Set::new(),
                    parent_place: Some(parent.0),
                    span: i.span,
                }),
                InstructionKind::Parameter(p) => match i.result.map(|v| v.ty) {
                    Some(Type::Reference { mutable, .. }) => Some(Loan {
                        mutable,
                        origin: Some(Origin::Parameter(p)),
                        parents: Set::new(),
                        parent_place: None,
                        span: i.span,
                    }),
                    _ => None,
                },
                InstructionKind::Call { function, .. } => {
                    let callee = &program.functions[function.0];
                    callee
                        .borrowed_return
                        .filter(|c| callee.result != callee.parameters[c.origin_parameter])
                        .map(|_| Loan {
                            mutable: false,
                            origin: None,
                            parents: Set::new(),
                            parent_place: None,
                            span: i.span,
                        })
                }
                _ => None,
            };
            if let Some(loan) = loan {
                loans.insert(i.result.unwrap().id.0, loan);
            }
        }
    }
    // Both domains only grow at joins: finite place/loan sets and finite keys.
    let mut inputs = vec![vec![Set::new(); f.places.len()]; f.blocks.len()];
    loop {
        let mut changed = false;
        for (bid, block) in f.blocks.iter().enumerate() {
            if !facts.reachable[bid] {
                continue;
            }
            let mut state = inputs[bid].clone();
            let mut values = BTreeMap::new();
            for i in &block.instructions {
                changed |= forward(program, f, i, &mut state, &mut values, &mut loans);
            }
            for next in block.terminator.as_ref().unwrap().kind.successors() {
                for (out, incoming) in state.iter().zip(&mut inputs[next.0]) {
                    let n = incoming.len();
                    incoming.extend(out);
                    changed |= incoming.len() != n;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let mut live_in = vec![Live::new(); f.blocks.len()];
    loop {
        let mut changed = false;
        for (bid, block) in f.blocks.iter().enumerate().rev() {
            if !facts.reachable[bid] {
                continue;
            }
            let mut live: Live = block
                .terminator
                .as_ref()
                .unwrap()
                .kind
                .successors()
                .iter()
                .flat_map(|next| live_in[next.0].iter().copied())
                .collect();
            if let Some(value) = returned_reference(f, block) {
                live.insert(Key::Value(value.0));
            }
            for i in block.instructions.iter().rev() {
                backwards(f, i, &mut live);
            }
            if live != live_in[bid] {
                live_in[bid] = live;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    for (bid, block) in f.blocks.iter().enumerate() {
        if !facts.reachable[bid] {
            continue;
        }
        let mut live: Live = block
            .terminator
            .as_ref()
            .unwrap()
            .kind
            .successors()
            .iter()
            .flat_map(|next| live_in[next.0].iter().copied())
            .collect();
        let outgoing = returned_reference(f, block);
        if let Some(value) = outgoing {
            live.insert(Key::Value(value.0));
        }
        let mut points = vec![Live::new(); block.instructions.len()];
        for (index, i) in block.instructions.iter().enumerate().rev() {
            backwards(f, i, &mut live);
            points[index] = live.clone();
        }
        let mut state = inputs[bid].clone();
        let mut values = BTreeMap::new();
        let mut binding = facts.inputs[bid].clone();
        for (index, i) in block.instructions.iter().enumerate() {
            // A descendant keeps all delegated ancestor permissions active,
            // including an exclusive ancestor of a shared child.
            let active: Set = active(&points[index], &state, &values)
                .iter()
                .flat_map(|id| lineage(*id, &loans))
                .collect();
            let protected =
                |access: &BTreeSet<Origin>, discharge: Option<usize>| -> Result<(), Diagnostic> {
                    for (p, flags) in binding.iter().enumerate() {
                        let overlaps = flags & binding_analysis::PROTECTED != 0
                            && access.contains(&Origin::Place(p))
                            || flags & binding_analysis::REF_PROTECTED != 0
                                && Some(p) != discharge
                                && state[p]
                                    .iter()
                                    .any(|id| !access.is_disjoint(&origins(*id, &loans)));
                        if overlaps {
                            return Err(error(
                                i.span,
                                "exclusive access conflicts with protected destination",
                            ));
                        }
                    }
                    Ok(())
                };
            match &i.kind {
                InstructionKind::Borrow {
                    place,
                    mutable: true,
                } => protected(&BTreeSet::from([Origin::Place(place.0)]), None)?,
                InstructionKind::Reborrow {
                    parent,
                    mutable: true,
                }
                | InstructionKind::ProtectRef(parent) => {
                    for id in &state[parent.0] {
                        protected(&origins(*id, &loans), None)?;
                    }
                }
                InstructionKind::WriteRef { reference, .. } => {
                    for id in &state[reference.0] {
                        protected(&origins(*id, &loans), Some(reference.0))?;
                    }
                }
                InstructionKind::Call { arguments, .. } => {
                    for value in arguments {
                        if let Some(ids) = values.get(&value.0) {
                            for id in ids {
                                if loans[id].mutable {
                                    protected(&origins(*id, &loans), None)?;
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
            match &i.kind {
                InstructionKind::Borrow { place, mutable } => {
                    owner_access(place.0, *mutable, &active, &loans, i.span)?
                }
                InstructionKind::Reborrow { parent, mutable } => {
                    let id = i.result.unwrap().id.0;
                    if loans[&id]
                        .parents
                        .iter()
                        .any(|p| lineage(*p, &loans).contains(&id))
                    {
                        return Err(error(
                            i.span,
                            "conservative restriction: cyclic derived capability",
                        ));
                    }
                    reference_access(&state[parent.0], *mutable, &active, &loans, i.span)?;
                }
                InstructionKind::ReadRef { reference, .. }
                | InstructionKind::ProtectRef(reference) => {
                    reference_access(&state[reference.0], false, &active, &loans, i.span)?
                }
                InstructionKind::WriteRef { reference, .. } => {
                    reference_access(&state[reference.0], true, &active, &loans, i.span)?
                }
                InstructionKind::Field { owner, .. } => {
                    owner_access(owner.0, false, &active, &loans, i.span)?
                }
                InstructionKind::Load(p) | InstructionKind::Protect(p) if !reference(f, *p) => {
                    owner_access(p.0, false, &active, &loans, i.span)?
                }
                InstructionKind::Move(p)
                | InstructionKind::Destroy(p)
                | InstructionKind::Cleanup(p)
                | InstructionKind::CleanupIf(p) => {
                    if reference(f, *p) {
                        end_descriptor(p.0, &active, &loans, i.span)?;
                    } else {
                        owner_access(p.0, true, &active, &loans, i.span)?;
                    }
                }
                InstructionKind::Store { place, .. }
                | InstructionKind::Initialize { place, .. }
                | InstructionKind::Replace { place, .. } => {
                    if reference(f, *place) {
                        end_descriptor(place.0, &active, &loans, i.span)?;
                    } else {
                        owner_access(place.0, true, &active, &loans, i.span)?;
                    }
                }
                InstructionKind::EnterScope(s) | InstructionKind::ExitScope(s) => {
                    // Only the already evaluated, contract-validated return operand
                    // may outlive callee descriptors. All other live descendants
                    // still prohibit descriptor termination; owner checks retain
                    // the outgoing loan throughout cleanup.
                    let mut descriptor_active = active.clone();
                    if matches!(i.kind, InstructionKind::ExitScope(_))
                        && let Some(value) = outgoing
                        && let Some(ids) = values.get(&value.0)
                    {
                        validate_outgoing(f, ids, &loans, i.span)?;
                        let mut remaining = points[index].clone();
                        remaining.remove(&Key::Value(value.0));
                        descriptor_active = self::active(&remaining, &state, &values)
                            .iter()
                            .flat_map(|id| lineage(*id, &loans))
                            .collect();
                    }
                    for p in 0..f.places.len() {
                        if within(f, p, *s) {
                            if reference(f, PlaceId(p)) {
                                end_descriptor(p, &descriptor_active, &loans, i.span)?;
                            } else {
                                owner_access(p, true, &active, &loans, i.span)?;
                            }
                        }
                    }
                }
                InstructionKind::Call { arguments, .. } => {
                    let arguments: Vec<_> = arguments
                        .iter()
                        .filter_map(|v| values.get(&v.0))
                        .filter(|s| !s.is_empty())
                        .collect();
                    for (index, access) in arguments.iter().enumerate() {
                        let write = access.iter().any(|id| loans[id].mutable);
                        reference_access(access, write, &active, &loans, i.span)?;
                        for other in &arguments[..index] {
                            for a in *access {
                                for b in *other {
                                    if (loans[a].mutable || loans[b].mutable)
                                        && !origins(*a, &loans).is_disjoint(&origins(*b, &loans))
                                    {
                                        return Err(error(
                                            i.span,
                                            "conflicting borrowed call arguments",
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
            forward(program, f, i, &mut state, &mut values, &mut loans);
            binding_analysis::transfer(f, i, &mut binding);
        }
        if let Some(value) = outgoing {
            let ids = values.get(&value.0).cloned().unwrap_or_default();
            validate_outgoing(f, &ids, &loans, block.terminator.as_ref().unwrap().span)?;
        }
    }
    Ok(())
}
