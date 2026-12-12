use super::{facts, primitive, target::Target, Error};
use crate::{CanonicalType, Primitive};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawRepresentation {
    Empty,
    Bits(u64),
}

/// Descriptive query output, not an alternative way to authorize representations.
/// validate() always obtains the trusted descriptor from the canonical primitive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Validity {
    AllBits {
        width: u8,
    },
    InclusiveRange {
        width: u8,
        min: u64,
        max: u64,
    },
    RangeWithExclusions {
        width: u8,
        min: u64,
        max: u64,
        excluded: &'static [(u64, u64)],
    },
    UniqueEmpty,
    Uninhabited,
}
pub fn validity(ty: &CanonicalType, target: &Target) -> Result<Validity, Error> {
    Ok(facts(primitive(ty)?, target).validity)
}
pub fn validate(ty: &CanonicalType, target: &Target, raw: RawRepresentation) -> Result<(), Error> {
    let p = primitive(ty)?;
    validate_with(p, facts(p, target).validity, raw)
}
pub(crate) fn validate_with(
    p: Primitive,
    descriptor: Validity,
    raw: RawRepresentation,
) -> Result<(), Error> {
    use Validity::*;
    if descriptor == Uninhabited {
        return Err(Error::InvalidPrimitiveRepresentation(p));
    }
    if descriptor == UniqueEmpty {
        return if raw == RawRepresentation::Empty {
            Ok(())
        } else {
            Err(Error::IncorrectRepresentationForm(p))
        };
    }
    let RawRepresentation::Bits(bits) = raw else {
        return Err(Error::IncorrectRepresentationForm(p));
    };
    let width = match descriptor {
        AllBits { width } | InclusiveRange { width, .. } | RangeWithExclusions { width, .. } => {
            width
        }
        _ => unreachable!("empty and uninhabited handled above"),
    };
    // Width 64 accepts every u64; never shift a u64 by 64.
    if width < 64 && bits >> width != 0 {
        return Err(Error::WidthExceeded {
            primitive: p,
            width,
            bits,
        });
    }
    let valid = match descriptor {
        AllBits { .. } => true,
        InclusiveRange { min, max, .. } => (min..=max).contains(&bits),
        RangeWithExclusions {
            min, max, excluded, ..
        } => {
            (min..=max).contains(&bits)
                && !excluded.iter().any(|&(lo, hi)| (lo..=hi).contains(&bits))
        }
        _ => unreachable!("empty and uninhabited handled above"),
    };
    if valid {
        Ok(())
    } else {
        Err(Error::InvalidPrimitiveRepresentation(p))
    }
}
