//! Mathematical integer metadata shared by typing, validation and execution.
use crate::semantic::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversionPolicy {
    Checked,
    Wrapping,
    Saturating,
}
impl ConversionPolicy {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "checked" => Some(Self::Checked),
            "wrapping" => Some(Self::Wrapping),
            "saturating" => Some(Self::Saturating),
            _ => None,
        }
    }
}
impl std::fmt::Display for ConversionPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Checked => "checked",
            Self::Wrapping => "wrapping",
            Self::Saturating => "saturating",
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Integer {
    bits: u32,
    signed: bool,
}
impl Integer {
    pub fn of(ty: Type) -> Option<Self> {
        let (bits, signed) = match ty {
            Type::I8 => (8, true),
            Type::U8 => (8, false),
            Type::I16 => (16, true),
            Type::U16 => (16, false),
            Type::I32 => (32, true),
            Type::U32 => (32, false),
            Type::I64 => (64, true),
            Type::U64 => (64, false),
            _ => return None,
        };
        Some(Self { bits, signed })
    }
    pub fn bits(self) -> u32 {
        self.bits
    }
    pub fn signed(self) -> bool {
        self.signed
    }
    pub fn min(self) -> i128 {
        if self.signed {
            -(1i128 << (self.bits - 1))
        } else {
            0
        }
    }
    pub fn max(self) -> i128 {
        (1i128 << (self.bits - u32::from(self.signed))) - 1
    }
    pub fn contains(self, n: i128) -> bool {
        self.min() <= n && n <= self.max()
    }
    /// Fixed-width shift; count validation precedes every host shift.
    pub fn shift(self, value: i128, count: i128, right: bool) -> Option<i128> {
        if !self.contains(value) || count < 0 || count >= i128::from(self.bits) {
            return None;
        }
        let count = count as u32;
        if right {
            // i128 preserves signed arithmetic shift and nonnegative unsigned values.
            return Some(value >> count);
        }
        let mask = u64::MAX >> (64 - self.bits);
        let raw = (value as u64).wrapping_shl(count) & mask;
        Some(if self.signed && i128::from(raw) > self.max() {
            i128::from(raw) - (1i128 << self.bits)
        } else {
            i128::from(raw)
        })
    }
    /// `i128` holds every mathematical value of all supported source integers.
    pub fn convert(self, n: i128, policy: ConversionPolicy) -> Option<i128> {
        match policy {
            ConversionPolicy::Checked => self.contains(n).then_some(n),
            ConversionPolicy::Saturating => Some(n.clamp(self.min(), self.max())),
            ConversionPolicy::Wrapping => {
                let modulus = 1i128 << self.bits;
                let residue = n.rem_euclid(modulus);
                Some(if self.signed && residue > self.max() {
                    residue - modulus
                } else {
                    residue
                })
            }
        }
    }
}

/// Decode an unsigned literal spelling in linear time with bounded magnitude storage.
/// The lexer passes the complete ASCII alphanumeric/underscore candidate.
pub fn literal_magnitude(text: &str) -> Result<u64, LiteralError> {
    use LiteralError::InvalidSpelling;
    let bytes = text.as_bytes();
    let (radix, start) = match bytes {
        [b'0', b'x', ..] => (16, 2),
        [b'0', b'b', ..] => (2, 2),
        [b'0', b'o', ..] => (8, 2),
        [b'0', b'X' | b'B' | b'O', ..] => {
            return Err(InvalidSpelling("unsupported uppercase radix prefix"));
        }
        _ => (10, 0),
    };
    if start == bytes.len() {
        return Err(InvalidSpelling("missing integer literal digits"));
    }
    let mut value = Some(0u64);
    let mut previous_digit = false;
    for (at, &byte) in bytes.iter().enumerate().skip(start) {
        if byte == b'_' {
            if !previous_digit
                || !bytes
                    .get(at + 1)
                    .is_some_and(|b| digit(*b).is_some_and(|d| d < radix))
            {
                return Err(InvalidSpelling("invalid numeric separator placement"));
            }
            previous_digit = false;
            continue;
        }
        let d = digit(byte).filter(|d| *d < radix).ok_or(InvalidSpelling(
            if radix == 10 && byte.is_ascii_alphabetic() {
                "unsupported integer literal suffix"
            } else {
                "invalid digit for integer literal radix"
            },
        ))?;
        value = value.and_then(|v| v.checked_mul(u64::from(radix))?.checked_add(u64::from(d)));
        previous_digit = true;
    }
    value.ok_or(LiteralError::OutOfRange)
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiteralError {
    InvalidSpelling(&'static str),
    OutOfRange,
}
impl LiteralError {
    pub fn message(self) -> &'static str {
        match self {
            Self::InvalidSpelling(message) => message,
            Self::OutOfRange => "integer literal magnitude out of range (maximum u64)",
        }
    }
}
fn digit(byte: u8) -> Option<u32> {
    match byte {
        b'0'..=b'9' => Some(u32::from(byte - b'0')),
        b'a'..=b'f' => Some(u32::from(byte - b'a') + 10),
        b'A'..=b'F' => Some(u32::from(byte - b'A') + 10),
        _ => None,
    }
}
