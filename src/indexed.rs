//! Transient checked access plans. These are not reference values or owners.
use crate::{
    aggregate::{ProjectionPath, ProjectionStep, Types},
    ir::*,
    semantic::Type,
};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Fixed(ProjectionStep),
    Runtime,
}
#[derive(Debug, Clone)]
pub struct AccessPlan {
    pub root: PlaceId,
    pub path: Box<[Step]>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AccessId(pub usize);
impl AccessPlan {
    pub fn prefix(&self) -> ProjectionPath {
        let mut path = ProjectionPath::EMPTY;
        for step in &self.path {
            let Step::Fixed(step) = step else {
                break;
            };
            path = path
                .append(ProjectionPath::step(*step))
                .expect("validated projection depth");
        }
        path
    }
    pub(crate) fn shape(
        &self,
        f: &Function,
        types: Types<'_>,
    ) -> Result<(Type, Vec<usize>), String> {
        if self.path.is_empty() || self.path.len() > crate::aggregate::MAX_DEPTH {
            return Err("indexed projection depth limit exceeded (64)".into());
        }
        let root = f
            .places
            .get(self.root.0)
            .ok_or("invalid indexed root identity")?
            .ty;
        let mut ty = root.referent().unwrap_or(root);
        let mut arrays = Vec::new();
        for step in &self.path {
            ty = match step {
                Step::Fixed(step) => {
                    crate::semantic::projected_type(ty, ProjectionPath::step(*step), types)
                        .map_err(str::to_string)?
                }
                Step::Runtime => {
                    let Type::Array(a) = ty else {
                        return Err("runtime projection requires an array".into());
                    };
                    arrays.push(a);
                    types
                        .arrays
                        .get(a)
                        .ok_or("invalid indexed array identity")?
                        .element
                }
            };
        }
        if arrays.is_empty() {
            return Err("indexed access plan has no runtime index".into());
        }
        Ok((ty, arrays))
    }
}
/// Project only authorization effects onto the established region analyses.
/// Result identities, CFG, spans, operands and instruction positions are retained.
/// Exact selected types and token state are independently checked on the original IR.
pub(crate) fn authorization(f: &Function) -> Function {
    let mut out = f.clone();
    for b in &mut out.blocks {
        for i in &mut b.instructions {
            *i = crate::enums::read_instruction(i).into_owned();
            let (id, write, protect) = match i.kind {
                InstructionKind::BeginIndexed(id) | InstructionKind::ReadIndexed(id) => {
                    (id, None, false)
                }
                InstructionKind::ProtectIndexed(id) => (id, None, true),
                InstructionKind::WriteIndexed { access, value } => (access, Some(value), false),
                _ => continue,
            };
            let plan = &f.accesses[id.0];
            let place = plan.root;
            let field = plan.prefix();
            let borrowed = f.places[place.0].ty.referent().is_some();
            i.kind = match (borrowed, write, protect) {
                (true, Some(value), _) => InstructionKind::WriteRef {
                    reference: place,
                    field,
                    value,
                },
                (false, Some(value), _) => InstructionKind::WriteField {
                    owner: place,
                    field,
                    value,
                },
                (true, _, true) => InstructionKind::ProtectRefField {
                    reference: place,
                    field,
                },
                (false, _, true) => InstructionKind::ProtectField { place, field },
                (true, _, _) => InstructionKind::ReadRef {
                    reference: place,
                    field,
                },
                (false, _, _) => InstructionKind::Field {
                    owner: place,
                    field,
                },
            };
        }
    }
    out
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Selecting(usize),
    Protected,
}
pub(crate) const MAX_STATE_UNITS: usize = 262_144;
pub(crate) fn validate(f: &Function, types: Types<'_>) -> Result<(), String> {
    if f.accesses.len() > crate::lowering::MAX_GENERATED_INSTRUCTIONS {
        return Err("checked access plan resource limit exceeded".into());
    }
    let mut declarations = vec![0usize; f.accesses.len()];
    for i in f.blocks.iter().flat_map(|b| &b.instructions) {
        if let InstructionKind::BeginIndexed(id) = i.kind {
            let n = declarations
                .get_mut(id.0)
                .ok_or("invalid indexed access identity")?;
            *n += 1;
        }
    }
    if declarations.iter().any(|n| *n != 1) {
        return Err("indexed access requires exactly one begin instruction".into());
    }
    let shapes = f
        .accesses
        .iter()
        .map(|p| p.shape(f, types))
        .collect::<Result<Vec<_>, _>>()?;
    let mut inputs = vec![None; f.blocks.len()];
    inputs[f.entry.0] = Some(std::collections::BTreeMap::new());
    let mut retained = 0usize;
    let mut pending = std::collections::VecDeque::from([f.entry.0]);
    while let Some(bid) = pending.pop_front() {
        let mut state = inputs[bid].clone().unwrap();
        let b = &f.blocks[bid];
        for original in &b.instructions {
            let normalized = crate::enums::read_instruction(original);
            let i = &*normalized;
            match i.kind {
                InstructionKind::BeginIndexed(id) => {
                    if id.0 >= shapes.len() {
                        return Err("invalid indexed access identity".into());
                    }
                    if state.insert(id.0, State::Selecting(0)).is_some() {
                        return Err("indexed destination is already active".into());
                    }
                }
                InstructionKind::CheckIndex { access, step, .. } => {
                    let s = state
                        .get_mut(&access.0)
                        .ok_or("missing or mismatched indexed bounds evidence")?;
                    if *s != State::Selecting(step) || step >= shapes[access.0].1.len() {
                        return Err("missing or mismatched indexed bounds evidence".into());
                    }
                    *s = State::Selecting(step + 1);
                }
                InstructionKind::ReadIndexed(id) | InstructionKind::ProtectIndexed(id) => {
                    let s = state
                        .get_mut(&id.0)
                        .ok_or("invalid indexed access identity")?;
                    if *s != State::Selecting(shapes[id.0].1.len()) {
                        return Err("indexed access requires complete bounds evidence".into());
                    }
                    if matches!(i.kind, InstructionKind::ReadIndexed(_)) {
                        state.remove(&id.0);
                    } else {
                        *s = State::Protected;
                    }
                }
                InstructionKind::WriteIndexed { access, .. } => {
                    let s = state
                        .get_mut(&access.0)
                        .ok_or("indexed write requires a fresh protected destination")?;
                    if *s != State::Protected {
                        return Err("indexed write requires a fresh protected destination".into());
                    }
                    state.remove(&access.0);
                }
                InstructionKind::EndExpression => {
                    if !state.is_empty() {
                        return Err("indexed access escapes its full expression".into());
                    }
                }
                _ => {
                    // Bound active-plan inspection as well as retained CFG state.
                    charge_states(&mut retained, state.len())?;
                    for id in state.keys() {
                        let root = f.accesses[*id].root;
                        let invalidates = match i.kind {
                            InstructionKind::Move(p)
                            | InstructionKind::Destroy(p)
                            | InstructionKind::Cleanup(p)
                            | InstructionKind::CleanupIf(p)
                            | InstructionKind::Declare(p) => p == root,
                            InstructionKind::Store { place, .. }
                            | InstructionKind::Initialize { place, .. }
                            | InstructionKind::Replace { place, .. } => place == root,
                            InstructionKind::EnterScope(scope)
                            | InstructionKind::ExitScope(scope) => {
                                let mut at = Some(f.places[root.0].scope);
                                while at.is_some() && at != Some(scope) {
                                    charge_states(&mut retained, 1)?;
                                    at = f.scopes[at.unwrap()].parent;
                                }
                                at.is_some()
                            }
                            _ => false,
                        };
                        if invalidates {
                            return Err(
                                "cannot invalidate storage during indexed destination evaluation"
                                    .into(),
                            );
                        }
                    }
                }
            }
        }
        let term = b.terminator.as_ref().ok_or("missing terminator")?;
        if matches!(term.kind, TerminatorKind::Return(_)) && !state.is_empty() {
            return Err("indexed destination escapes return".into());
        }
        for next in term.kind.successors() {
            match &inputs[next.0] {
                Some(previous) if previous != &state => {
                    return Err("indexed destination state mismatch across CFG join".into());
                }
                Some(_) => {}
                None => {
                    charge_states(&mut retained, state.len())?;
                    inputs[next.0] = Some(state.clone());
                    pending.push_back(next.0);
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn protection_effect(f: &Function, kind: &InstructionKind) -> Option<InstructionKind> {
    let (id, value) = match *kind {
        InstructionKind::ProtectIndexed(id) => (id, None),
        InstructionKind::WriteIndexed { access, value } => (access, Some(value)),
        _ => return None,
    };
    let plan = &f.accesses[id.0];
    let field = plan.prefix();
    Some(
        match (f.places[plan.root.0].ty.referent().is_some(), value) {
            (true, Some(value)) => InstructionKind::WriteRef {
                reference: plan.root,
                field,
                value,
            },
            (false, Some(value)) => InstructionKind::WriteField {
                owner: plan.root,
                field,
                value,
            },
            (true, None) => InstructionKind::ProtectRefField {
                reference: plan.root,
                field,
            },
            (false, None) => InstructionKind::ProtectField {
                place: plan.root,
                field,
            },
        },
    )
}

fn charge_states(used: &mut usize, count: usize) -> Result<(), &'static str> {
    let next = used
        .checked_add(count)
        .filter(|n| *n <= MAX_STATE_UNITS)
        .ok_or("checked destination analysis resource limit exceeded (262144)")?;
    *used = next;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sparse_destination_state_accounting_is_checked_and_transactional() {
        let mut used = 0;
        charge_states(&mut used, MAX_STATE_UNITS - 1).unwrap();
        charge_states(&mut used, 1).unwrap();
        charge_states(&mut used, 0).unwrap();
        assert!(charge_states(&mut used, 1).is_err());
        assert_eq!(used, MAX_STATE_UNITS);
        assert!(charge_states(&mut used, usize::MAX).is_err());
        assert_eq!(used, MAX_STATE_UNITS);
        used = usize::MAX;
        assert!(charge_states(&mut used, 1).is_err());
        assert_eq!(used, usize::MAX);
    }
}
