//! Nominal sums, payload metadata and private selection/comparison observations.
use crate::{
    aggregate::Types,
    ast::Name,
    diagnostics::{Diagnostic, Phase},
    semantic::{self, Type},
};

pub const MAX_VARIANTS: usize = 4096;
pub const MAX_TOTAL_VARIANTS: usize = 16384;
/// Metadata across every alternative, independent of the active representation.
pub const MAX_PAYLOAD_FIELDS: usize = 16384;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayloadKind {
    Fieldless,
    Positional,
    Named,
}
#[derive(Debug, Clone)]
pub struct VariantType {
    pub name: String,
    pub kind: PayloadKind,
    pub fields: Vec<(String, Type)>,
}
#[derive(Debug, Clone)]
pub struct MatchPlan {
    pub nominal: usize,
    pub consuming: bool,
    pub cases: Vec<usize>,
    pub arms: Vec<ArmPlan>,
}
#[derive(Debug, Clone)]
pub struct ArmPlan {
    pub variant: Option<usize>,
    pub bindings: Vec<Option<usize>>,
    pub scope: usize,
}
pub(crate) struct PatternPlan {
    pub variant: Option<usize>,
    pub names: Vec<Option<crate::ast::Name>>,
}
pub(crate) fn patterns(
    m: &crate::ast::Match,
    nominal: usize,
    types: Types<'_>,
    consuming: bool,
) -> Result<(Vec<PatternPlan>, Vec<usize>), Diagnostic> {
    use crate::ast::{Pattern, PatternBindings as B};
    let variants = types.structs[nominal].variants.as_ref().unwrap();
    let mut cases = vec![None; variants.len()];
    let mut plans = Vec::new();
    let mut wildcard = false;
    for (arm, a) in m.arms.iter().enumerate() {
        let error = |s| Diagnostic::new(Phase::Semantic, a.span, s);
        if wildcard {
            return Err(error("arm after wildcard is unreachable"));
        }
        if let Pattern::Wildcard(_) = &a.pattern {
            if consuming {
                return Err(error(
                    "consuming match requires complete explicit variant coverage",
                ));
            }
            for c in &mut cases {
                if c.is_none() {
                    *c = Some(arm);
                }
            }
            wildcard = true;
            plans.push(PatternPlan {
                variant: None,
                names: vec![],
            });
            continue;
        }
        let Pattern::Variant {
            nominal: name,
            variant,
            bindings,
        } = &a.pattern
        else {
            return Err(error(
                "advanced pattern requires advanced matching validation",
            ));
        };
        let v = resolve(name, variant, types)?;
        if v.nominal != nominal {
            return Err(error("pattern belongs to a different enum"));
        }
        if cases[v.index].replace(arm).is_some() {
            return Err(error("duplicate variant arm"));
        }
        let declaration = &variants[v.index];
        let names = match (declaration.kind, bindings) {
            (PayloadKind::Fieldless, B::Fieldless) => vec![],
            (PayloadKind::Positional, B::Positional(names))
                if names.len() == declaration.fields.len() =>
            {
                names.clone()
            }
            (PayloadKind::Named, B::Named(fields)) => {
                let mut selected = vec![None; declaration.fields.len()];
                for (field, binding) in fields {
                    let i = declaration
                        .fields
                        .iter()
                        .position(|(n, _)| n == &field.text)
                        .ok_or_else(|| error("unknown named pattern field"))?;
                    if selected[i].replace(binding.clone()).is_some() {
                        return Err(error("duplicate named pattern field"));
                    }
                }
                selected
                    .into_iter()
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| error("missing named pattern field"))?
            }
            _ => {
                return Err(error(
                    "pattern form or payload arity does not match variant",
                ));
            }
        };
        let mut unique = std::collections::HashSet::new();
        let mut selected = Vec::new();
        for name in names {
            if name.text == "_" {
                if consuming {
                    return Err(error("consuming match must bind every payload component"));
                }
                selected.push(None);
            } else {
                if !unique.insert(name.text.clone()) {
                    return Err(error("duplicate pattern binding"));
                }
                selected.push(Some(name));
            }
        }
        plans.push(PatternPlan {
            variant: Some(v.index),
            names: selected,
        });
    }
    let cases = cases
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| Diagnostic::new(Phase::Semantic, m.span, "non-exhaustive enum match"))?;
    Ok((plans, cases))
}
impl From<String> for VariantType {
    fn from(name: String) -> Self {
        Self {
            name,
            kind: PayloadKind::Fieldless,
            fields: Vec::new(),
        }
    }
}
impl From<&str> for VariantType {
    fn from(name: &str) -> Self {
        name.to_owned().into()
    }
}
impl std::fmt::Display for VariantType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.name.fmt(f)
    }
}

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
    let source = match &i.kind {
        K::EnumObserve(source) | K::EnumSelect { source, .. } => source.as_ref(),
        K::MatchCapture(c) => &c.source,
        _ => return std::borrow::Cow::Borrowed(i),
    };
    let kind = match *source {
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
    f.blocks.iter().flat_map(|b| &b.instructions).any(|i| {
        matches!(
            i.kind,
            crate::ir::InstructionKind::MatchCapture(_)
                | crate::ir::InstructionKind::EnumObserve(_)
                | crate::ir::InstructionKind::EnumSelect { .. }
        )
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VariantId {
    pub nominal: usize,
    pub index: usize,
}
impl VariantId {
    pub(crate) fn declaration(self, types: Types<'_>) -> Option<&VariantType> {
        types
            .structs
            .get(self.nominal)?
            .variants
            .as_ref()?
            .get(self.index)
    }
    pub(crate) fn valid(self, types: Types<'_>) -> bool {
        types
            .structs
            .get(self.nominal)
            .and_then(|n| n.variants.as_ref())
            .is_some_and(|v| self.index < v.len())
    }
}
/// Return source-order expressions paired with their declaration-order component.
pub(crate) fn arguments<'a>(
    variant: &VariantType,
    args: &'a crate::ast::VariantArguments,
    span: crate::source::Span,
) -> Result<Vec<(usize, &'a crate::ast::Expr)>, Diagnostic> {
    use crate::ast::VariantArguments as A;
    let error = |message| Diagnostic::new(Phase::Semantic, span, message);
    match (variant.kind, args) {
        (PayloadKind::Fieldless, A::Fieldless) => Ok(vec![]),
        (PayloadKind::Positional, A::Positional(values)) => {
            if values.len() != variant.fields.len() {
                return Err(error("incorrect positional payload arity"));
            }
            Ok(values.iter().enumerate().collect())
        }
        (PayloadKind::Named, A::Named(values)) => {
            let mut found = std::collections::HashSet::new();
            let mut out = Vec::new();
            for (name, expr) in values {
                let i = variant
                    .fields
                    .iter()
                    .position(|(n, _)| n == &name.text)
                    .ok_or_else(|| error("unknown named payload field"))?;
                if !found.insert(i) {
                    return Err(error("duplicate named payload initializer"));
                }
                out.push((i, expr));
            }
            if out.len() != variant.fields.len() {
                return Err(error("missing named payload field"));
            }
            Ok(out)
        }
        _ => Err(error(
            "construction syntax does not match declared variant form",
        )),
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
        .position(|v| v.name == variant.text)
        .ok_or_else(|| Diagnostic::new(Phase::Semantic, variant.span, "unknown enum variant"))?;
    Ok(VariantId { nominal: id, index })
}

pub(crate) fn validate(types: Types<'_>) -> Result<(), (usize, String)> {
    let mut total = 0usize;
    let mut payload_fields = 0usize;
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
                    "enum payloads require variant fields; product fields and custom destruction are unsupported".into(),
                ));
            }
            let mut names = std::collections::HashSet::new();
            for variant in variants {
                if variant.name.is_empty() || !names.insert(&variant.name) {
                    return Err((id, "invalid or duplicate enum variant name".into()));
                }
                if (variant.kind == PayloadKind::Fieldless) != variant.fields.is_empty() {
                    return Err((id, "invalid enum payload form or empty payload".into()));
                }
                payload_fields = payload_fields
                    .checked_add(variant.fields.len())
                    .filter(|n| *n <= MAX_PAYLOAD_FIELDS)
                    .ok_or((
                        id,
                        "enum payload declaration resource limit exceeded (16384)".into(),
                    ))?;
                let mut fields = std::collections::HashSet::new();
                for (index, (name, ty)) in variant.fields.iter().enumerate() {
                    if name.is_empty()
                        || !fields.insert(name)
                        || (variant.kind == PayloadKind::Positional && *name != index.to_string())
                    {
                        return Err((id, "invalid or duplicate payload component name".into()));
                    }
                    if !types.valid(*ty) || ty.referent().is_some() {
                        return Err((id, "invalid or unsupported reference payload type".into()));
                    }
                }
            }
        }
    }
    Ok(())
}
