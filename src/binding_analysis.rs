//! Shared source/IR analysis. Fixed points are computed before reporting errors.
use crate::aggregate::ProjectionPath;
use crate::{
    diagnostics::{Diagnostic, Phase},
    ir::*,
    source::Span,
};
pub(crate) const INACTIVE: u8 = 1;
const VACANT: u8 = 2;
pub(crate) const INITIALIZED: u8 = 4;
const MOVED: u8 = 8;
// Independent may facts for protection: joins retain both alternatives.
// Definitely protected means PROTECTED present and UNPROTECTED absent.
pub(crate) const PROTECTED: u8 = 16;
const UNPROTECTED: u8 = 32;
pub(crate) const REF_PROTECTED: u8 = 64;
pub(crate) const FIELD_PROTECTED: u8 = 128;
const ANY_PROTECTED: u8 = PROTECTED | REF_PROTECTED | FIELD_PROTECTED;
pub(crate) const PROTECTION: u8 = ANY_PROTECTED | UNPROTECTED;
fn error(span: Span, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Phase::Semantic, span, message)
}

pub(crate) struct Analysis {
    pub protections: Vec<ProtectionState>,
    pub inputs: Vec<Vec<u8>>,
    pub reachable: Vec<bool>,
}
pub(crate) fn needs_drop(
    ty: crate::semantic::Type,
    structs: &crate::aggregate::Capabilities,
) -> bool {
    structs.get(ty).needs_drop
}
/// Places retain lexical declaration identities; parameter order is explicit in
/// their kind and does not depend on the physical order of place storage.
pub(crate) fn cleanup_order(f: &Function, id: usize) -> (u8, usize) {
    match f.places[id].kind {
        PlaceKind::Parameter(index) => (0, index),
        PlaceKind::Receiver => (0, 0),
        PlaceKind::Local => (1, id),
        PlaceKind::Internal => (2, id),
    }
}
pub(crate) fn analyze(
    f: &Function,
    cleanup: Option<&crate::aggregate::Capabilities>,
) -> Result<Analysis, Diagnostic> {
    let authorized;
    let f = if f.accesses.is_empty() && !crate::enums::has_observations(f) {
        f
    } else {
        authorized = crate::indexed::authorization(f);
        &authorized
    };
    // Scope stacks must agree exactly across every reachable CFG edge. Unlike
    // initialization facts, this is a structural invariant, not a lattice join.
    let mut scopes = vec![None; f.blocks.len()];
    scopes[f.entry.0] = Some(0usize);
    let mut work = vec![f.entry.0];
    while let Some(b) = work.pop() {
        let mut scope = scopes[b].unwrap();
        for i in &f.blocks[b].instructions {
            match i.kind {
                InstructionKind::EnterScope(s) => {
                    if f.scopes[s].parent != Some(scope) {
                        return Err(error(i.span, "invalid scope entry transition"));
                    }
                    scope = s;
                }
                InstructionKind::ExitScope(s) if (s != scope || s == 0) => {
                    return Err(error(i.span, "invalid scope exit transition"));
                }
                _ => {}
            }
            if i.scope != scope {
                return Err(error(i.span, "instruction outside its lexical scope"));
            }
            let place = match i.kind {
                InstructionKind::Borrow { place: p, .. }
                | InstructionKind::Reborrow { parent: p, .. }
                | InstructionKind::ReadRef { reference: p, .. }
                | InstructionKind::WriteRef { reference: p, .. }
                | InstructionKind::ProtectRef(p)
                | InstructionKind::ProtectRefField { reference: p, .. }
                | InstructionKind::ProtectField { place: p, .. }
                | InstructionKind::WriteField { owner: p, .. }
                | InstructionKind::Declare(p)
                | InstructionKind::Receiver(p)
                | InstructionKind::Destroy(p)
                | InstructionKind::Cleanup(p)
                | InstructionKind::CleanupIf(p)
                | InstructionKind::Move(p)
                | InstructionKind::Protect(p)
                | InstructionKind::Field { owner: p, .. }
                | InstructionKind::Load(p)
                | InstructionKind::Length(p)
                | InstructionKind::Replace { place: p, .. }
                | InstructionKind::Initialize { place: p, .. }
                | InstructionKind::Store { place: p, .. } => Some(p),
                _ => None,
            };
            if let Some(p) = place {
                let mut ancestor = Some(scope);
                while ancestor.is_some() && ancestor != Some(f.places[p.0].scope) {
                    ancestor = f.scopes[ancestor.unwrap()].parent;
                }
                if ancestor.is_none() {
                    return Err(error(i.span, "place outside its lexical scope"));
                }
                if matches!(i.kind, InstructionKind::Declare(_)) && f.places[p.0].scope != scope {
                    return Err(error(i.span, "declaration outside its lexical scope"));
                }
            }
            if let InstructionKind::ExitScope(s) = i.kind {
                scope = f.scopes[s].parent.unwrap();
            }
        }
        let term = f.blocks[b].terminator.as_ref().unwrap();
        if term.scope != scope {
            return Err(error(term.span, "terminator outside its lexical scope"));
        }
        if matches!(term.kind, TerminatorKind::Return(_)) && scope != 0 {
            return Err(error(term.span, "return must exit lexical scopes"));
        }
        for next in term.kind.successors() {
            match scopes[next.0] {
                Some(previous) if previous != scope => {
                    return Err(error(
                        term.span,
                        "inconsistent scope transition at control-flow join",
                    ));
                }
                None => {
                    scopes[next.0] = Some(scope);
                    work.push(next.0);
                }
                _ => {}
            }
        }
    }
    let mut inputs = vec![vec![0; f.places.len()]; f.blocks.len()];
    let entry: Vec<_> = f
        .places
        .iter()
        .map(|p| {
            if p.scope == 0 && p.kind != PlaceKind::Local {
                VACANT | UNPROTECTED
            } else {
                INACTIVE | UNPROTECTED
            }
        })
        .collect();
    inputs[f.entry.0] = entry;
    let mut work = vec![f.entry.0];
    let mut visited = vec![false; f.blocks.len()];
    while let Some(b) = work.pop() {
        visited[b] = true;
        let mut state = inputs[b].clone();
        for i in &f.blocks[b].instructions {
            transfer(f, i, &mut state);
        }
        for next in f.blocks[b].terminator.as_ref().unwrap().kind.successors() {
            let mut changed = false;
            for (incoming, outgoing) in inputs[next.0].iter_mut().zip(&state) {
                let joined = *incoming | outgoing;
                changed |= joined != *incoming;
                *incoming = joined;
            }
            if changed || !visited[next.0] {
                work.push(next.0);
            }
        }
    }
    for (b, block) in f.blocks.iter().enumerate() {
        if !visited[b] {
            continue;
        }
        let mut state = inputs[b].clone();
        for (index, i) in block.instructions.iter().enumerate() {
            if let InstructionKind::MatchBind { bindings, .. } = &i.kind {
                for b in bindings {
                    if state[b.place.0] & !PROTECTION != VACANT
                        || state[b.place.0] & ANY_PROTECTED != 0
                    {
                        return Err(error(
                            i.span,
                            "pattern binding requires a fresh active destination",
                        ));
                    }
                }
            }
            if let InstructionKind::EnumBind { bindings, .. } = &i.kind {
                for p in bindings.iter().flatten() {
                    if state[p.0] & !PROTECTION != VACANT || state[p.0] & ANY_PROTECTED != 0 {
                        return Err(error(
                            i.span,
                            "enum binding requires a fresh active destination",
                        ));
                    }
                }
            }
            if let InstructionKind::Receiver(p) = i.kind
                && state[p.0] & !PROTECTION != VACANT
            {
                return Err(error(
                    i.span,
                    "receiver initialization must occur exactly once",
                ));
            }
            if let Some(structs) = cleanup {
                validate_cleanup(f, structs, block, index, &state)?;
            }
            if let InstructionKind::ExitScope(scope) = i.kind
                && f.places
                    .iter()
                    .zip(&state)
                    .any(|(p, s)| p.scope == scope && s & ANY_PROTECTED != 0)
            {
                return Err(error(
                    i.span,
                    "outstanding destination protection at scope exit",
                ));
            }
            if let InstructionKind::Store { place, .. }
            | InstructionKind::Initialize { place, .. }
            | InstructionKind::Replace { place, .. } = i.kind
                && state[place.0] & PROTECTED != 0
                && state[place.0] & UNPROTECTED != 0
            {
                return Err(error(
                    i.span,
                    "destination protection is not established on every incoming path",
                ));
            }
            if let InstructionKind::Store { place, .. }
            | InstructionKind::Initialize { place, .. }
            | InstructionKind::Replace { place, .. } = i.kind
                && state[place.0] & (REF_PROTECTED | FIELD_PROTECTED) != 0
            {
                return Err(error(
                    i.span,
                    "cannot replace a protected reference descriptor",
                ));
            }
            if let InstructionKind::ProtectField { place, .. }
            | InstructionKind::ProtectRefField {
                reference: place, ..
            } = i.kind
                && state[place.0] & ANY_PROTECTED != 0
            {
                return Err(error(i.span, "destination already protected"));
            }
            if let InstructionKind::WriteField { owner, .. } = i.kind
                && state[owner.0] & PROTECTION != FIELD_PROTECTED
            {
                return Err(error(
                    i.span,
                    "field write requires definite destination protection",
                ));
            }
            if let InstructionKind::WriteRef { reference, .. } = i.kind
                && state[reference.0] & PROTECTION != REF_PROTECTED
            {
                return Err(error(
                    i.span,
                    "borrowed write requires definite destination protection",
                ));
            }
            if let InstructionKind::ProtectRef(place) = i.kind
                && state[place.0] & ANY_PROTECTED != 0
            {
                return Err(error(
                    i.span,
                    "cannot exclusively borrow or protect a protected destination",
                ));
            }
            if let InstructionKind::Protect(p) = i.kind {
                match f.places[p.0].kind {
                    PlaceKind::Receiver => {
                        return Err(error(i.span, "cannot replace destructor receiver"));
                    }
                    PlaceKind::Local => {}
                    PlaceKind::Parameter(_) => {
                        return Err(error(
                            i.span,
                            "cannot assign to immutable binding: parameter is not a protection destination",
                        ));
                    }
                    PlaceKind::Internal => {
                        return Err(error(
                            i.span,
                            "internal temporary is not a protection destination",
                        ));
                    }
                }
                if state[p.0] & INACTIVE != 0 {
                    return Err(error(i.span, "cannot protect inactive place"));
                }
                if state[p.0] & ANY_PROTECTED != 0 {
                    return Err(error(i.span, "assignment destination already protected"));
                }
            }
            if let InstructionKind::Move(p)
            | InstructionKind::Destroy(p)
            | InstructionKind::Cleanup(p)
            | InstructionKind::CleanupIf(p) = i.kind
                && state[p.0] & ANY_PROTECTED != 0
            {
                return Err(error(
                    i.span,
                    if matches!(i.kind, InstructionKind::Move(_)) {
                        "cannot move protected assignment destination"
                    } else {
                        "cannot destroy protected assignment destination"
                    },
                ));
            }
            if let InstructionKind::CleanupIf(_) = i.kind {
                transfer(f, i, &mut state);
                continue;
            }
            if let InstructionKind::Length(p) = i.kind {
                if state[p.0] & INACTIVE != 0 {
                    return Err(error(i.span, "inactive length-query binding"));
                }
                if f.places[p.0].ty.referent().is_some() && state[p.0] & !PROTECTION != INITIALIZED
                {
                    return Err(error(
                        i.span,
                        "length query requires an initialized reference descriptor; it may be moved-from or destroyed",
                    ));
                }
                continue;
            }
            let (p, read, declare) = match i.kind {
                InstructionKind::Borrow { place: p, .. }
                | InstructionKind::Reborrow { parent: p, .. }
                | InstructionKind::ReadRef { reference: p, .. }
                | InstructionKind::WriteRef { reference: p, .. }
                | InstructionKind::ProtectRef(p)
                | InstructionKind::ProtectRefField { reference: p, .. }
                | InstructionKind::ProtectField { place: p, .. }
                | InstructionKind::WriteField { owner: p, .. }
                | InstructionKind::Load(p)
                | InstructionKind::Destroy(p)
                | InstructionKind::Cleanup(p)
                | InstructionKind::CleanupIf(p)
                | InstructionKind::Move(p)
                | InstructionKind::Field { owner: p, .. } => (p, true, false),
                InstructionKind::Store { place, .. }
                | InstructionKind::Initialize { place, .. }
                | InstructionKind::Replace { place, .. } => (place, false, false),
                InstructionKind::Declare(p) => (p, false, true),
                _ => {
                    transfer(f, i, &mut state);
                    continue;
                }
            };
            let name = f.places[p.0]
                .name
                .as_deref()
                .unwrap_or("internal temporary");
            if declare {
                if state[p.0] & !PROTECTION != INACTIVE {
                    return Err(error(i.span, format!("binding '{name}' is already active")));
                }
            } else if state[p.0] & INACTIVE != 0 {
                return Err(error(i.span, format!("inactive place '{name}'")));
            } else if read && state[p.0] & !PROTECTION != INITIALIZED {
                return Err(error(
                    i.span,
                    if state[p.0] & MOVED != 0 {
                        format!("read of possibly moved-from or destroyed binding '{name}'")
                    } else {
                        format!("read of uninitialized place '{name}'")
                    },
                ));
            } else if !read
                && f.places[p.0].kind == PlaceKind::Local
                && state[p.0] & (INITIALIZED | MOVED) != 0
                && (state[p.0] & PROTECTED == 0 || state[p.0] & UNPROTECTED != 0)
            {
                return Err(error(
                    i.span,
                    "replacement or reinitialization requires protected destination",
                ));
            } else if !read && !f.places[p.0].mutable && state[p.0] & (INITIALIZED | MOVED) != 0 {
                return Err(error(
                    i.span,
                    format!("cannot assign to immutable binding '{name}': previously initialized"),
                ));
            }
            transfer(f, i, &mut state);
        }
        let term = block.terminator.as_ref().unwrap();
        if let Some(structs) = cleanup
            && matches!(term.kind, TerminatorKind::Return(_))
            && f.places.iter().zip(&state).any(|(p, s)| {
                p.kind != PlaceKind::Receiver && needs_drop(p.ty, structs) && s & INITIALIZED != 0
            })
        {
            return Err(error(
                term.span,
                "outstanding destruction obligation at function return",
            ));
        }
        if matches!(term.kind, TerminatorKind::Return(_))
            && state.iter().any(|s| s & ANY_PROTECTED != 0)
        {
            return Err(error(
                term.span,
                "outstanding destination protection at function return",
            ));
        }
    }
    let protections = analyze_protections(f, &visited)?;
    Ok(Analysis {
        protections,
        inputs,
        reachable: visited,
    })
}
pub(crate) fn transfer(f: &Function, i: &Instruction, state: &mut [u8]) {
    let projected;
    let i = if let Some(kind) = crate::indexed::protection_effect(f, &i.kind) {
        projected = Instruction { kind, ..i.clone() };
        &projected
    } else {
        i
    };

    if let InstructionKind::MatchBind { bindings, .. } = &i.kind {
        for b in bindings {
            state[b.place.0] = INITIALIZED | UNPROTECTED;
        }
        return;
    }
    if let InstructionKind::EnumBind { bindings, .. } = &i.kind {
        for p in bindings.iter().flatten() {
            state[p.0] = INITIALIZED | UNPROTECTED;
        }
        return;
    }
    match i.kind {
        InstructionKind::Declare(p) => state[p.0] = VACANT | UNPROTECTED,
        InstructionKind::Protect(p) => state[p.0] = (state[p.0] & !UNPROTECTED) | PROTECTED,
        InstructionKind::ProtectField { place: p, .. } => {
            state[p.0] = (state[p.0] & !UNPROTECTED) | FIELD_PROTECTED
        }
        InstructionKind::ProtectRefField { reference: p, .. } | InstructionKind::ProtectRef(p) => {
            state[p.0] = (state[p.0] & !UNPROTECTED) | REF_PROTECTED
        }
        InstructionKind::Move(p) => state[p.0] = MOVED | (state[p.0] & PROTECTION),
        InstructionKind::Destroy(p) | InstructionKind::Cleanup(p) => {
            state[p.0] = MOVED | (state[p.0] & PROTECTION)
        }
        InstructionKind::CleanupIf(p) => {
            if state[p.0] & INITIALIZED != 0 {
                state[p.0] = (state[p.0] & !INITIALIZED) | MOVED;
            }
        }
        InstructionKind::WriteField {
            owner: reference, ..
        }
        | InstructionKind::WriteRef { reference, .. } => {
            state[reference.0] = (state[reference.0] & !PROTECTION) | UNPROTECTED
        }
        InstructionKind::Receiver(p) => state[p.0] = INITIALIZED | UNPROTECTED,
        InstructionKind::Store { place, .. }
        | InstructionKind::Initialize { place, .. }
        | InstructionKind::Replace { place, .. } => state[place.0] = INITIALIZED | UNPROTECTED,
        InstructionKind::EnterScope(s) | InstructionKind::ExitScope(s) => {
            for (p, value) in f.places.iter().zip(state) {
                let mut ancestor = Some(p.scope);
                while let Some(a) = ancestor {
                    if a == s {
                        *value = if matches!(i.kind, InstructionKind::EnterScope(_))
                            && p.scope == s
                            && p.kind == PlaceKind::Internal
                        {
                            VACANT | UNPROTECTED
                        } else {
                            INACTIVE | UNPROTECTED
                        };
                        break;
                    }
                    ancestor = f.scopes[a].parent;
                }
            }
        }
        _ => {}
    }
}

fn validate_cleanup(
    f: &Function,
    structs: &crate::aggregate::Capabilities,
    block: &BasicBlock,
    index: usize,
    state: &[u8],
) -> Result<(), Diagnostic> {
    let i = &block.instructions[index];
    match i.kind {
        InstructionKind::EndExpression => {
            if f.places.iter().zip(state).any(|(p, s)| {
                p.kind == PlaceKind::Internal && needs_drop(p.ty, structs) && s & INITIALIZED != 0
            }) {
                return Err(error(
                    i.span,
                    "outstanding temporary owner at full-expression boundary",
                ));
            }
        }
        InstructionKind::Store { place, .. } if needs_drop(f.places[place.0].ty, structs) => {
            return Err(error(
                i.span,
                "generic store cannot install a destructible owner",
            ));
        }
        InstructionKind::Initialize { place, .. } if state[place.0] & INITIALIZED != 0 => {
            return Err(error(i.span, "initialization would overwrite a live owner"));
        }
        InstructionKind::Replace {
            place, conditional, ..
        } => {
            if !needs_drop(f.places[place.0].ty, structs) || state[place.0] & INITIALIZED == 0 {
                return Err(error(
                    i.span,
                    "replacement requires an outstanding destruction obligation",
                ));
            }
            if (state[place.0] & !PROTECTION != INITIALIZED) != conditional {
                return Err(error(
                    i.span,
                    "replacement occupancy mode disagrees with incoming paths",
                ));
            }
            if state[place.0] & PROTECTION != PROTECTED {
                return Err(error(
                    i.span,
                    "replacement requires definite destination protection",
                ));
            }
        }
        InstructionKind::Cleanup(p) | InstructionKind::CleanupIf(p) => {
            if !needs_drop(f.places[p.0].ty, structs) || f.places[p.0].kind == PlaceKind::Receiver {
                return Err(error(i.span, "invalid automatic cleanup owner"));
            }
            if matches!(i.kind, InstructionKind::CleanupIf(_))
                && (state[p.0] & INITIALIZED == 0
                    || state[p.0] & !PROTECTION == INITIALIZED
                    || state[p.0] & INACTIVE != 0)
            {
                return Err(error(
                    i.span,
                    "conditional cleanup requires mixed active occupancy",
                ));
            }
            let suffix = &block.instructions[index + 1..];
            let next = suffix.iter().find(|i| {
                !matches!(
                    i.kind,
                    InstructionKind::Cleanup(_) | InstructionKind::CleanupIf(_)
                )
            });
            let exit = match next {
                Some(Instruction {
                    kind: InstructionKind::ExitScope(s),
                    ..
                }) => *s,
                None if matches!(
                    block.terminator.as_ref().unwrap().kind,
                    TerminatorKind::Return(_)
                ) =>
                {
                    0
                }
                _ => {
                    return Err(error(
                        i.span,
                        "automatic cleanup must immediately precede scope exit or return",
                    ));
                }
            };
            if f.places[p.0].scope != exit {
                return Err(error(i.span, "cleanup of a scope that remains active"));
            }
            if f.places.iter().enumerate().any(|(id, place)| {
                place.scope == exit
                    && cleanup_order(f, id) > cleanup_order(f, p.0)
                    && place.kind != PlaceKind::Receiver
                    && needs_drop(place.ty, structs)
                    && state[id] & INITIALIZED != 0
            }) {
                return Err(error(i.span, "cleanup violates reverse declaration order"));
            }
        }
        InstructionKind::ExitScope(scope)
            if f.places.iter().zip(state).any(|(p, s)| {
                p.scope == scope && needs_drop(p.ty, structs) && s & INITIALIZED != 0
            }) =>
        {
            return Err(error(
                i.span,
                "outstanding destruction obligation at scope exit",
            ));
        }
        _ => {}
    }
    Ok(())
}

/// Precise may alternatives complement occupancy flags. None means unprotected;
/// retaining it at a join prevents possible protection becoming definite.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Protection {
    // The pending assignment must discharge in this scope, before it exits.
    pub scope: usize,
    pub borrowed: bool,
    pub field: ProjectionPath,
}
pub(crate) type ProtectionState = Vec<std::collections::BTreeSet<Option<Protection>>>;
pub(crate) fn transfer_protection(f: &Function, i: &Instruction, state: &mut ProtectionState) {
    let projected;
    let i = if let Some(kind) = crate::indexed::protection_effect(f, &i.kind) {
        projected = Instruction { kind, ..i.clone() };
        &projected
    } else {
        i
    };

    let installation = match i.kind {
        InstructionKind::Protect(p) => Some((
            p,
            Some(Protection {
                scope: i.scope,
                borrowed: false,
                field: ProjectionPath::EMPTY,
            }),
        )),
        InstructionKind::ProtectRef(p) => Some((
            p,
            Some(Protection {
                scope: i.scope,
                borrowed: true,
                field: ProjectionPath::EMPTY,
            }),
        )),
        InstructionKind::ProtectField { place, field } => Some((
            place,
            Some(Protection {
                scope: i.scope,
                borrowed: false,
                field,
            }),
        )),
        InstructionKind::ProtectRefField { reference, field } => Some((
            reference,
            Some(Protection {
                scope: i.scope,
                borrowed: true,
                field,
            }),
        )),
        InstructionKind::WriteField { owner: place, .. }
        | InstructionKind::WriteRef {
            reference: place, ..
        }
        | InstructionKind::Store { place, .. }
        | InstructionKind::Initialize { place, .. }
        | InstructionKind::Replace { place, .. } => Some((place, None)),
        _ => None,
    };
    if let Some((p, protection)) = installation {
        state[p.0] = [protection].into();
    }
    if let InstructionKind::EnterScope(s) | InstructionKind::ExitScope(s) = i.kind {
        for (p, set) in f.places.iter().zip(state) {
            let mut scope = Some(p.scope);
            while let Some(id) = scope {
                if id == s {
                    *set = [None].into();
                    break;
                }
                scope = f.scopes[id].parent;
            }
        }
    }
}
fn analyze_protections(
    f: &Function,
    reachable: &[bool],
) -> Result<Vec<ProtectionState>, Diagnostic> {
    let mut inputs = vec![vec![std::collections::BTreeSet::new(); f.places.len()]; f.blocks.len()];
    inputs[f.entry.0] = vec![[None].into(); f.places.len()];
    // Scope-qualified alternatives use the existing checked-destination scale.
    // Charge retained/copied alternatives before growing sets or cloning state.
    let mut work = 0usize;
    loop {
        let mut changed = false;
        for (bid, block) in f.blocks.iter().enumerate() {
            if !reachable[bid] {
                continue;
            }
            charge_protections(&mut work, &inputs[bid], f.span)?;
            let mut state = inputs[bid].clone();
            for i in &block.instructions {
                if matches!(
                    i.kind,
                    InstructionKind::Protect(_)
                        | InstructionKind::ProtectRef(_)
                        | InstructionKind::ProtectField { .. }
                        | InstructionKind::ProtectRefField { .. }
                ) {
                    charge_protection_work(&mut work, 1, i.span)?;
                }
                transfer_protection(f, i, &mut state);
            }
            for next in block.terminator.as_ref().unwrap().kind.successors() {
                for (out, incoming) in state.iter().zip(&mut inputs[next.0]) {
                    charge_protection_work(&mut work, out.iter().flatten().count(), f.span)?;
                    let before = incoming.len();
                    incoming.extend(out);
                    changed |= before != incoming.len();
                }
            }
        }
        if !changed {
            break;
        }
    }
    for (bid, block) in f.blocks.iter().enumerate() {
        if !reachable[bid] {
            continue;
        }
        charge_protections(&mut work, &inputs[bid], f.span)?;
        let mut state = inputs[bid].clone();
        for i in &block.instructions {
            if matches!(
                i.kind,
                InstructionKind::ExitScope(_) | InstructionKind::EndExpression
            ) {
                charge_protections(&mut work, &state, i.span)?;
            }
            if let InstructionKind::ExitScope(scope) = i.kind
                && state
                    .iter()
                    .flat_map(|set| set.iter().flatten())
                    .any(|p| p.scope == scope)
            {
                return Err(error(
                    i.span,
                    "outstanding destination protection at scope exit",
                ));
            }
            if matches!(i.kind, InstructionKind::EndExpression)
                && state.iter().any(|set| set.iter().any(Option::is_some))
            {
                return Err(error(
                    i.span,
                    "outstanding destination protection at full-expression boundary",
                ));
            }
            let discharge = match i.kind {
                InstructionKind::WriteField { owner, field, .. } => Some((
                    owner,
                    Protection {
                        scope: i.scope,
                        borrowed: false,
                        field,
                    },
                )),
                InstructionKind::WriteRef {
                    reference, field, ..
                } => Some((
                    reference,
                    Protection {
                        scope: i.scope,
                        borrowed: true,
                        field,
                    },
                )),
                InstructionKind::Store { place, .. }
                | InstructionKind::Initialize { place, .. }
                | InstructionKind::Replace { place, .. }
                    if state[place.0].iter().any(Option::is_some) =>
                {
                    Some((
                        place,
                        Protection {
                            scope: i.scope,
                            borrowed: false,
                            field: ProjectionPath::EMPTY,
                        },
                    ))
                }
                _ => None,
            };
            if let Some((p, required)) = discharge
                && state[p.0] != [Some(required)].into()
            {
                return Err(error(
                    i.span,
                    "write requires definite matching protected region and establishment scope",
                ));
            }
            transfer_protection(f, i, &mut state);
        }
    }
    Ok(inputs)
}

fn charge_protection_work(used: &mut usize, count: usize, span: Span) -> Result<(), Diagnostic> {
    let next = used
        .checked_add(count)
        .filter(|n| *n <= crate::indexed::MAX_STATE_UNITS)
        .ok_or_else(|| {
            error(
                span,
                "destination protection analysis resource limit exceeded (262144)",
            )
        })?;
    *used = next;
    Ok(())
}
fn charge_protections(
    used: &mut usize,
    state: &ProtectionState,
    span: Span,
) -> Result<(), Diagnostic> {
    for set in state {
        charge_protection_work(used, set.iter().flatten().count(), span)?;
    }
    Ok(())
}
#[cfg(test)]
mod protection_budget_tests {
    use super::*;
    #[test]
    fn scoped_protection_work_is_checked_and_transactional() {
        let span = Span::new(0, 1);
        let mut used = 0;
        charge_protection_work(&mut used, crate::indexed::MAX_STATE_UNITS, span).unwrap();
        assert!(charge_protection_work(&mut used, 1, span).is_err());
        assert_eq!(used, crate::indexed::MAX_STATE_UNITS);
        assert!(charge_protection_work(&mut used, usize::MAX, span).is_err());
        assert_eq!(used, crate::indexed::MAX_STATE_UNITS);
        used = usize::MAX;
        assert!(charge_protection_work(&mut used, 1, span).is_err());
        assert_eq!(used, usize::MAX);
    }
}
