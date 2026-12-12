use super::{alignment_storage_size, Error};

/// Unvalidated storage-policy configuration. max_size is always derived, never supplied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorageLimitsConfig {
    pub max_object_extent: u64,
    pub max_alignment: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutLimits {
    max_size: u64,
    max_object_extent: u64,
    max_alignment: u64,
}
impl LayoutLimits {
    // Called only after the existing primitive target validator accepts width/alignment.
    fn synthetic(platform_bits: u8) -> Self {
        let max_size = if platform_bits == 32 {
            u64::from(u32::MAX)
        } else {
            u64::MAX
        };
        Self {
            max_size,
            max_object_extent: max_size / 2,
            max_alignment: 4096,
        }
    }
    pub fn new(target: &Target, config: StorageLimitsConfig) -> Result<Self, LayoutError> {
        let max_size = Self::synthetic(target.platform_bits()).max_size;
        let bad = |reason, requested, bound| LayoutError::InconsistentLimits {
            reason,
            requested,
            bound,
        };
        if !config.max_alignment.is_power_of_two() {
            return Err(bad(
                LimitIssue::InvalidMaximumAlignment,
                config.max_alignment,
                max_size,
            ));
        }
        if config.max_alignment > max_size {
            return Err(bad(
                LimitIssue::AlignmentExceedsSize,
                config.max_alignment,
                max_size,
            ));
        }
        if config.max_object_extent > max_size {
            return Err(bad(
                LimitIssue::ObjectExceedsSize,
                config.max_object_extent,
                max_size,
            ));
        }
        // These categories cover all configured primitives; byte primitives require 1.
        use AlignmentKind::*;
        let mut required_alignment = 1;
        let mut required_extent = 1;
        for kind in [Int16, Int32, Int64, Float32, Float64, Char32, Platform] {
            required_alignment = required_alignment.max(target.alignment(kind));
            required_extent =
                required_extent.max(alignment_storage_size(kind, target.platform_bits()));
        }
        if config.max_alignment < required_alignment {
            return Err(bad(
                LimitIssue::InsufficientPrimitiveAlignment,
                config.max_alignment,
                required_alignment,
            ));
        }
        if config.max_object_extent < required_extent {
            return Err(bad(
                LimitIssue::InsufficientPrimitiveExtent,
                config.max_object_extent,
                required_extent,
            ));
        }
        Ok(Self {
            max_size,
            max_object_extent: config.max_object_extent,
            max_alignment: config.max_alignment,
        })
    }
    pub fn max_size(&self) -> u64 {
        self.max_size
    }
    pub fn max_object_extent(&self) -> u64 {
        self.max_object_extent
    }
    pub fn max_alignment(&self) -> u64 {
        self.max_alignment
    }
    pub(crate) fn check_alignment(&self, alignment: u64) -> Result<(), LayoutError> {
        require_alignment(alignment)?;
        if alignment > self.max_alignment {
            return Err(LayoutError::UnsupportedTargetAlignment {
                alignment,
                maximum: self.max_alignment,
            });
        }
        Ok(())
    }
    pub(crate) fn check_size(&self, size: u64) -> Result<(), LayoutError> {
        if size > self.max_size {
            return Err(LayoutError::TargetSizeExceeded {
                size,
                maximum: self.max_size,
            });
        }
        if size > self.max_object_extent {
            return Err(LayoutError::ObjectExtentExceeded {
                extent: size,
                maximum: self.max_object_extent,
            });
        }
        Ok(())
    }
}

use super::arithmetic::{require_alignment, LayoutError, LimitIssue};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Endianness {
    Little,
    Big,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignmentKind {
    Int16,
    Int32,
    Int64,
    Float32,
    Float64,
    Char32,
    Platform,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alignments {
    pub int16: u64,
    pub int32: u64,
    pub int64: u64,
    pub float32: u64,
    pub float64: u64,
    pub char32: u64,
    pub platform: u64,
}
impl Alignments {
    fn get(&self, kind: AlignmentKind) -> u64 {
        match kind {
            AlignmentKind::Int16 => self.int16,
            AlignmentKind::Int32 => self.int32,
            AlignmentKind::Int64 => self.int64,
            AlignmentKind::Float32 => self.float32,
            AlignmentKind::Float64 => self.float64,
            AlignmentKind::Char32 => self.char32,
            AlignmentKind::Platform => self.platform,
        }
    }
}
/// Untrusted input configuration. No query accepts this in place of Target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetConfig {
    pub byte_bits: u16,
    pub platform_bits: u16,
    pub endianness: Endianness,
    pub alignments: Alignments,
}
impl TargetConfig {
    pub fn lab_le64() -> Self {
        Self {
            byte_bits: 8,
            platform_bits: 64,
            endianness: Endianness::Little,
            alignments: Alignments {
                int16: 2,
                int32: 4,
                int64: 8,
                float32: 4,
                float64: 8,
                char32: 4,
                platform: 8,
            },
        }
    }
    pub fn lab_le32() -> Self {
        let mut c = Self::lab_le64();
        c.platform_bits = 32;
        c.alignments.int64 = 4;
        c.alignments.float64 = 4;
        c.alignments.platform = 4;
        c
    }
    pub fn lab_be64() -> Self {
        Self {
            endianness: Endianness::Big,
            ..Self::lab_le64()
        }
    }
    pub fn validate(self) -> Result<Target, Error> {
        Target::try_from(self)
    }
}

/// Constructible only through validation; private fields and no mutable access.
/// Profiles are synthetic, not real ABI definitions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    config: TargetConfig,
    limits: LayoutLimits,
    pointers: super::pointer::PointerTargetConfig,
}
impl TryFrom<TargetConfig> for Target {
    type Error = Error;
    fn try_from(config: TargetConfig) -> Result<Self, Error> {
        if config.byte_bits != 8 {
            return Err(Error::UnsupportedByteWidth(config.byte_bits));
        }
        if !matches!(config.platform_bits, 32 | 64) {
            return Err(Error::UnsupportedPlatformWidth(config.platform_bits));
        }
        use AlignmentKind::*;
        for kind in [Int16, Int32, Int64, Float32, Float64, Char32, Platform] {
            let storage_size = alignment_storage_size(kind, config.platform_bits as u8);
            let alignment = config.alignments.get(kind);
            // Restricted laboratory profile rule, NOT a universal language rule.
            if !alignment.is_power_of_two() || alignment > storage_size {
                return Err(Error::InvalidAlignment {
                    kind,
                    alignment,
                    storage_size,
                });
            }
        }
        let limits = LayoutLimits::synthetic(config.platform_bits as u8);
        let pointers =
            super::pointer::PointerTargetConfig::conventional(config.platform_bits as u8);
        Ok(Self {
            config,
            limits,
            pointers,
        })
    }
}
impl Target {
    pub fn layout_limits(&self) -> &LayoutLimits {
        &self.limits
    }
    /// Validate custom limits against this target's existing primitive contracts.
    pub fn with_storage_limits(mut self, config: StorageLimitsConfig) -> Result<Self, LayoutError> {
        let limits = LayoutLimits::new(&self, config)?;
        for layout in [self.pointers.data, self.pointers.function] {
            super::layout::ValidatedLayout::try_from(layout)?.check_target(&limits)?;
        }
        self.limits = limits;
        Ok(self)
    }
    pub fn pointer_configuration(&self) -> &super::pointer::PointerTargetConfig {
        &self.pointers
    }
    pub fn complete_configuration(&self) -> super::pointer::CompleteTargetConfig {
        super::pointer::CompleteTargetConfig {
            primitives: self.config.clone(),
            storage: StorageLimitsConfig {
                max_object_extent: self.limits.max_object_extent(),
                max_alignment: self.limits.max_alignment(),
            },
            pointers: self.pointers.clone(),
        }
    }
    pub fn with_pointer_configuration(
        mut self,
        config: super::pointer::PointerTargetConfig,
    ) -> Result<Self, super::pointer::PointerError> {
        config.validate(&self)?;
        self.pointers = config;
        Ok(self)
    }
    pub fn byte_bits(&self) -> u16 {
        self.config.byte_bits
    }
    pub fn platform_bits(&self) -> u8 {
        self.config.platform_bits as u8
    }
    pub fn endianness(&self) -> Endianness {
        self.config.endianness
    }
    pub fn alignment(&self, kind: AlignmentKind) -> u64 {
        self.config.alignments.get(kind)
    }
    /// Detached primitive-only configuration snapshot. This intentionally omits
    /// storage limits and pointer properties; use complete_configuration to reconstruct.
    pub fn configuration(&self) -> TargetConfig {
        self.config.clone()
    }
}
