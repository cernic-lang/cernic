//! Target facts and representation evidence, never native pointer validity.
use super::{
    arithmetic::LayoutError,
    layout::{Layout, ValidatedLayout},
    target::{StorageLimitsConfig, Target, TargetConfig},
};
use crate::PointerKind;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PointerError {
    Target {
        field: &'static str,
        value: u128,
    },
    TargetLayout {
        field: &'static str,
        layout: Layout,
        cause: LayoutError,
    },
    UnsupportedCategory(PointerKind),
    AddressDomain {
        address: u128,
        bits: u8,
    },
    Storage {
        reason: &'static str,
        base: u64,
        extent: u64,
    },
    Overlap {
        existing: usize,
        base: u64,
        extent: u64,
    },
    UnknownStorage(usize),
    Universe,
    Expired(usize),
    MissingProvenance,
    Null,
    Range {
        start: u128,
        end: u128,
        parent_start: u128,
        parent_end: u128,
    },
    Displacement {
        stride: u64,
        count: i128,
    },
    AddressArithmetic {
        address: u64,
        displacement: i128,
    },
    Position {
        position: i128,
        count: u64,
    },
    EndingBoundary,
    Sequence,
    Alignment {
        address: u64,
        alignment: u64,
    },
    Encoding,
    NicheEvidence,
    Resource {
        resource: &'static str,
        limit: usize,
    },
    Restriction,
    AddressConversion,
    Layout(LayoutError),
    Primitive(super::Error),
}
impl PointerError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Target { .. } | Self::TargetLayout { .. } => "LAB007-E046",
            Self::UnsupportedCategory(_) => "LAB007-E047",
            Self::AddressDomain { .. } => "LAB007-E048",
            Self::Storage { .. } => "LAB007-E049",
            Self::Overlap { .. } => "LAB007-E050",
            Self::UnknownStorage(_) => "LAB007-E051",
            Self::Universe => "LAB007-E052",
            Self::Expired(_) => "LAB007-E053",
            Self::MissingProvenance => "LAB007-E054",
            Self::Null => "LAB007-E055",
            Self::Range { .. } => "LAB007-E056",
            Self::Displacement { .. } => "LAB007-E057",
            Self::AddressArithmetic { .. } => "LAB007-E058",
            Self::Position { .. } => "LAB007-E059",
            Self::EndingBoundary => "LAB007-E060",
            Self::Sequence => "LAB007-E061",
            Self::Alignment { .. } => "LAB007-E062",
            Self::Encoding => "LAB007-E063",
            Self::NicheEvidence => "LAB007-E064",
            Self::Resource { .. } => "LAB007-E065",
            Self::Restriction => "LAB007-E066",
            Self::AddressConversion => "LAB007-E067",
            Self::Layout(e) => e.code(),
            Self::Primitive(e) => e.code(),
        }
    }
}
impl From<LayoutError> for PointerError {
    fn from(e: LayoutError) -> Self {
        Self::Layout(e)
    }
}
impl From<super::Error> for PointerError {
    fn from(e: super::Error) -> Self {
        Self::Primitive(e)
    }
}
impl std::fmt::Display for PointerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {:?}", self.code(), self)
    }
}
impl std::error::Error for PointerError {}
pub type Result<T> = std::result::Result<T, PointerError>;

/// Synthetic complete word encoding: non-null bits designate the same numerical
/// address. The reserved null code designates null, not that numerical address.
/// This is independent of byte ordering and not a universal pointer contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WordEncoding {
    pub null: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointerTargetConfig {
    pub data: Layout,
    pub function: Layout,
    pub address_bits: u8,
    pub encoding: Option<WordEncoding>,
    /// Read reference, mutable reference, raw read, raw mutable.
    pub supported: [bool; 4],
}
impl PointerTargetConfig {
    pub fn conventional(bits: u8) -> Self {
        let size = u64::from(bits) / 8;
        Self {
            data: Layout {
                size,
                alignment: size,
            },
            function: Layout {
                size,
                alignment: size,
            },
            address_bits: bits,
            encoding: Some(WordEncoding { null: 0 }),
            supported: [true; 4],
        }
    }
    pub fn wide64() -> Self {
        Self {
            data: Layout {
                size: 16,
                alignment: 16,
            },
            encoding: None,
            ..Self::conventional(64)
        }
    }
    pub(crate) fn validate(&self, target: &Target) -> Result<()> {
        if !(1..=64).contains(&self.address_bits) {
            return Err(PointerError::Target {
                field: "address_bits",
                value: self.address_bits.into(),
            });
        }
        for (name, l) in [("data", self.data), ("function", self.function)] {
            if l.size == 0 {
                return Err(PointerError::Target {
                    field: name,
                    value: 0,
                });
            }
            let v = ValidatedLayout::try_from(l).map_err(|cause| PointerError::TargetLayout {
                field: name,
                layout: l,
                cause,
            })?;
            v.check_target(target.layout_limits())
                .map_err(|cause| PointerError::TargetLayout {
                    field: name,
                    layout: l,
                    cause,
                })?;
        }
        if let Some(e) = self.encoding {
            if self.data.size != u64::from(self.address_bits).div_ceil(8)
                || self.data.size > 8
                || !self.address_bits.is_multiple_of(8)
            {
                return Err(PointerError::Target {
                    field: "complete word encoding",
                    value: self.data.size.into(),
                });
            }
            check_address(e.null.into(), self.address_bits).map_err(|_| PointerError::Target {
                field: "null encoding",
                value: e.null.into(),
            })?;
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompleteTargetConfig {
    pub primitives: TargetConfig,
    pub storage: StorageLimitsConfig,
    pub pointers: PointerTargetConfig,
}
impl CompleteTargetConfig {
    pub fn validate(self) -> Result<Target> {
        self.primitives
            .validate()?
            .with_storage_limits(self.storage)?
            .with_pointer_configuration(self.pointers)
    }
    pub fn lab_wide64() -> Self {
        let mut c = TargetConfig::lab_le64()
            .validate()
            .expect("fixed synthetic profile")
            .complete_configuration();
        c.pointers = PointerTargetConfig::wide64();
        c
    }
}
pub fn pointer_layout(target: &Target, kind: PointerKind) -> Result<ValidatedLayout> {
    let c = target.pointer_configuration();
    let index = match kind {
        PointerKind::ReadReference => 0,
        PointerKind::MutableReference => 1,
        PointerKind::RawRead => 2,
        PointerKind::RawMutable => 3,
    };
    if !c.supported[index] {
        return Err(PointerError::UnsupportedCategory(kind));
    }
    let l = ValidatedLayout::try_from(c.data)?;
    l.check_target(target.layout_limits())?;
    Ok(l)
}
pub fn function_pointer_layout(target: &Target) -> Result<ValidatedLayout> {
    let l = ValidatedLayout::try_from(target.pointer_configuration().function)?;
    l.check_target(target.layout_limits())?;
    Ok(l)
}
pub fn check_address(address: u128, bits: u8) -> Result<u64> {
    if !(1..=64).contains(&bits) {
        return Err(PointerError::Target {
            field: "address_bits",
            value: bits.into(),
        });
    }
    if address >= (1u128 << bits) {
        return Err(PointerError::AddressDomain { address, bits });
    }
    Ok(address as u64)
}
/// Independently checked signed multiplication, then address addition, then domain.
pub fn checked_displacement(stride: u64, count: i128) -> Result<i128> {
    i128::from(stride)
        .checked_mul(count)
        .ok_or(PointerError::Displacement { stride, count })
}
pub fn checked_address_add(address: u64, displacement: i128, bits: u8) -> Result<u64> {
    check_address(address.into(), bits)?;
    let n =
        i128::from(address)
            .checked_add(displacement)
            .ok_or(PointerError::AddressArithmetic {
                address,
                displacement,
            })?;
    if n < 0 {
        return Err(PointerError::AddressArithmetic {
            address,
            displacement,
        });
    }
    check_address(n as u128, bits)
}
/// Compact target-bound representation exclusion, constructible only from a
/// supported non-null reference with complete synthetic encoding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointerNullEvidence {
    target: CompleteTargetConfig,
    kind: PointerKind,
    null: u64,
}
impl PointerNullEvidence {
    pub fn null(&self) -> u64 {
        self.null
    }
    pub fn target(&self) -> &CompleteTargetConfig {
        &self.target
    }
    pub fn kind(&self) -> PointerKind {
        self.kind
    }
}
pub fn null_niche(target: &Target, kind: PointerKind) -> Result<Option<PointerNullEvidence>> {
    pointer_layout(target, kind)?;
    if !kind.is_reference() {
        return Ok(None);
    }
    Ok(target
        .pointer_configuration()
        .encoding
        .map(|e| PointerNullEvidence {
            target: target.complete_configuration(),
            kind,
            null: e.null,
        }))
}
/// No safe reference, initialized value or access authorization is established.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerEncodingEvidence {
    NullRaw,
    NonNullAdditionalValidationRequired,
}
pub fn interpret_pointer(
    target: &Target,
    kind: PointerKind,
    bits: u64,
) -> Result<PointerEncodingEvidence> {
    pointer_layout(target, kind)?;
    let encoding = target
        .pointer_configuration()
        .encoding
        .ok_or(PointerError::Encoding)?;
    check_address(bits.into(), target.pointer_configuration().address_bits)?;
    if bits == encoding.null {
        if kind.is_reference() {
            Err(PointerError::Null)
        } else {
            Ok(PointerEncodingEvidence::NullRaw)
        }
    } else {
        Ok(PointerEncodingEvidence::NonNullAdditionalValidationRequired)
    }
}
