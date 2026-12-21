//! Selection evidence is linear in CFG structure: capture, dispatch, then an
//! immediate arm-entry binding. No intervening operation may mutate its source.
use crate::{
    aggregate::{Capabilities, Types},
    ir::*,
    semantic::Type,
};
use std::collections::{HashMap, HashSet};
pub(crate) fn validate(f: &Function, types: Types<'_>, caps: &Capabilities) -> Result<(), String> {
    let error = || "invalid or stale enum selection/binding evidence".to_owned();
    let mut predecessors = vec![HashSet::new(); f.blocks.len()];
    for (i, b) in f.blocks.iter().enumerate() {
        for target in b.terminator.as_ref().ok_or_else(error)?.kind.successors() {
            predecessors.get_mut(target.0).ok_or_else(error)?.insert(i);
        }
    }
    let mut accepted = HashSet::new();
    let mut selections = HashMap::new();
    for (bid, b) in f.blocks.iter().enumerate() {
        let term = b.terminator.as_ref().ok_or_else(error)?;
        let TerminatorKind::EnumSwitch { selection, targets } = &term.kind else {
            continue;
        };
        let last = b.instructions.last().ok_or_else(error)?;
        let Some(Value {
            id,
            ty: Type::EnumSelection(n, consuming),
        }) = last.result
        else {
            return Err(error());
        };
        if id != *selection
            || last.scope != term.scope
            || !matches!(last.kind, InstructionKind::EnumSelect { .. })
        {
            return Err(error());
        }
        let variants = types
            .structs
            .get(n)
            .and_then(|n| n.variants.as_ref())
            .ok_or_else(error)?;
        if targets.len() != variants.len() || selections.insert(id, bid).is_some() {
            return Err(error());
        }
        let mut grouped = HashMap::<BlockId, Vec<usize>>::new();
        for (v, target) in targets.iter().enumerate() {
            grouped.entry(*target).or_default().push(v);
        }
        for (target, cases) in grouped {
            if predecessors[target.0] != HashSet::from([bid]) {
                return Err(error());
            }
            let arm = &f.blocks[target.0];
            let mut instructions = arm.instructions.iter().enumerate();
            let (_, enter) = instructions.next().ok_or_else(error)?;
            let InstructionKind::EnterScope(scope) = enter.kind else {
                return Err(error());
            };
            if enter.scope != scope {
                return Err(error());
            }
            if f.scopes.get(scope).and_then(|s| s.parent) != Some(term.scope) {
                return Err(error());
            }
            let mut declared = Vec::new();
            let (index, binding) = loop {
                let (i, inst) = instructions.next().ok_or_else(error)?;
                if let InstructionKind::Declare(p) = inst.kind {
                    if inst.scope != scope {
                        return Err(error());
                    }
                    declared.push(p);
                } else {
                    break (i, inst);
                }
            };
            let InstructionKind::EnumBind {
                selection: used,
                variant,
                bindings,
            } = &binding.kind
            else {
                return Err(error());
            };
            if *used != id || binding.scope != scope {
                return Err(error());
            }
            let fields = if let Some(v) = variant {
                if cases != [*v] {
                    return Err(error());
                }
                &variants.get(*v).ok_or_else(error)?.fields[..]
            } else {
                if consuming || !bindings.is_empty() {
                    return Err(error());
                }
                &[]
            };
            if bindings.len() != fields.len()
                || declared != bindings.iter().flatten().copied().collect::<Vec<_>>()
            {
                return Err(error());
            }
            let mut unique = HashSet::new();
            for (binding, (_, ty)) in bindings.iter().zip(fields) {
                match binding {
                    Some(p) => {
                        let place = f.places.get(p.0).ok_or_else(error)?;
                        if !unique.insert(*p)
                            || place.kind != PlaceKind::Local
                            || place.scope != scope
                            || place.ty != *ty
                            || (!consuming && !caps.get(*ty).copy)
                        {
                            return Err(error());
                        }
                    }
                    None if consuming => return Err(error()),
                    None => {}
                }
            }
            if !accepted.insert((target.0, index)) {
                return Err(error());
            }
        }
    }
    for (bid, b) in f.blocks.iter().enumerate() {
        for (i, inst) in b.instructions.iter().enumerate() {
            match &inst.kind {
                InstructionKind::EnumBind { .. } if !accepted.contains(&(bid, i)) => {
                    return Err(error());
                }
                InstructionKind::EnumSelect { .. }
                    if inst
                        .result
                        .is_none_or(|v| selections.get(&v.id) != Some(&bid)) =>
                {
                    return Err(error());
                }
                _ => {}
            }
            if inst
                .result
                .is_some_and(|v| matches!(v.ty, Type::EnumSelection(..)))
                && !matches!(inst.kind, InstructionKind::EnumSelect { .. })
            {
                return Err(error());
            }
        }
    }
    Ok(())
}
