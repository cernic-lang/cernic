use super::*;
use crate::representation::{
    arithmetic::checked_align_up,
    layout::{finalize_layout, FinalizedLayout, ValidatedLayout},
    target::LayoutLimits,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacementPolicy {
    DeclarationOrder,
    AlignmentDescending,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedField {
    pub semantic_index: usize,
    pub layout: ValidatedLayout,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldPlacement {
    semantic_index: usize,
    offset: u64,
    layout: ValidatedLayout,
}
impl FieldPlacement {
    pub fn semantic_index(&self) -> usize {
        self.semantic_index
    }
    pub fn offset(&self) -> u64 {
        self.offset
    }
    pub fn layout(&self) -> ValidatedLayout {
        self.layout
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AggregateLayout {
    finalized: FinalizedLayout,
    fields: Vec<FieldPlacement>,
    physical_order: Vec<usize>,
}
impl AggregateLayout {
    pub fn finalized(&self) -> FinalizedLayout {
        self.finalized
    }
    pub fn layout(&self) -> ValidatedLayout {
        self.finalized.layout()
    }
    pub fn fields(&self) -> &[FieldPlacement] {
        &self.fields
    }
    pub fn physical_order(&self) -> &[usize] {
        &self.physical_order
    }
    pub fn field(&self, index: usize) -> Result<&FieldPlacement> {
        self.fields.get(index).ok_or_else(|| {
            Cause::InvalidPath {
                reason: "semantic field position",
                index,
            }
            .into()
        })
    }
}
/// Fields must appear in semantic order, with contiguous indices 0..n.
/// Standalone numerical entry has the same hard 1024-field bound as the resolver.
pub fn place_fields(
    fields: &[ResolvedField],
    policy: PlacementPolicy,
    limits: &LayoutLimits,
) -> Result<AggregateLayout> {
    if fields.len() > 1024 {
        return Err(Cause::Fields {
            actual: fields.len(),
            maximum: 1024,
        }
        .into());
    }
    for (i, f) in fields.iter().enumerate() {
        if i != f.semantic_index {
            return Err(
                Cause::InvalidDeclaration("noncontiguous semantic positions".into()).into(),
            );
        }
        f.layout
            .check_target(limits)
            .map_err(AggregateError::from)
            .map_err(|e| e.at(Dependency::Tuple(i), 64))?;
    }
    let mut order: Vec<_> = (0..fields.len()).collect();
    if policy == PlacementPolicy::AlignmentDescending {
        order.sort_by_key(|&i| (std::cmp::Reverse(fields[i].layout.alignment()), i));
    }
    let mut placements: Vec<_> = fields
        .iter()
        .map(|f| FieldPlacement {
            semantic_index: f.semantic_index,
            offset: 0,
            layout: f.layout,
        })
        .collect();
    let mut extent = 0;
    let mut alignment = 1;
    for &i in &order {
        let f = fields[i];
        let step = || -> Result<(u64, u64)> {
            let offset = checked_align_up(extent, f.layout.alignment())?;
            Ok((offset, add(offset, f.layout.size(), "field extent")?))
        };
        let (offset, next) = step().map_err(|e| e.at(Dependency::Tuple(i), 64))?;
        placements[i].offset = offset;
        extent = next;
        alignment = alignment.max(f.layout.alignment());
    }
    let finalized = finalize_layout(extent, alignment, limits)?;
    Ok(AggregateLayout {
        finalized,
        fields: placements,
        physical_order: order,
    })
}
