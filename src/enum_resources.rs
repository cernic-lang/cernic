//! Conservative preflight for payload transport and variant-dependent expansion.
//! Charged before native vectors, slots, switch tables or cleanup CFG expansion.
use crate::{
    aggregate::{Capabilities, Shape},
    ir::*,
    semantic::Type,
    source::Span,
};
pub(crate) const MAX_WORK: usize = 262_144;
pub(crate) const MAX_TRANSPORT: usize = 4096;
fn charge(total: &mut usize, n: usize, span: Span) -> Result<(), (Span, String)> {
    *total = total
        .checked_add(n)
        .filter(|n| *n <= MAX_WORK)
        .ok_or_else(|| {
            (
                span,
                "enum transport/dispatch/cleanup expansion resource limit exceeded (262144)"
                    .to_owned(),
            )
        })?;
    Ok(())
}
pub(crate) fn validate(
    p: &Program,
    shapes: &[Shape],
    caps: &Capabilities,
) -> Result<(), (Span, String)> {
    crate::advanced_ir::metadata(p).map_err(|message| (Span::new(0, 0), message))?;
    let types = p.types();
    let mut costs = Vec::new();
    let mut metadata = 0usize;
    for ty in types.all() {
        let mut pending = vec![ty];
        let mut contains = false;
        let mut alternatives = 0usize;
        while let Some(t) = pending.pop() {
            metadata = metadata.checked_add(1).filter(|n| *n <= MAX_WORK).ok_or((
                Span::new(0, 0),
                "enum expansion preflight resource limit exceeded (262144)".into(),
            ))?;
            match t {
                Type::Enum(n) => {
                    if !types.has_payload(t) {
                        continue;
                    }
                    contains = true;
                    metadata = metadata
                        .checked_add(types.structs[n].variants.as_ref().unwrap().len())
                        .filter(|n| *n <= MAX_WORK)
                        .ok_or((
                            Span::new(0, 0),
                            "enum expansion preflight resource limit exceeded (262144)".into(),
                        ))?;
                    for variant in types.structs[n].variants.as_ref().unwrap() {
                        alternatives = alternatives
                            .checked_add(1)
                            .ok_or((Span::new(0, 0), "enum expansion overflow".into()))?;
                        pending.extend(variant.fields.iter().map(|(_, t)| *t));
                    }
                }
                _ => pending.extend(types.children(t)),
            }
        }
        let words = if contains {
            crate::native_layout::layout(ty, types)
                .map_err(|e| (Span::new(0, 0), e))?
                .offsets
                .len()
        } else {
            0
        };
        if words > MAX_TRANSPORT {
            return Err((
                Span::new(0, 0),
                "payload transport component resource limit exceeded (4096)".into(),
            ));
        }
        let subobjects = shapes[types.index(ty).unwrap()].subobjects;
        costs.push((
            words,
            if contains && caps.get(ty).needs_drop {
                alternatives
                    .checked_add(subobjects)
                    .ok_or((Span::new(0, 0), "enum cleanup expansion overflow".into()))?
            } else {
                0
            },
        ));
    }
    let cost = |ty: Type| {
        types
            .index(ty)
            .and_then(|i| costs.get(i))
            .copied()
            .unwrap_or((0, 0))
    };
    let mut total = 0usize;
    let mut charge = |n: usize, span: Span| charge(&mut total, n, span);
    for f in &p.functions {
        let mut signature = 0usize;
        for ty in f.parameters.iter().chain(std::iter::once(&f.result)) {
            signature = signature
                .checked_add(cost(*ty).0)
                .ok_or((f.span, "payload signature overflow".into()))?;
        }
        if signature > MAX_TRANSPORT {
            return Err((
                f.span,
                "payload signature transport resource limit exceeded (4096)".into(),
            ));
        }
        for place in &f.places {
            charge(cost(place.ty).0, place.span)?;
        }
        let place = |id: PlaceId| {
            f.places
                .get(id.0)
                .map(|p| cost(p.ty))
                .ok_or_else(|| (f.span, "invalid enum resource place".into()))
        };
        for block in &f.blocks {
            for i in &block.instructions {
                if let Some(v) = i.result {
                    charge(cost(v.ty).0, i.span)?;
                }
                let amount = match &i.kind {
                    InstructionKind::Store { place: p, .. }
                    | InstructionKind::Initialize { place: p, .. } => place(*p)?.0,
                    InstructionKind::Replace { place: p, .. } => {
                        let (a, b) = place(*p)?;
                        charge(a, i.span)?;
                        b
                    }
                    InstructionKind::Destroy(p) => place(*p)?.1,
                    InstructionKind::MatchBind { bindings, .. } => {
                        for b in bindings {
                            charge(place(b.place)?.0, i.span)?;
                            charge(1, i.span)?;
                        }
                        0
                    }
                    InstructionKind::MatchCapture(c) => {
                        charge(cost(c.ty).0, i.span)?;
                        c.candidates.len()
                    }
                    InstructionKind::EnumBind { bindings, .. } => {
                        for p in bindings.iter().flatten() {
                            charge(place(*p)?.0, i.span)?;
                            charge(1, i.span)?;
                        }
                        0
                    }
                    InstructionKind::EnumSelect { .. } => 1,
                    // Cleanup reserves every possible owner in this scope, even
                    // vacant/moved ones. Inserted cleanup does not pay twice.
                    InstructionKind::ExitScope(s) => {
                        for p in f
                            .places
                            .iter()
                            .filter(|p| p.scope == *s && p.kind != PlaceKind::Receiver)
                        {
                            charge(cost(p.ty).1, i.span)?;
                        }
                        0
                    }
                    _ => 0,
                };
                charge(amount, i.span)?;
            }
            if let Some(term) = &block.terminator {
                match &term.kind {
                    TerminatorKind::EnumSwitch { targets, .. } => charge(targets.len(), term.span)?,
                    TerminatorKind::Return(_) => {
                        for p in f
                            .places
                            .iter()
                            .filter(|p| p.scope == 0 && p.kind != PlaceKind::Receiver)
                        {
                            charge(cost(p.ty).1, term.span)?;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expansion_budget_exact_boundary_and_overflow_preserve_counter() {
        let span = Span::new(2, 4);
        let mut n = MAX_WORK - 1;
        charge(&mut n, 1, span).unwrap();
        assert_eq!(charge(&mut n, 1, span).unwrap_err().0, span);
        assert_eq!(n, MAX_WORK);
        let mut n = usize::MAX;
        assert!(charge(&mut n, 1, span).is_err());
        assert_eq!(n, usize::MAX);
    }
}
