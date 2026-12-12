//! LAB-007.01: explicit-target primitive representation model.
//! Bit validity does not establish memory initialization, provenance or access.
pub mod aggregate;
pub mod arithmetic;
pub mod encoding;
pub mod layout;
pub mod pointer;
pub mod storage;
pub mod target;
pub mod validity;

use crate::{CanonicalType, Primitive};
use target::{AlignmentKind, Target};
use validity::Validity;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    UnsupportedByteWidth(u16),
    UnsupportedPlatformWidth(u16),
    InvalidAlignment {
        kind: AlignmentKind,
        alignment: u64,
        storage_size: u64,
    },
    UnsupportedTypeAnalysis,
    DeferredLayout(Primitive),
    WidthExceeded {
        primitive: Primitive,
        width: u8,
        bits: u64,
    },
    IncorrectByteLength {
        expected: u64,
        actual: usize,
    },
    InvalidPrimitiveRepresentation(Primitive),
    IncorrectRepresentationForm(Primitive),
    UnsupportedOperation {
        operation: &'static str,
        primitive: Primitive,
    },
}
impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnsupportedByteWidth(_) => "LAB007-E001",
            Self::UnsupportedPlatformWidth(_) => "LAB007-E002",
            Self::InvalidAlignment { .. } => "LAB007-E003",
            Self::UnsupportedTypeAnalysis => "LAB007-E004",
            Self::DeferredLayout(_) => "LAB007-E005",
            Self::WidthExceeded { .. } => "LAB007-E006",
            Self::IncorrectByteLength { .. } => "LAB007-E007",
            Self::InvalidPrimitiveRepresentation(_) => "LAB007-E008",
            Self::IncorrectRepresentationForm(_) => "LAB007-E009",
            Self::UnsupportedOperation { .. } => "LAB007-E010",
        }
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {:?}", self.code(), self)
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    Copy,
    ArbitraryBitPattern,
    ZeroRepresentation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapabilityResult {
    Established(bool),
    Deferred { reason: &'static str },
    Unsupported { reason: &'static str },
}

/// Unsupported analysis is not evidence that a capability is false.
pub fn capability(ty: &CanonicalType, target: &Target, which: Capability) -> CapabilityResult {
    let Some(p) = ty.primitive() else {
        return CapabilityResult::Unsupported {
            reason: "nominal and aggregate analysis not implemented",
        };
    };
    let f = facts(p, target);
    match which {
        Capability::Copy if f.validity == Validity::Uninhabited => CapabilityResult::Deferred {
            reason: "Never Copy treatment deferred",
        },
        Capability::Copy => CapabilityResult::Established(true),
        Capability::ArbitraryBitPattern => CapabilityResult::Established(matches!(
            f.validity,
            Validity::AllBits { .. } | Validity::UniqueEmpty
        )),
        Capability::ZeroRepresentation => {
            CapabilityResult::Established(f.validity != Validity::Uninhabited)
        }
    }
}

pub(crate) fn primitive(ty: &CanonicalType) -> Result<Primitive, Error> {
    ty.primitive().ok_or(Error::UnsupportedTypeAnalysis)
}

#[derive(Clone, Copy)]
pub(crate) enum Interpretation {
    Other,
    Signed,
    Float {
        exponent_bits: u8,
        fraction_bits: u8,
    },
}
pub(crate) struct Facts {
    pub size: Option<u64>,
    pub alignment: Option<u64>,
    pub validity: Validity,
    pub interpretation: Interpretation,
}

pub(crate) fn alignment_storage_size(kind: AlignmentKind, platform_bits: u8) -> u64 {
    use AlignmentKind::*;
    match kind {
        Int16 => 2,
        Int32 | Float32 | Char32 => 4,
        Int64 | Float64 => 8,
        Platform => u64::from(platform_bits / 8),
    }
}

/// One metadata definition shared by layout, validity, interpretation and
/// capability queries. Target supplies only validated alignment/width choices.
pub(crate) fn facts(p: Primitive, t: &Target) -> Facts {
    use AlignmentKind::*;
    use Interpretation::*;
    use Primitive::*;
    let scalar = |width: u8, alignment, interpretation| Facts {
        size: Some(u64::from(width / 8)),
        alignment: Some(alignment),
        validity: Validity::AllBits { width },
        interpretation,
    };
    let aligned = |kind, interpretation| {
        scalar(
            (alignment_storage_size(kind, t.platform_bits()) * 8) as u8,
            t.alignment(kind),
            interpretation,
        )
    };
    let mut f = match p {
        I8 => scalar(8, 1, Signed),
        U8 => scalar(8, 1, Other),
        I16 => aligned(Int16, Signed),
        U16 => aligned(Int16, Other),
        I32 => aligned(Int32, Signed),
        U32 => aligned(Int32, Other),
        I64 => aligned(Int64, Signed),
        U64 => aligned(Int64, Other),
        Isize => aligned(Platform, Signed),
        Usize => aligned(Platform, Other),
        F32 => aligned(
            Float32,
            Float {
                exponent_bits: 8,
                fraction_bits: 23,
            },
        ),
        F64 => aligned(
            Float64,
            Float {
                exponent_bits: 11,
                fraction_bits: 52,
            },
        ),
        Bool => scalar(8, 1, Other),
        Char => aligned(Char32, Other),
        Unit => Facts {
            size: Some(0),
            alignment: Some(1),
            validity: Validity::UniqueEmpty,
            interpretation: Other,
        },
        Never => Facts {
            size: None,
            alignment: None,
            validity: Validity::Uninhabited,
            interpretation: Other,
        },
    };
    if p == Bool {
        f.validity = Validity::InclusiveRange {
            width: 8,
            min: 0,
            max: 1,
        };
    }
    if p == Char {
        f.validity = Validity::RangeWithExclusions {
            width: 32,
            min: 0,
            max: 0x10ffff,
            excluded: &[(0xd800, 0xdfff)],
        };
    }
    f
}
pub mod provenance;
