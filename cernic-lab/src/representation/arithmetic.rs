//! Pure checked arithmetic. No target policy or semantic type analysis.
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArithmeticOperation {
    AlignUp,
    RepeatExtent,
    ElementOffset,
    RangeEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitIssue {
    InvalidMaximumAlignment,
    AlignmentExceedsSize,
    ObjectExceedsSize,
    InsufficientPrimitiveAlignment,
    InsufficientPrimitiveExtent,
}

/// Separate from primitive Error so existing variants/API retain their meaning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutError {
    InvalidAlignment {
        alignment: u64,
    },
    UnsupportedTargetAlignment {
        alignment: u64,
        maximum: u64,
    },
    InvalidFinalizedLayout {
        size: u64,
        alignment: u64,
    },
    ArithmeticOverflow {
        operation: ArithmeticOperation,
        left: u64,
        right: u64,
    },
    TargetSizeExceeded {
        size: u64,
        maximum: u64,
    },
    ObjectExtentExceeded {
        extent: u64,
        maximum: u64,
    },
    LogicalCountExceeded {
        count: u64,
        maximum: u64,
    },
    StorageRangeOutOfBounds {
        extent: u64,
        offset: u64,
        length: u64,
    },
    ElementIndexOutOfBounds {
        index: u64,
        count: u64,
    },
    InconsistentLimits {
        reason: LimitIssue,
        requested: u64,
        bound: u64,
    },
}
impl LayoutError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidAlignment { .. } => "LAB007-E003",
            Self::UnsupportedTargetAlignment { .. } => "LAB007-E011",
            Self::InvalidFinalizedLayout { .. } => "LAB007-E012",
            Self::ArithmeticOverflow { .. } => "LAB007-E013",
            Self::TargetSizeExceeded { .. } => "LAB007-E014",
            Self::ObjectExtentExceeded { .. } => "LAB007-E015",
            Self::LogicalCountExceeded { .. } => "LAB007-E016",
            Self::StorageRangeOutOfBounds { .. } => "LAB007-E017",
            Self::ElementIndexOutOfBounds { .. } => "LAB007-E018",
            Self::InconsistentLimits { .. } => "LAB007-E019",
        }
    }
}
impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {:?}", self.code(), self)
    }
}
impl std::error::Error for LayoutError {}

pub fn is_valid_alignment(alignment: u64) -> bool {
    alignment.is_power_of_two()
}
pub(crate) fn require_alignment(alignment: u64) -> Result<(), LayoutError> {
    if is_valid_alignment(alignment) {
        Ok(())
    } else {
        Err(LayoutError::InvalidAlignment { alignment })
    }
}

/// Padding can fit even when offset + padding does not fit.
pub fn checked_padding(offset: u64, alignment: u64) -> Result<u64, LayoutError> {
    require_alignment(alignment)?;
    let remainder = offset % alignment;
    Ok(if remainder == 0 {
        0
    } else {
        alignment - remainder
    })
}
pub fn checked_align_up(offset: u64, alignment: u64) -> Result<u64, LayoutError> {
    let padding = checked_padding(offset, alignment)?;
    offset
        .checked_add(padding)
        .ok_or(LayoutError::ArithmeticOverflow {
            operation: ArithmeticOperation::AlignUp,
            left: offset,
            right: padding,
        })
}
