//! Finite forward reference provenance and backward value liveness. Neither
//! analysis uses machine addresses or assumes a static loan is a dynamic epoch.
use crate::aggregate::ProjectionPath;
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
    Static(crate::static_data::StaticId),
}
impl From<crate::semantic::ReturnOrigin> for Origin {
    fn from(origin: crate::semantic::ReturnOrigin) -> Self {
        match origin {
            crate::semantic::ReturnOrigin::Parameter(p) => Self::Parameter(p),
            crate::semantic::ReturnOrigin::Static(s) => Self::Static(s),
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Region {
    root: Origin,
    field: ProjectionPath,
}
impl Region {
    fn overlaps(self, other: Self) -> bool {
        if self.root != other.root {
            return false;
        }
        for (a, b) in self.field.as_slice().iter().zip(other.field.as_slice()) {
            if a == b {
                continue;
            }
            return matches!((a,b),(crate::aggregate::ProjectionStep::Variant{nominal:a,variant:av,..},crate::aggregate::ProjectionStep::Variant{nominal:b,variant:bv,..}) if a==b && av!=bv);
        }
        true
    }
    fn contains(self, other: Self) -> bool {
        self.root == other.root && other.field.as_slice().starts_with(self.field.as_slice())
    }
    fn project(self, field: ProjectionPath) -> Option<Self> {
        let result = Self {
            root: self.root,
            field: self.field.append(field).ok()?,
        };
        self.contains(result).then_some(result)
    }
}

fn overlap(a: &BTreeSet<Region>, b: &BTreeSet<Region>) -> bool {
    a.iter().any(|a| b.iter().any(|b| a.overlaps(*b)))
}
fn projected(regions: &BTreeSet<Region>, field: ProjectionPath) -> BTreeSet<Region> {
    regions.iter().filter_map(|r| r.project(field)).collect()
}
struct Loan {
    mutable: bool,
    regions: BTreeSet<Region>,
    field: ProjectionPath,
    parents: Set,
    parent_place: Option<usize>,
    span: Span,
}
#[derive(Default)]
struct CaptureDependencies {
    regions: BTreeSet<Region>,
    descriptors: BTreeSet<usize>,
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
    let required = BTreeSet::from([Region {
        root: contract.origin.into(),
        field: contract.field,
    }]);
    if ids.is_empty() || ids.iter().any(|id| origins(*id, loans) != required) {
        let actual: BTreeSet<_> = ids.iter().flat_map(|id| origins(*id, loans)).collect();
        let describe = |region: Region| {
            let root = match region.root {
                Origin::Static(s) => format!("static #{}", s.0),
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
            format!("{root} field={:?}", region.field)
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
                describe(Region {
                    root: contract.origin.into(),
                    field: contract.field
                }),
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
        | InstructionKind::ProtectRefField { reference, .. }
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
        InstructionKind::StaticRef { .. }
        | InstructionKind::Borrow { .. }
        | InstructionKind::Parameter(_)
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
                let input = match contract.origin {
                    crate::semantic::ReturnOrigin::Parameter(p) => {
                        values.get(&arguments[p].0).cloned().unwrap_or_default()
                    }
                    crate::semantic::ReturnOrigin::Static(_) => Set::new(),
                };
                let id = i.result.unwrap().id.0;
                if let Some(loan) = loans.get_mut(&id) {
                    // Static results have a persistent root and no argument parents.
                    // Parameter projection/attenuation retains the transferred
                    // argument capability as ancestor.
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
    if let Some(value) = i.result
        && let Some(loan) = loans.get(&value.id.0)
    {
        let derived: BTreeSet<_> = loan
            .parents
            .iter()
            .flat_map(|p| projected(&loans[p].regions, loan.field))
            .collect();
        let loan = loans.get_mut(&value.id.0).unwrap();
        let before = loan.regions.len();
        loan.regions.extend(derived);
        changed |= before != loan.regions.len();
    }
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
fn pattern_lineage(
    id: usize,
    loans: &BTreeMap<usize, Loan>,
    work: &std::cell::RefCell<crate::patterns::Budget>,
    span: Span,
) -> Result<Set, Diagnostic> {
    let mut result = Set::new();
    let mut pending = vec![id];
    while let Some(id) = pending.pop() {
        work.borrow_mut().charge(1, span)?;
        if result.insert(id) {
            work.borrow_mut().charge(loans[&id].parents.len(), span)?;
            pending.extend(&loans[&id].parents);
        }
    }
    Ok(result)
}
fn origins(id: usize, loans: &BTreeMap<usize, Loan>) -> BTreeSet<Region> {
    loans[&id].regions.clone()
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
    field: ProjectionPath,
    write: bool,
    active: &Set,
    loans: &BTreeMap<usize, Loan>,
    span: Span,
) -> Result<(), Diagnostic> {
    for id in active {
        if origins(*id, loans).iter().any(|r| {
            r.overlaps(Region {
                root: Origin::Place(p),
                field,
            })
        }) && (write || loans[id].mutable)
        {
            return Err(conflict(span, *id, loans));
        }
    }
    Ok(())
}
fn reference_access(
    access: &Set,
    field: ProjectionPath,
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
        let available = origins(*id, loans);
        let origin = projected(&available, field);
        if available.iter().any(|r| r.project(field).is_none()) {
            return Err(error(
                span,
                "projected access exceeds capability containment",
            ));
        }
        if origin.is_empty() {
            return Err(error(span, "reference has no authorized origin"));
        }
        for other in active {
            if access.contains(other) || ancestors.contains(other) {
                continue;
            }
            if overlap(&origin, &origins(*other, loans)) && (write || loans[other].mutable) {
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
    capabilities: &crate::aggregate::Capabilities,
) -> Result<(), Diagnostic> {
    let pattern_inputs = crate::advanced_ir::validate(f, program.types(), capabilities)
        .map_err(|s| error(f.span, s))?;
    let original = f;
    let pattern_work = std::cell::RefCell::new(crate::patterns::Budget::default());
    let authorized;
    let mut boundaries = BTreeMap::new();
    let f = if f
        .blocks
        .iter()
        .flat_map(|b| &b.instructions)
        .any(|i| matches!(i.kind, InstructionKind::MatchCapture(_)))
    {
        let (expanded, limits) =
            crate::advanced_ir::loan_function(f).map_err(|s| error(f.span, s))?;
        authorized = expanded;
        boundaries = limits;
        &authorized
    } else if f.accesses.is_empty() && !crate::enums::has_observations(f) {
        f
    } else {
        authorized = crate::indexed::authorization(f);
        &authorized
    };
    let mut loans = BTreeMap::new();
    for (bid, block) in f.blocks.iter().enumerate() {
        if !facts.reachable[bid] {
            continue;
        }
        for i in &block.instructions {
            let loan = match i.kind {
                InstructionKind::StaticRef { storage, field } => Some(Loan {
                    mutable: false,
                    regions: [Region {
                        root: Origin::Static(storage),
                        field,
                    }]
                    .into(),
                    field: ProjectionPath::EMPTY,
                    parents: Set::new(),
                    parent_place: None,
                    span: i.span,
                }),
                InstructionKind::Borrow {
                    field,
                    place,
                    mutable,
                } => Some(Loan {
                    mutable,
                    regions: [Region {
                        root: Origin::Place(place.0),
                        field,
                    }]
                    .into(),
                    field: ProjectionPath::EMPTY,
                    parents: Set::new(),
                    parent_place: None,
                    span: i.span,
                }),
                InstructionKind::Reborrow {
                    field,
                    parent,
                    mutable,
                } => Some(Loan {
                    mutable,
                    regions: BTreeSet::new(),
                    field,
                    parents: Set::new(),
                    parent_place: Some(parent.0),
                    span: i.span,
                }),
                InstructionKind::Parameter(p) => match i.result.map(|v| v.ty) {
                    Some(Type::Reference { mutable, .. }) => Some(Loan {
                        mutable,
                        regions: [Region {
                            root: Origin::Parameter(p),
                            field: ProjectionPath::EMPTY,
                        }]
                        .into(),
                        field: ProjectionPath::EMPTY,
                        parents: Set::new(),
                        parent_place: None,
                        span: i.span,
                    }),
                    _ => None,
                },
                InstructionKind::Call { function, .. } => {
                    let callee = &program.functions[function.0];
                    callee.borrowed_return.and_then(|c| match c.origin {
                        crate::semantic::ReturnOrigin::Static(storage) => Some(Loan {
                            mutable: false,
                            regions: [Region {
                                root: Origin::Static(storage),
                                field: c.field,
                            }]
                            .into(),
                            field: ProjectionPath::EMPTY,
                            parents: Set::new(),
                            parent_place: None,
                            span: i.span,
                        }),
                        crate::semantic::ReturnOrigin::Parameter(p) => (!c.field.is_empty()
                            || matches!(
                                (callee.parameters[p], callee.result),
                                (
                                    Type::Reference { mutable: true, .. },
                                    Type::Reference { mutable: false, .. }
                                )
                            ))
                        .then_some(Loan {
                            mutable: matches!(callee.result, Type::Reference { mutable: true, .. }),
                            regions: BTreeSet::new(),
                            field: c.field,
                            parents: Set::new(),
                            parent_place: None,
                            span: i.span,
                        }),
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
    // Snapshot every possible origin at the capture instruction, after the
    // existing loan fixed point. A guard may move a descriptor, so deriving
    // dependencies from its later occupancy would lose the captured origin.
    let mut capture_dependencies = BTreeMap::new();
    for (bid, block) in f.blocks.iter().enumerate() {
        if !facts.reachable[bid] {
            continue;
        }
        let mut state = inputs[bid].clone();
        let mut values = BTreeMap::new();
        for i in &block.instructions {
            pattern_work.borrow_mut().charge(1, i.span)?;
            if let InstructionKind::MatchCapture(c) = &i.kind {
                let mut dependencies = CaptureDependencies::default();
                let (descriptor, field) = match c.source {
                    crate::enums::ObservationSource::Place { place, field } => {
                        dependencies.regions.insert(Region {
                            root: Origin::Place(place.0),
                            field,
                        });
                        (None, field)
                    }
                    crate::enums::ObservationSource::Reference { reference, field } => {
                        (Some(reference), field)
                    }
                    crate::enums::ObservationSource::Indexed(id) => {
                        let plan = &f.accesses[id.0];
                        let field = plan.prefix();
                        if reference(f, plan.root) {
                            (Some(plan.root), field)
                        } else {
                            dependencies.regions.insert(Region {
                                root: Origin::Place(plan.root.0),
                                field,
                            });
                            (None, field)
                        }
                    }
                    crate::enums::ObservationSource::Value(_) => (None, ProjectionPath::EMPTY),
                };
                if let Some(descriptor) = descriptor {
                    dependencies.descriptors.insert(descriptor.0);
                    pattern_work
                        .borrow_mut()
                        .charge(state[descriptor.0].len(), i.span)?;
                    for loan in &state[descriptor.0] {
                        for ancestor in pattern_lineage(*loan, &loans, &pattern_work, i.span)? {
                            let parent = &loans[&ancestor];
                            if let Some(place) = parent.parent_place {
                                dependencies.descriptors.insert(place);
                            }
                        }
                        pattern_work
                            .borrow_mut()
                            .charge(loans[loan].regions.len(), i.span)?;
                        let projected = projected(&origins(*loan, &loans), field);
                        dependencies.regions.extend(projected);
                    }
                    if dependencies.regions.is_empty() {
                        return Err(error(i.span, "pending match capture has no valid origin"));
                    }
                }
                pattern_work.borrow_mut().charge(1, i.span)?;
                capture_dependencies.insert(bid, dependencies);
            }
            forward(program, f, i, &mut state, &mut values, &mut loans);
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
        let mut protection = facts.protections[bid].clone();
        let mut captures: BTreeSet<_> = pattern_inputs[bid]
            .as_ref()
            .map(|s| s.keys().copied().collect())
            .unwrap_or_default();
        for (index, i) in block.instructions.iter().enumerate() {
            // A descendant keeps all delegated ancestor permissions active,
            // including an exclusive ancestor of a shared child.
            let active: Set = active(&points[index], &state, &values)
                .iter()
                .flat_map(|id| lineage(*id, &loans))
                .collect();
            if let InstructionKind::Store { place, value }
            | InstructionKind::Initialize { place, value }
            | InstructionKind::Replace { place, value, .. } = i.kind
                && !boundaries.is_empty()
            {
                for id in values.get(&value.0).into_iter().flatten() {
                    for ancestor in pattern_lineage(*id, &loans, &pattern_work, i.span)? {
                        if let Some(scope) = boundaries.get(&ancestor) {
                            pattern_work.borrow_mut().charge(f.scopes.len(), i.span)?;
                            if !within(f, place.0, *scope) {
                                return Err(error(
                                    i.span,
                                    "payload reference cannot escape its selected arm",
                                ));
                            }
                        }
                    }
                }
            }
            for id in &captures {
                pattern_work.borrow_mut().charge(1, i.span)?;
                let c =
                    crate::advanced_ir::capture(original, BlockId(*id)).expect("validated capture");
                let root = match c.source {
                    crate::enums::ObservationSource::Place { place, .. } => Some(place),
                    crate::enums::ObservationSource::Reference { reference, .. } => Some(reference),
                    crate::enums::ObservationSource::Indexed(id) => Some(f.accesses[id.0].root),
                    _ => None,
                };
                let dependencies = &capture_dependencies[id];
                pattern_work
                    .borrow_mut()
                    .charge(dependencies.descriptors.len(), i.span)?;
                pattern_work
                    .borrow_mut()
                    .charge(dependencies.regions.len(), i.span)?;
                let invalid_dependency = match i.kind {
                    InstructionKind::Move(p)
                    | InstructionKind::Destroy(p)
                    | InstructionKind::Cleanup(p)
                    | InstructionKind::CleanupIf(p)
                    | InstructionKind::Declare(p) => Some(p),
                    InstructionKind::Store { place, .. }
                    | InstructionKind::Initialize { place, .. }
                    | InstructionKind::Replace { place, .. } => Some(place),
                    _ => None,
                };
                if let Some(p) = invalid_dependency
                    && (dependencies.descriptors.contains(&p.0)
                        || dependencies
                            .regions
                            .iter()
                            .any(|r| r.root == Origin::Place(p.0)))
                {
                    return Err(error(
                        i.span,
                        "cannot invalidate pending match capture or required descriptor",
                    ));
                }
                if let InstructionKind::EnterScope(scope) | InstructionKind::ExitScope(scope) =
                    i.kind
                {
                    pattern_work.borrow_mut().charge(f.scopes.len(), i.span)?;
                    if dependencies
                        .descriptors
                        .iter()
                        .any(|p| within(f, *p, scope))
                        || dependencies
                            .regions
                            .iter()
                            .any(|r| matches!(r.root, Origin::Place(p) if within(f, p, scope)))
                    {
                        return Err(error(
                            i.span,
                            "cannot invalidate pending match capture or required descriptor",
                        ));
                    }
                }
                if let Some(root) = root {
                    let invalid = match i.kind {
                        InstructionKind::Move(p)
                        | InstructionKind::Destroy(p)
                        | InstructionKind::Cleanup(p)
                        | InstructionKind::CleanupIf(p)
                        | InstructionKind::Declare(p) => p == root,
                        InstructionKind::Store { place, .. }
                        | InstructionKind::Initialize { place, .. }
                        | InstructionKind::Replace { place, .. } => place == root,
                        InstructionKind::EnterScope(scope) | InstructionKind::ExitScope(scope) => {
                            pattern_work.borrow_mut().charge(f.scopes.len(), i.span)?;
                            within(f, root.0, scope)
                        }
                        _ => false,
                    };
                    if invalid {
                        return Err(error(
                            i.span,
                            "cannot invalidate pending match capture or required descriptor",
                        ));
                    }
                }
            }
            let protected =
                |access: &BTreeSet<Region>, discharge: Option<usize>| -> Result<(), Diagnostic> {
                    for id in &captures {
                        let regions = &capture_dependencies[id].regions;
                        let pairs = access
                            .len()
                            .checked_mul(regions.len())
                            .ok_or_else(|| error(i.span, "pattern region work overflow"))?;
                        pattern_work.borrow_mut().charge(pairs, i.span)?;
                        if overlap(access, regions) {
                            return Err(error(
                                i.span,
                                "exclusive access conflicts with pending match capture",
                            ));
                        }
                    }

                    for (p, alternatives) in protection.iter().enumerate() {
                        for target in alternatives.iter().flatten() {
                            if Some(p) == discharge {
                                continue;
                            }
                            let target_regions = if target.borrowed {
                                state[p]
                                    .iter()
                                    .flat_map(|id| projected(&origins(*id, &loans), target.field))
                                    .collect()
                            } else {
                                [Region {
                                    root: Origin::Place(p),
                                    field: target.field,
                                }]
                                .into()
                            };
                            if overlap(access, &target_regions) {
                                return Err(error(
                                    i.span,
                                    "exclusive access conflicts with protected destination region",
                                ));
                            }
                        }
                    }
                    Ok(())
                };
            match &i.kind {
                InstructionKind::Borrow {
                    place,
                    field,
                    mutable: true,
                } => protected(
                    &[Region {
                        root: Origin::Place(place.0),
                        field: *field,
                    }]
                    .into(),
                    None,
                )?,
                InstructionKind::Reborrow {
                    parent,
                    field,
                    mutable: true,
                } => {
                    for id in &state[parent.0] {
                        protected(&projected(&origins(*id, &loans), *field), None)?;
                    }
                }
                InstructionKind::ProtectRef(parent) => {
                    for id in &state[parent.0] {
                        protected(&origins(*id, &loans), None)?;
                    }
                }
                InstructionKind::ProtectRefField { reference, field } => {
                    for id in &state[reference.0] {
                        protected(&projected(&origins(*id, &loans), *field), None)?;
                    }
                }
                InstructionKind::ProtectField { place, field }
                | InstructionKind::WriteField {
                    owner: place,
                    field,
                    ..
                } => {
                    protected(
                        &[Region {
                            root: Origin::Place(place.0),
                            field: *field,
                        }]
                        .into(),
                        Some(place.0),
                    )?;
                }
                InstructionKind::WriteRef {
                    reference, field, ..
                } => {
                    for id in &state[reference.0] {
                        protected(&projected(&origins(*id, &loans), *field), Some(reference.0))?;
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
                InstructionKind::Borrow {
                    field,
                    place,
                    mutable,
                } => owner_access(place.0, *field, *mutable, &active, &loans, i.span)?,
                InstructionKind::Reborrow {
                    field,
                    parent,
                    mutable,
                } => {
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
                    reference_access(&state[parent.0], *field, *mutable, &active, &loans, i.span)?;
                }
                InstructionKind::ReadRef { reference, field } => {
                    reference_access(&state[reference.0], *field, false, &active, &loans, i.span)?
                }
                InstructionKind::ProtectRef(reference) => reference_access(
                    &state[reference.0],
                    ProjectionPath::EMPTY,
                    false,
                    &active,
                    &loans,
                    i.span,
                )?,
                InstructionKind::ProtectRefField { reference, field } => {
                    reference_access(&state[reference.0], *field, false, &active, &loans, i.span)?
                }
                InstructionKind::WriteRef {
                    reference, field, ..
                } => reference_access(&state[reference.0], *field, true, &active, &loans, i.span)?,
                InstructionKind::Field { owner, field }
                | InstructionKind::ProtectField {
                    place: owner,
                    field,
                } => owner_access(owner.0, *field, false, &active, &loans, i.span)?,
                InstructionKind::WriteField { owner, field, .. } => {
                    owner_access(owner.0, *field, true, &active, &loans, i.span)?
                }
                InstructionKind::Load(p) | InstructionKind::Protect(p) if !reference(f, *p) => {
                    owner_access(p.0, ProjectionPath::EMPTY, false, &active, &loans, i.span)?
                }
                InstructionKind::Move(p)
                | InstructionKind::Destroy(p)
                | InstructionKind::Cleanup(p)
                | InstructionKind::CleanupIf(p) => {
                    if reference(f, *p) {
                        end_descriptor(p.0, &active, &loans, i.span)?;
                    } else {
                        owner_access(p.0, ProjectionPath::EMPTY, true, &active, &loans, i.span)?;
                    }
                }
                InstructionKind::Store { place, .. }
                | InstructionKind::Initialize { place, .. }
                | InstructionKind::Replace { place, .. } => {
                    if reference(f, *place) {
                        end_descriptor(place.0, &active, &loans, i.span)?;
                    } else {
                        owner_access(
                            place.0,
                            ProjectionPath::EMPTY,
                            true,
                            &active,
                            &loans,
                            i.span,
                        )?;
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
                                owner_access(
                                    p,
                                    ProjectionPath::EMPTY,
                                    true,
                                    &active,
                                    &loans,
                                    i.span,
                                )?;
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
                        reference_access(
                            access,
                            ProjectionPath::EMPTY,
                            write,
                            &active,
                            &loans,
                            i.span,
                        )?;
                        for other in &arguments[..index] {
                            for a in *access {
                                for b in *other {
                                    if (loans[a].mutable || loans[b].mutable)
                                        && overlap(&origins(*a, &loans), &origins(*b, &loans))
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
            match i.kind {
                InstructionKind::MatchCapture(_) => {
                    captures.insert(bid);
                }
                InstructionKind::MatchBind {
                    capture,
                    tentative: false,
                    ..
                } => {
                    captures.remove(&capture.0);
                }
                _ => {}
            }
            forward(program, f, i, &mut state, &mut values, &mut loans);
            binding_analysis::transfer_protection(f, i, &mut protection);
        }
        if let Some(value) = outgoing {
            let ids = values.get(&value.0).cloned().unwrap_or_default();
            if !boundaries.is_empty() {
                for id in &ids {
                    if pattern_lineage(
                        *id,
                        &loans,
                        &pattern_work,
                        block.terminator.as_ref().unwrap().span,
                    )?
                    .iter()
                    .any(|id| boundaries.contains_key(id))
                    {
                        return Err(error(
                            block.terminator.as_ref().unwrap().span,
                            "payload reference cannot escape its selected arm",
                        ));
                    }
                }
            }
            validate_outgoing(f, &ids, &loans, block.terminator.as_ref().unwrap().span)?;
        }
    }
    Ok(())
}
