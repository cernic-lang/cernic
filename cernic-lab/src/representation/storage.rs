//! Numerical storage only: no allocation, initialized values or place identity.
use super::{
    arithmetic::{ArithmeticOperation, LayoutError},
    layout::{Layout, ValidatedLayout},
    target::LayoutLimits,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RepeatedStorage {
    element: ValidatedLayout,
    count: u64,
    extent: u64,
}
impl RepeatedStorage {
    pub fn element(&self) -> ValidatedLayout {
        self.element
    }
    pub fn count(&self) -> u64 {
        self.count
    }
    pub fn extent(&self) -> u64 {
        self.extent
    }
    pub fn alignment(&self) -> u64 {
        self.element.alignment()
    }
    pub fn element_offset(&self, index: u64) -> Result<u64, LayoutError> {
        if index >= self.count {
            return Err(LayoutError::ElementIndexOutOfBounds {
                index,
                count: self.count,
            });
        }
        index
            .checked_mul(self.element.stride())
            .ok_or(LayoutError::ArithmeticOverflow {
                operation: ArithmeticOperation::ElementOffset,
                left: index,
                right: self.element.stride(),
            })
    }
}
/// Target admissibility is rechecked even if this layout was used elsewhere.
pub fn repeat_layout(
    element: &ValidatedLayout,
    count: u64,
    limits: &LayoutLimits,
) -> Result<RepeatedStorage, LayoutError> {
    element.check_target(limits)?;
    if count > limits.max_size() {
        return Err(LayoutError::LogicalCountExceeded {
            count,
            maximum: limits.max_size(),
        });
    }
    let extent = element
        .size()
        .checked_mul(count)
        .ok_or(LayoutError::ArithmeticOverflow {
            operation: ArithmeticOperation::RepeatExtent,
            left: element.size(),
            right: count,
        })?;
    limits.check_size(extent)?;
    Ok(RepeatedStorage {
        element: *element,
        count,
        extent,
    })
}
/// Convenience boundary for externally supplied, potentially malformed layouts.
pub fn repeat_raw_layout(
    element: Layout,
    count: u64,
    limits: &LayoutLimits,
) -> Result<RepeatedStorage, LayoutError> {
    repeat_layout(&ValidatedLayout::try_from(element)?, count, limits)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorageRange {
    start: u64,
    end: u64,
}
impl StorageRange {
    pub fn start(&self) -> u64 {
        self.start
    }
    pub fn end(&self) -> u64 {
        self.end
    }
    pub fn length(&self) -> u64 {
        self.end - self.start
    }
    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }
}
/// Half-open bounds, independent of target policy. Bounds errors precede addition.
pub fn checked_storage_range(
    extent: u64,
    offset: u64,
    length: u64,
) -> Result<StorageRange, LayoutError> {
    if offset > extent || length > extent - offset {
        return Err(LayoutError::StorageRangeOutOfBounds {
            extent,
            offset,
            length,
        });
    }
    let end = offset
        .checked_add(length)
        .ok_or(LayoutError::ArithmeticOverflow {
            operation: ArithmeticOperation::RangeEnd,
            left: offset,
            right: length,
        })?;
    Ok(StorageRange { start: offset, end })
}
