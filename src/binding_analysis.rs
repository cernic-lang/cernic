//! Shared source/IR analysis. Fixed points are computed before reporting errors.
use crate::{
    diagnostics::{Diagnostic, Phase},
    ir::*,
    source::Span,
};
const INACTIVE: u8 = 1;
const VACANT: u8 = 2;
const INITIALIZED: u8 = 4;
const MOVED: u8 = 8;
// Independent may facts for protection: joins retain both alternatives.
// Definitely protected means PROTECTED present and UNPROTECTED absent.
const PROTECTED: u8 = 16;
const UNPROTECTED: u8 = 32;
const PROTECTION: u8 = PROTECTED | UNPROTECTED;
fn error(span: Span, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Phase::Semantic, span, message)
}

pub(crate) fn analyze(f: &Function) -> Result<(), Diagnostic> {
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
                InstructionKind::Declare(p)
                | InstructionKind::Move(p)
                | InstructionKind::Protect(p)
                | InstructionKind::Field { owner: p, .. }
                | InstructionKind::Load(p)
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
        for i in &block.instructions {
            if matches!(i.kind, InstructionKind::ExitScope(_))
                && state.iter().any(|s| s & PROTECTED != 0)
            {
                return Err(error(
                    i.span,
                    "outstanding destination protection at scope exit",
                ));
            }
            if let InstructionKind::Store { place, .. } = i.kind
                && state[place.0] & PROTECTED != 0
                && state[place.0] & UNPROTECTED != 0
            {
                return Err(error(
                    i.span,
                    "destination protection is not established on every incoming path",
                ));
            }
            if let InstructionKind::Protect(p) = i.kind {
                match f.places[p.0].kind {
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
                if state[p.0] & PROTECTED != 0 {
                    return Err(error(i.span, "assignment destination already protected"));
                }
            }
            if let InstructionKind::Move(p) = i.kind
                && state[p.0] & PROTECTED != 0
            {
                return Err(error(
                    i.span,
                    "cannot move protected assignment destination",
                ));
            }
            let (p, read, declare) = match i.kind {
                InstructionKind::Load(p)
                | InstructionKind::Move(p)
                | InstructionKind::Field { owner: p, .. } => (p, true, false),
                InstructionKind::Store { place, .. } => (place, false, false),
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
                        format!("read of possibly moved-from binding '{name}'")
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
        if matches!(term.kind, TerminatorKind::Return(_))
            && state.iter().any(|s| s & PROTECTED != 0)
        {
            return Err(error(
                term.span,
                "outstanding destination protection at function return",
            ));
        }
    }
    Ok(())
}
fn transfer(f: &Function, i: &Instruction, state: &mut [u8]) {
    match i.kind {
        InstructionKind::Declare(p) => state[p.0] = VACANT | UNPROTECTED,
        InstructionKind::Protect(p) => state[p.0] = (state[p.0] & !UNPROTECTED) | PROTECTED,
        InstructionKind::Move(p) => state[p.0] = MOVED | (state[p.0] & PROTECTION),
        InstructionKind::Store { place, .. } => state[place.0] = INITIALIZED | UNPROTECTED,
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
