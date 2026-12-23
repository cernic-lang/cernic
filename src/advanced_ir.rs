//! Explicit capture, structural test, tentative guard and ownership commitment.
use crate::{
    aggregate::{Capabilities, ProjectionPath, Types},
    ir::*,
    patterns::{self, Access, Mode, Node},
    semantic::Type,
};
use std::sync::Arc;
#[derive(Debug, Clone)]
pub struct Candidate {
    pub pattern: Arc<Node>,
    pub arm: usize,
    pub test: BlockId,
    pub guard: bool,
}
#[derive(Debug, Clone)]
pub struct Capture {
    pub source: crate::enums::ObservationSource,
    pub ty: Type,
    pub mode: Mode,
    pub candidates: Vec<Candidate>,
    pub failure: BlockId,
}
#[derive(Debug, Clone)]
pub struct Binding {
    pub place: PlaceId,
    pub path: ProjectionPath,
    pub access: Access,
}

pub(crate) fn metadata(p: &Program) -> Result<(), String> {
    let mut work = patterns::Budget::default();
    for i in p
        .functions
        .iter()
        .flat_map(|f| &f.blocks)
        .flat_map(|b| &b.instructions)
    {
        match &i.kind {
            InstructionKind::MatchCapture(c) => {
                work.charge(c.candidates.len() + 1, i.span)
                    .map_err(|d| d.message)?;
                for candidate in &c.candidates {
                    let mut pending = vec![(&*candidate.pattern, 0usize)];
                    while let Some((node, depth)) = pending.pop() {
                        work.charge(1, node.span).map_err(|d| d.message)?;
                        if depth > patterns::MAX_DEPTH {
                            return Err("pattern depth resource limit exceeded (64)".into());
                        }
                        if let patterns::Kind::Product { fields, .. } | patterns::Kind::Or(fields) =
                            &node.kind
                        {
                            work.charge(fields.len(), node.span)
                                .map_err(|d| d.message)?;
                            pending.extend(fields.iter().map(|n| (n.as_ref(), depth + 1)));
                        }
                    }
                }
            }
            InstructionKind::MatchBind { bindings, .. } => {
                work.charge(bindings.len(), i.span).map_err(|d| d.message)?;
                for b in bindings {
                    work.charge(b.path.as_slice().len() + 1, i.span)
                        .map_err(|d| d.message)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub(crate) fn source_type(
    f: &Function,
    source: &crate::enums::ObservationSource,
    types: Types<'_>,
    value: &impl Fn(ValueId) -> Result<Type, crate::ir_validation::ValidationError>,
) -> Result<Type, String> {
    use crate::enums::ObservationSource as S;
    let place = |p: PlaceId| {
        f.places
            .get(p.0)
            .map(|p| p.ty)
            .ok_or("invalid match source place".to_owned())
    };
    match *source {
        S::Value(v) => value(v).map_err(|e| e.to_string()),
        S::Place { place: p, field } => {
            crate::semantic::projected_type(place(p)?, field, types).map_err(str::to_owned)
        }
        S::Reference { reference, field } => crate::semantic::projected_type(
            place(reference)?
                .referent()
                .ok_or("match requires a reference descriptor")?,
            field,
            types,
        )
        .map_err(str::to_owned),
        S::Indexed(id) => f
            .accesses
            .get(id.0)
            .ok_or("invalid indexed capture")?
            .shape(f, types)
            .map(|p| p.0),
    }
}
pub(crate) fn mutable_source(f: &Function, c: &Capture) -> Result<(), String> {
    if c.mode != Mode::Mutable {
        return Ok(());
    }
    use crate::enums::ObservationSource as S;
    let p = match c.source {
        S::Place { place, .. } => place,
        S::Reference { reference, .. } => reference,
        S::Indexed(_) => return Err("mutable runtime-indexed matching is deferred".into()),
        S::Value(_) => return Err("mutable matching requires an existing place".into()),
    };
    let p = f.places.get(p.0).ok_or("invalid mutable capture source")?;
    let allowed = match c.source {
        S::Reference { .. } => matches!(p.ty, Type::Reference { mutable: true, .. }),
        _ => p.mutable,
    };
    if !allowed {
        return Err("mutable matching requires exclusive authorization".into());
    }
    Ok(())
}

pub(crate) fn capture(f: &Function, id: BlockId) -> Result<&Capture, String> {
    let block = f.blocks.get(id.0).ok_or("invalid match capture identity")?;
    let mut found = block.instructions.iter().filter_map(|i| {
        if let InstructionKind::MatchCapture(c) = &i.kind {
            Some(c.as_ref())
        } else {
            None
        }
    });
    let out = found.next().ok_or("missing match capture")?;
    if found.next().is_some() {
        return Err("duplicate match capture identity".into());
    }
    Ok(out)
}
pub(crate) fn candidate(
    f: &Function,
    id: BlockId,
    index: usize,
) -> Result<(&Capture, &Candidate), String> {
    let c = capture(f, id)?;
    Ok((c, c.candidates.get(index).ok_or("invalid match candidate")?))
}
pub(crate) fn binding_types(
    f: &Function,
    id: BlockId,
    index: usize,
    tentative: bool,
    bindings: &[Binding],
    types: Types<'_>,
    resources: (&Capabilities, &mut patterns::Budget),
) -> Result<(), String> {
    let (caps, work) = resources;
    let (c, p) = candidate(f, id, index)?;
    if !types.valid(c.ty) || p.pattern.ty != c.ty {
        return Err("invalid pattern capture type identity".into());
    }
    // Instruction typing can encounter a bind before the capture block in
    // storage order. Validate its complete pattern before capability indexing.
    raw_pattern(&p.pattern, types, work)?;
    let outputs =
        patterns::extractions(&p.pattern, c.mode, types, caps, work).map_err(|d| d.message)?;
    work.charge(outputs.len(), p.pattern.span)
        .map_err(|d| d.message)?;
    let expected: Vec<_> = outputs
        .iter()
        .filter(|o| {
            !tentative
                || o.name.is_some()
                    && (o.access == Access::Shared
                        || o.access == Access::Value && caps.get(o.ty).copy)
        })
        .collect();
    if expected.len() != bindings.len() {
        return Err("incomplete pattern ownership or tentative binding set".into());
    }
    let mut seen = std::collections::HashSet::new();
    for (o, b) in expected.iter().zip(bindings) {
        let p = f
            .places
            .get(b.place.0)
            .ok_or("invalid pattern destination")?;
        let ty = if o.access == Access::Value {
            o.ty
        } else {
            o.ty.reference(o.access == Access::Exclusive)
                .ok_or("invalid payload referent")?
        };
        if patterns::project(c.ty, b.path, types)? != o.ty
            || !seen.insert(b.place)
            || o.path != b.path
            || o.access != b.access
            || p.ty != ty
            || p.mutable
            || p.kind != PlaceKind::Local
        {
            return Err("invalid or duplicate pattern binding destination".into());
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    Available(usize),
    Selected(usize),
    Guarded(usize),
    Ready(usize),
}
pub(crate) type State = std::collections::BTreeMap<usize, Stage>;
fn bad() -> String {
    "invalid, stale or incomplete pattern selection/commitment evidence".into()
}
fn fail_target(c: &Capture, index: usize) -> BlockId {
    c.candidates.get(index).map_or(c.failure, |c| c.test)
}
fn next_arm(c: &Capture, index: usize) -> usize {
    c.candidates
        .iter()
        .enumerate()
        .skip(index + 1)
        .find(|(_, p)| p.arm != c.candidates[index].arm)
        .map_or(c.candidates.len(), |(i, _)| i)
}
fn branch(block: &BasicBlock, condition: ValueId) -> Result<(BlockId, BlockId), String> {
    match block.terminator.as_ref().ok_or_else(bad)?.kind {
        TerminatorKind::Branch {
            condition: c,
            then_block,
            else_block,
        } if c == condition => Ok((then_block, else_block)),
        _ => Err(bad()),
    }
}
fn raw_pattern(n: &Arc<Node>, types: Types<'_>, work: &mut patterns::Budget) -> Result<(), String> {
    use patterns::Kind;
    let mut pending = vec![(n.clone(), 0usize)];
    while let Some((n, depth)) = pending.pop() {
        work.charge(1, n.span).map_err(|d| d.message)?;
        if depth > patterns::MAX_DEPTH || !types.valid(n.ty) || n.ty.referent().is_some() {
            return Err(bad());
        }
        match &n.kind {
            Kind::Any { .. } => {}
            Kind::Interval { lo, hi } => {
                let bounds = if let Some(t) = n.ty.integer() {
                    (t.min(), t.max())
                } else if n.ty == Type::Bool {
                    (0, 1)
                } else if n.ty == Type::Unit {
                    (0, 0)
                } else {
                    return Err(bad());
                };
                if lo > hi || *lo < bounds.0 || *hi > bounds.1 {
                    return Err(bad());
                }
            }
            Kind::Product { variant, fields } => {
                let children = match n.ty {
                    Type::Enum(id) => {
                        let fields = &types.structs[id]
                            .variants
                            .as_ref()
                            .and_then(|v| variant.and_then(|i| v.get(i)))
                            .ok_or_else(bad)?
                            .fields;
                        work.charge(fields.len(), n.span).map_err(|d| d.message)?;
                        fields.iter().map(|(_, t)| *t).collect::<Vec<_>>()
                    }
                    Type::Struct(id) if variant.is_none() => {
                        work.charge(types.structs[id].fields.len(), n.span)
                            .map_err(|d| d.message)?;
                        types.structs[id].fields.iter().map(|(_, t)| *t).collect()
                    }
                    Type::Array(id) if variant.is_none() => {
                        work.charge(types.arrays[id].length, n.span)
                            .map_err(|d| d.message)?;
                        vec![types.arrays[id].element; types.arrays[id].length]
                    }
                    _ => return Err(bad()),
                };
                if children.len() != fields.len()
                    || children.iter().zip(fields).any(|(t, p)| *t != p.ty)
                {
                    return Err(bad());
                }
                work.charge(fields.len(), n.span).map_err(|d| d.message)?;
                pending.extend(fields.iter().cloned().map(|p| (p, depth + 1)));
            }
            Kind::Or(_) => {
                return Err("runtime candidates must contain no unresolved alternatives".into());
            }
        }
    }
    Ok(())
}
/// Checks every structural predecessor, including unreachable edges, before
/// finite forward commitment-state checking. Joins require exact evidence.
pub(crate) fn validate(
    f: &Function,
    types: Types<'_>,
    caps: &Capabilities,
) -> Result<Vec<Option<State>>, String> {
    use std::collections::{BTreeSet, HashMap, VecDeque};
    if !f.blocks.iter().flat_map(|b| &b.instructions).any(|i| {
        matches!(
            i.kind,
            InstructionKind::MatchCapture(_)
                | InstructionKind::MatchProbe { .. }
                | InstructionKind::MatchGuard { .. }
                | InstructionKind::MatchBind { .. }
                | InstructionKind::MatchFail(_)
        )
    }) {
        return Ok(vec![None; f.blocks.len()]);
    }
    let mut work = patterns::Budget::default();
    let mut predecessors = vec![BTreeSet::new(); f.blocks.len()];
    for (bid, b) in f.blocks.iter().enumerate() {
        for target in b.terminator.as_ref().ok_or_else(bad)?.kind.successors() {
            predecessors.get_mut(target.0).ok_or_else(bad)?.insert(bid);
        }
    }
    let mut captures = Vec::new();
    let mut tests = HashMap::new();
    let mut guards = HashMap::new();
    let mut commits = HashMap::new();
    let mut tentative = HashMap::new();
    for (bid, b) in f.blocks.iter().enumerate() {
        for (instruction_index, i) in b.instructions.iter().enumerate() {
            match &i.kind {
                InstructionKind::MatchCapture(c) => {
                    if instruction_index + 1 != b.instructions.len()
                        || c.candidates.is_empty()
                        || c.candidates.len() > patterns::MAX_WORK
                    {
                        return Err(bad());
                    }
                    capture(f, BlockId(bid))?;
                    mutable_source(f, c)?;
                    if !matches!(b.terminator.as_ref().unwrap().kind,TerminatorKind::Jump(t)if t==c.candidates[0].test)
                    {
                        return Err(bad());
                    }
                    let mut rows = Vec::new();
                    let mut previous_arm = 0;
                    let mut arm_contracts = std::collections::BTreeMap::new();
                    let failure = f.blocks.get(c.failure.0).ok_or_else(bad)?;
                    if !matches!(failure.instructions.as_slice(),[Instruction{kind:InstructionKind::MatchFail(id),..}]if id.0==bid)
                    {
                        return Err(bad());
                    }
                    for p in &c.candidates {
                        if p.pattern.ty != c.ty || p.arm < previous_arm || p.arm > previous_arm + 1
                        {
                            return Err(bad());
                        }
                        previous_arm = p.arm;
                        raw_pattern(&p.pattern, types, &mut work)?;
                        let signature = patterns::bindings(&p.pattern, &mut work)
                            .map_err(|d| d.message)?
                            .into_iter()
                            .map(|(name, ty, access)| (name.text, (ty, access)))
                            .collect::<std::collections::BTreeMap<_, _>>();
                        let contract = (p.guard, signature);
                        if let Some(old) = arm_contracts.insert(p.arm, contract.clone())
                            && old != contract
                        {
                            return Err("incompatible alternative guard/binding contract".into());
                        }
                        patterns::extractions(&p.pattern, c.mode, types, caps, &mut work)
                            .map_err(|d| d.message)?;
                        rows.push((p.pattern.clone(), p.guard));
                    }
                    // Coverage, rather than source-side accounting, justifies the terminal failure sink.
                    let unguarded: Vec<_> = rows
                        .iter()
                        .filter(|(_, g)| !*g)
                        .map(|(p, _)| p.clone())
                        .collect();
                    let any = Arc::new(Node {
                        ty: c.ty,
                        span: i.span,
                        kind: patterns::Kind::Any {
                            binding: None,
                            access: Access::Value,
                        },
                    });
                    if patterns::useful(&unguarded, any, types, &mut work).map_err(|d| d.message)? {
                        return Err("non-exhaustive independent pattern dispatch".into());
                    }
                    captures.push(bid);
                }
                InstructionKind::MatchProbe {
                    capture,
                    candidate: index,
                } => {
                    let (c, p) = candidate(f, *capture, *index)?;
                    if p.test.0 != bid || b.instructions.len() != 1 {
                        return Err(bad());
                    }
                    let result = i.result.ok_or_else(bad)?;
                    let (_, fail) = branch(b, result.id)?;
                    if fail != fail_target(c, index + 1)
                        || tests.insert((capture.0, *index), bid).is_some()
                    {
                        return Err(bad());
                    }
                }
                InstructionKind::MatchGuard {
                    capture,
                    candidate: index,
                    condition,
                } => {
                    let (c, p) = candidate(f, *capture, *index)?;
                    if i.scope
                        != f.blocks[capture.0]
                            .instructions
                            .last()
                            .ok_or_else(bad)?
                            .scope
                    {
                        return Err("guard cleanup must complete before commitment".into());
                    }
                    if !p.guard
                        || index >= &c.candidates.len()
                        || guards.insert((capture.0, *index), bid).is_some()
                    {
                        return Err(bad());
                    }
                    if !matches!(
                        b.instructions.last().map(|i| &i.kind),
                        Some(InstructionKind::MatchGuard { .. })
                    ) {
                        return Err(bad());
                    }
                    let (_, fail) = branch(b, *condition)?;
                    if fail != fail_target(c, next_arm(c, *index)) {
                        return Err(bad());
                    }
                }
                InstructionKind::MatchBind {
                    capture,
                    candidate: index,
                    tentative: is_tentative,
                    bindings,
                } => {
                    let established = f
                        .blocks
                        .get(capture.0)
                        .and_then(|b| b.instructions.last())
                        .ok_or_else(bad)?
                        .scope;
                    if f.scopes.get(i.scope).and_then(|s| s.parent) != Some(established) {
                        return Err("pattern binding must enter a fresh child arm scope".into());
                    }
                    binding_types(
                        f,
                        *capture,
                        *index,
                        *is_tentative,
                        bindings,
                        types,
                        (caps, &mut work),
                    )?;
                    work.charge(instruction_index, i.span)
                        .map_err(|d| d.message)?;
                    if b.instructions[..instruction_index].iter().any(|i| {
                        !matches!(
                            i.kind,
                            InstructionKind::EnterScope(_) | InstructionKind::Declare(_)
                        )
                    }) {
                        return Err(bad());
                    }
                    let table = if *is_tentative {
                        &mut tentative
                    } else {
                        &mut commits
                    };
                    if table.insert((capture.0, *index), bid).is_some() {
                        return Err(bad());
                    }
                    for binding in bindings {
                        if f.places[binding.place.0].scope != i.scope {
                            return Err(bad());
                        }
                    }
                }
                InstructionKind::MatchFail(id) => {
                    let c = capture(f, *id)?;
                    if c.failure.0 != bid
                        || b.instructions.len() != 1
                        || !matches!(b.terminator.as_ref().unwrap().kind,TerminatorKind::Jump(t)if t.0==bid)
                    {
                        return Err(bad());
                    }
                }
                _ => {}
            }
        }
    }
    for id in &captures {
        let c = capture(f, BlockId(*id))?;
        let mut expected = vec![BTreeSet::new(); c.candidates.len() + 1];
        expected[0].insert(*id);
        for (index, p) in c.candidates.iter().enumerate() {
            let key = (*id, index);
            let test = *tests.get(&key).ok_or_else(bad)?;
            expected[index + 1].insert(test);
            let result = f.blocks[test].instructions[0].result.ok_or_else(bad)?;
            let (success, _) = branch(&f.blocks[test], result.id)?;
            let commit = *commits.get(&key).ok_or_else(bad)?;
            if p.guard {
                let binding = *tentative.get(&key).ok_or_else(bad)?;
                if success.0 != binding || predecessors[binding] != BTreeSet::from([test]) {
                    return Err(bad());
                }
                let guard = *guards.get(&key).ok_or_else(bad)?;
                let InstructionKind::MatchGuard { condition, .. } =
                    f.blocks[guard].instructions.last().unwrap().kind
                else {
                    return Err(bad());
                };
                let (success, _) = branch(&f.blocks[guard], condition)?;
                if success.0 != commit || predecessors[commit] != BTreeSet::from([guard]) {
                    return Err(bad());
                }
                expected[next_arm(c, index)].insert(guard);
            } else if success.0 != commit
                || predecessors[commit] != BTreeSet::from([test])
                || guards.contains_key(&key)
                || tentative.contains_key(&key)
            {
                return Err(bad());
            }
        }
        expected[c.candidates.len()].insert(c.failure.0);
        for (index, pred) in expected.iter().enumerate() {
            let target = fail_target(c, index);
            if predecessors.get(target.0) != Some(pred) {
                return Err(bad());
            }
        }
    }
    let mut inputs = vec![None; f.blocks.len()];
    let mut pending = VecDeque::new();
    // Reachable analysis first; independently verify disconnected capture graphs too.
    let roots = std::iter::once(f.entry.0)
        .chain(captures.iter().copied())
        .chain(0..f.blocks.len());
    for root in roots {
        if inputs[root].is_some() {
            continue;
        }
        inputs[root] = Some(State::new());
        pending.push_back(root);
        while let Some(bid) = pending.pop_front() {
            let mut state = inputs[bid].clone().unwrap();
            let block = &f.blocks[bid];
            let mut edges = None;
            for i in &block.instructions {
                work.charge(state.len() + 1, i.span)
                    .map_err(|d| d.message)?;
                if let InstructionKind::ExitScope(scope) = i.kind {
                    for id in state.keys() {
                        let defining = &f.blocks[*id];
                        let established = defining.instructions.last().ok_or_else(bad)?.scope;
                        let mut at = Some(established);
                        while let Some(s) = at {
                            work.charge(1, i.span).map_err(|d| d.message)?;
                            if s == scope {
                                return Err("scope exit abandons pending match capture".into());
                            }
                            at = f.scopes.get(s).ok_or_else(bad)?.parent;
                        }
                    }
                }
                match &i.kind {
                    InstructionKind::MatchCapture(_) => {
                        if state.insert(bid, Stage::Available(0)).is_some() {
                            return Err(bad());
                        }
                    }
                    InstructionKind::MatchProbe {
                        capture,
                        candidate: index,
                    } => {
                        if state.get(&capture.0) != Some(&Stage::Available(*index)) {
                            return Err(bad());
                        }
                        let (a, b) = branch(block, i.result.ok_or_else(bad)?.id)?;
                        let mut yes = state.clone();
                        yes.insert(capture.0, Stage::Selected(*index));
                        let mut no = state.clone();
                        no.insert(capture.0, Stage::Available(index + 1));
                        edges = Some(vec![(a, yes), (b, no)]);
                    }
                    InstructionKind::MatchBind {
                        capture,
                        candidate: index,
                        tentative,
                        ..
                    } => {
                        let c = crate::advanced_ir::capture(f, *capture)?;
                        let required = if *tentative || !c.candidates[*index].guard {
                            Stage::Selected(*index)
                        } else {
                            Stage::Ready(*index)
                        };
                        if state.get(&capture.0) != Some(&required) {
                            return Err(bad());
                        }
                        if *tentative {
                            state.insert(capture.0, Stage::Guarded(*index));
                        } else {
                            state.remove(&capture.0);
                        }
                    }
                    InstructionKind::MatchGuard {
                        capture,
                        candidate: index,
                        condition,
                    } => {
                        if state.get(&capture.0) != Some(&Stage::Guarded(*index)) {
                            return Err(bad());
                        }
                        let (a, b) = branch(block, *condition)?;
                        let mut yes = state.clone();
                        yes.insert(capture.0, Stage::Ready(*index));
                        let mut no = state.clone();
                        no.insert(
                            capture.0,
                            Stage::Available(next_arm(
                                crate::advanced_ir::capture(f, *capture)?,
                                *index,
                            )),
                        );
                        edges = Some(vec![(a, yes), (b, no)]);
                    }
                    InstructionKind::MatchFail(id) => {
                        let c = capture(f, *id)?;
                        if state.get(&id.0) != Some(&Stage::Available(c.candidates.len())) {
                            return Err(bad());
                        }
                    }
                    _ => {}
                }
            }
            let term = &block.terminator.as_ref().ok_or_else(bad)?.kind;
            if matches!(term, TerminatorKind::Return(_)) && !state.is_empty() {
                return Err("return abandons pending match ownership".into());
            }
            for (target, out) in edges.unwrap_or_else(|| {
                term.successors()
                    .into_iter()
                    .map(|b| (b, state.clone()))
                    .collect()
            }) {
                work.charge(out.len() + 1, block.terminator.as_ref().unwrap().span)
                    .map_err(|d| d.message)?;
                match &inputs[target.0] {
                    Some(old) if old != &out => {
                        return Err(
                            "match commitment evidence differs across CFG predecessors".into()
                        );
                    }
                    Some(_) => {}
                    None => {
                        inputs[target.0] = Some(out);
                        pending.push_back(target.0);
                    }
                }
            }
        }
    }
    Ok(inputs)
}
/// Expand only analysis effects, after independent commitment validation. The
/// native IR retains its atomic binding operation. Synthetic loan identities
/// cannot collide with source operands and carry the selected arm boundary.
pub(crate) fn loan_function(
    f: &Function,
) -> Result<(Function, std::collections::BTreeMap<usize, usize>), String> {
    let normalized = crate::indexed::authorization(f);
    let mut out = normalized.clone();
    let mut boundaries = std::collections::BTreeMap::new();
    let mut next = f
        .blocks
        .iter()
        .flat_map(|b| &b.instructions)
        .filter_map(|i| i.result)
        .map(|v| v.id.0)
        .max()
        .map_or(Some(0), |v| v.checked_add(1))
        .ok_or("pattern loan identity overflow")?;
    let mut work = patterns::Budget::default();
    for ((target, original), normalized) in
        out.blocks.iter_mut().zip(&f.blocks).zip(&normalized.blocks)
    {
        let mut instructions = Vec::new();
        for (i, normal) in original.instructions.iter().zip(&normalized.instructions) {
            work.charge(1, i.span).map_err(|d| d.message)?;
            instructions.push(normal.clone());
            if let InstructionKind::MatchCapture(c) = &i.kind
                && !matches!(c.source, crate::enums::ObservationSource::Value(_))
            {
                work.charge(1, i.span).map_err(|d| d.message)?;
                instructions.push(i.clone());
            }
            if let InstructionKind::MatchBind {
                capture, bindings, ..
            } = &i.kind
            {
                let c = crate::advanced_ir::capture(f, *capture)?;
                for binding in bindings {
                    if binding.access == Access::Value {
                        continue;
                    }
                    work.charge(2, i.span).map_err(|d| d.message)?;
                    let mutable = binding.access == Access::Exclusive;
                    let kind = match c.source {
                        crate::enums::ObservationSource::Place { place, field } => {
                            InstructionKind::Borrow {
                                place,
                                field: field.append(binding.path).map_err(str::to_owned)?,
                                mutable,
                            }
                        }
                        crate::enums::ObservationSource::Reference { reference, field } => {
                            InstructionKind::Reborrow {
                                parent: reference,
                                field: field.append(binding.path).map_err(str::to_owned)?,
                                mutable,
                            }
                        }
                        _ => return Err("payload loans require stable existing storage".into()),
                    };
                    let id = ValueId(next);
                    next = next
                        .checked_add(1)
                        .ok_or("pattern loan identity overflow")?;
                    boundaries.insert(id.0, i.scope);
                    instructions.push(Instruction {
                        kind,
                        result: Some(Value {
                            id,
                            ty: f.places[binding.place.0].ty,
                        }),
                        ..i.clone()
                    });
                    instructions.push(Instruction {
                        kind: InstructionKind::Store {
                            place: binding.place,
                            value: id,
                        },
                        result: None,
                        ..i.clone()
                    });
                }
            }
        }
        target.instructions = instructions;
    }
    Ok((out, boundaries))
}
