//! Nominal fieldless sums and private, non-owning comparison observations.
use crate::{
    aggregate::Types,
    ast::Name,
    diagnostics::{Diagnostic, Phase},
    semantic::{self, Type},
};

pub const MAX_VARIANTS: usize = 4096;
pub const MAX_TOTAL_VARIANTS: usize = 16384;

#[derive(Debug, Clone)]
pub enum ObservationSource {
    Value(crate::ir::ValueId),
    Place {
        place: crate::ir::PlaceId,
        field: crate::aggregate::ProjectionPath,
    },
    Reference {
        reference: crate::ir::PlaceId,
        field: crate::aggregate::ProjectionPath,
    },
    Indexed(crate::indexed::AccessId),
}
/// Project read authorization and native addressing onto existing operations.
/// The original operation/result type is independently validated before backend use.
pub(crate) fn read_instruction(
    i: &crate::ir::Instruction,
) -> std::borrow::Cow<'_, crate::ir::Instruction> {
    use crate::ir::InstructionKind as K;
    let K::EnumObserve(source) = &i.kind else {
        return std::borrow::Cow::Borrowed(i);
    };
    let kind = match **source {
        ObservationSource::Value(_) => return std::borrow::Cow::Borrowed(i),
        ObservationSource::Place { place, field } if field.is_empty() => K::Load(place),
        ObservationSource::Place { place, field } => K::Field {
            owner: place,
            field,
        },
        ObservationSource::Reference { reference, field } => K::ReadRef { reference, field },
        ObservationSource::Indexed(id) => K::ReadIndexed(id),
    };
    let mut out = i.clone();
    out.kind = kind;
    std::borrow::Cow::Owned(out)
}
pub(crate) fn has_observations(f: &crate::ir::Function) -> bool {
    f.blocks
        .iter()
        .flat_map(|b| &b.instructions)
        .any(|i| matches!(i.kind, crate::ir::InstructionKind::EnumObserve(_)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VariantId {
    pub nominal: usize,
    pub index: usize,
}
impl VariantId {
    pub(crate) fn valid(self, types: Types<'_>) -> bool {
        types
            .structs
            .get(self.nominal)
            .and_then(|n| n.variants.as_ref())
            .is_some_and(|v| self.index < v.len())
    }
}
pub(crate) fn resolve(
    nominal: &Name,
    variant: &Name,
    types: Types<'_>,
) -> Result<VariantId, Diagnostic> {
    let Type::Enum(id) = semantic::type_name(nominal, types)? else {
        return Err(Diagnostic::new(
            Phase::Semantic,
            nominal.span,
            "qualified variant requires an enum type",
        ));
    };
    let index = types.structs[id]
        .variants
        .as_ref()
        .expect("enum identity")
        .iter()
        .position(|v| v == &variant.text)
        .ok_or_else(|| Diagnostic::new(Phase::Semantic, variant.span, "unknown enum variant"))?;
    Ok(VariantId { nominal: id, index })
}

pub(crate) fn validate(types: Types<'_>) -> Result<(), (usize, String)> {
    let mut total = 0usize;
    for (id, n) in types.structs.iter().enumerate() {
        if let Some(variants) = &n.variants {
            if variants.is_empty() || variants.len() > MAX_VARIANTS {
                return Err((id, "enum variant count must be in 1..=4096".into()));
            }
            total = total
                .checked_add(variants.len())
                .filter(|n| *n <= MAX_TOTAL_VARIANTS)
                .ok_or((
                    id,
                    "cumulative enum variant resource limit exceeded (16384)".into(),
                ))?;
            if n.destructor.is_some() || !n.fields.is_empty() {
                return Err((
                    id,
                    "enum payloads and custom destruction are unsupported".into(),
                ));
            }
            let mut names = std::collections::HashSet::new();
            for name in variants {
                if name.is_empty() || !names.insert(name) {
                    return Err((id, "invalid or duplicate enum variant name".into()));
                }
            }
        }
    }
    Ok(())
}
