use super::{
    facts, primitive,
    target::{Endianness, Target},
    validity::{validate, RawRepresentation, Validity},
    Error, Interpretation,
};
use crate::CanonicalType;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByteOrder {
    Native,
    Little,
    Big,
}
fn resolve(order: ByteOrder, target: &Target) -> Endianness {
    match order {
        ByteOrder::Native => target.endianness(),
        ByteOrder::Little => Endianness::Little,
        ByteOrder::Big => Endianness::Big,
    }
}
pub fn encode(
    ty: &CanonicalType,
    target: &Target,
    raw: RawRepresentation,
    order: ByteOrder,
) -> Result<Vec<u8>, Error> {
    validate(ty, target, raw)?;
    let RawRepresentation::Bits(bits) = raw else {
        return Ok(vec![]);
    };
    let size = facts(primitive(ty)?, target)
        .size
        .expect("validated inhabited scalar") as usize;
    Ok(match resolve(order, target) {
        Endianness::Little => bits.to_le_bytes()[..size].to_vec(),
        Endianness::Big => bits.to_be_bytes()[8 - size..].to_vec(),
    })
}
pub fn decode(
    ty: &CanonicalType,
    target: &Target,
    bytes: &[u8],
    order: ByteOrder,
) -> Result<RawRepresentation, Error> {
    let p = primitive(ty)?;
    let f = facts(p, target);
    if f.validity == Validity::Uninhabited {
        return Err(Error::InvalidPrimitiveRepresentation(p));
    }
    let size = f.size.expect("inhabited primitive");
    if bytes.len() as u64 != size {
        return Err(Error::IncorrectByteLength {
            expected: size,
            actual: bytes.len(),
        });
    }
    let raw = if f.validity == Validity::UniqueEmpty {
        RawRepresentation::Empty
    } else {
        let mut buffer = [0u8; 8];
        let bits = match resolve(order, target) {
            Endianness::Little => {
                buffer[..bytes.len()].copy_from_slice(bytes);
                u64::from_le_bytes(buffer)
            }
            Endianness::Big => {
                buffer[8 - bytes.len()..].copy_from_slice(bytes);
                u64::from_be_bytes(buffer)
            }
        };
        RawRepresentation::Bits(bits)
    };
    validate(ty, target, raw)?;
    Ok(raw)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatKind {
    Zero,
    Subnormal,
    Normal,
    Infinity,
    QuietNaN,
    SignalingNaN,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloatClassification {
    pub negative: bool,
    pub kind: FloatKind,
}
/// Integer field inspection only: no host float conversion or arithmetic.
pub fn classify_float(
    ty: &CanonicalType,
    target: &Target,
    raw: RawRepresentation,
) -> Result<FloatClassification, Error> {
    let p = primitive(ty)?;
    let Interpretation::Float {
        exponent_bits,
        fraction_bits,
    } = facts(p, target).interpretation
    else {
        return Err(Error::UnsupportedOperation {
            operation: "classify_float",
            primitive: p,
        });
    };
    validate(ty, target, raw)?;
    let RawRepresentation::Bits(bits) = raw else {
        unreachable!("validated float");
    };
    let exponent_mask = (1u64 << exponent_bits) - 1;
    let fraction_mask = (1u64 << fraction_bits) - 1;
    let exponent = (bits >> fraction_bits) & exponent_mask;
    let fraction = bits & fraction_mask;
    let negative = bits >> (fraction_bits + exponent_bits) != 0;
    let kind = if exponent == 0 {
        if fraction == 0 {
            FloatKind::Zero
        } else {
            FloatKind::Subnormal
        }
    } else if exponent == exponent_mask {
        if fraction == 0 {
            FloatKind::Infinity
        } else if fraction & (1u64 << (fraction_bits - 1)) != 0 {
            FloatKind::QuietNaN
        } else {
            FloatKind::SignalingNaN
        }
    } else {
        FloatKind::Normal
    };
    Ok(FloatClassification { negative, kind })
}
/// Mathematical two's-complement interpretation; does not add Cernic i128.
pub fn interpret_signed(
    ty: &CanonicalType,
    target: &Target,
    raw: RawRepresentation,
) -> Result<i128, Error> {
    let p = primitive(ty)?;
    let f = facts(p, target);
    if !matches!(f.interpretation, Interpretation::Signed) {
        return Err(Error::UnsupportedOperation {
            operation: "interpret_signed",
            primitive: p,
        });
    }
    validate(ty, target, raw)?;
    let RawRepresentation::Bits(bits) = raw else {
        unreachable!("validated integer");
    };
    let width = f.size.expect("signed size") * 8;
    let value = i128::from(bits);
    Ok(if bits & (1u64 << (width - 1)) != 0 {
        value - (1i128 << width)
    } else {
        value
    })
}
