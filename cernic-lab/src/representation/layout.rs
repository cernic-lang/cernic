use super::{
    arithmetic::{checked_align_up, require_alignment, LayoutError},
    target::LayoutLimits,
};
use super::{facts, primitive, target::Target, Error};
use crate::CanonicalType;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub size: u64,
    pub alignment: u64,
}

/// Intrinsic numerical invariants only, not a permanent target-validity token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValidatedLayout {
    layout: Layout,
}
impl TryFrom<Layout> for ValidatedLayout {
    type Error = LayoutError;
    fn try_from(layout: Layout) -> Result<Self, LayoutError> {
        require_alignment(layout.alignment)?;
        if !layout.size.is_multiple_of(layout.alignment) {
            return Err(LayoutError::InvalidFinalizedLayout {
                size: layout.size,
                alignment: layout.alignment,
            });
        }
        Ok(Self { layout })
    }
}
impl ValidatedLayout {
    pub fn layout(&self) -> Layout {
        self.layout
    }
    pub fn size(&self) -> u64 {
        self.layout.size
    }
    pub fn alignment(&self) -> u64 {
        self.layout.alignment
    }
    pub fn stride(&self) -> u64 {
        self.layout.size
    }
    pub fn check_target(&self, limits: &LayoutLimits) -> Result<(), LayoutError> {
        limits.check_alignment(self.alignment())?;
        limits.check_size(self.size())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FinalizedLayout {
    occupied_extent: u64,
    trailing_padding: u64,
    layout: ValidatedLayout,
}
impl FinalizedLayout {
    pub fn occupied_extent(&self) -> u64 {
        self.occupied_extent
    }
    pub fn trailing_padding(&self) -> u64 {
        self.trailing_padding
    }
    pub fn layout(&self) -> ValidatedLayout {
        self.layout
    }
    pub fn stride(&self) -> u64 {
        self.layout.stride()
    }
}
/// Alignment syntax -> target alignment -> checked rounding -> target size -> object limit.
pub fn finalize_layout(
    occupied_extent: u64,
    alignment: u64,
    limits: &LayoutLimits,
) -> Result<FinalizedLayout, LayoutError> {
    limits.check_alignment(alignment)?;
    let size = checked_align_up(occupied_extent, alignment)?;
    limits.check_size(size)?;
    Ok(FinalizedLayout {
        occupied_extent,
        trailing_padding: size - occupied_extent,
        layout: ValidatedLayout::try_from(Layout { size, alignment })?,
    })
}

/// Sizes/alignments in target bytes. No aggregate, stride or rounding analysis.
pub fn layout(ty: &CanonicalType, target: &Target) -> Result<Layout, Error> {
    let p = primitive(ty)?;
    let f = facts(p, target);
    match (f.size, f.alignment) {
        (Some(size), Some(alignment)) => Ok(Layout { size, alignment }),
        _ => Err(Error::DeferredLayout(p)),
    }
}
