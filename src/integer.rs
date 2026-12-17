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
