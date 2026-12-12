//! Bounded initialized Rust byte descriptions; not Cernic memory or readability.
use super::*;
use crate::{
    representation::{
        encoding::{decode, ByteOrder},
        target::Target,
    },
    CanonicalType,
};
#[derive(Clone, Debug)]
pub struct ByteEvidence {
    bytes: Vec<Option<u8>>,
}
impl ByteEvidence {
    pub fn new(extent: usize) -> Result<Self> {
        if extent > 4096 {
            return Err(model_error("byte extent"));
        }
        Ok(Self {
            bytes: vec![None; extent],
        })
    }
    pub fn write(&mut self, offset: usize, bytes: &[u8]) -> Result<()> {
        let end = offset
            .checked_add(bytes.len())
            .ok_or_else(|| model_error("write overflow"))?;
        let part = self
            .bytes
            .get_mut(offset..end)
            .ok_or_else(|| model_error("write bounds"))?;
        for (slot, b) in part.iter_mut().zip(bytes) {
            *slot = Some(*b);
        }
        Ok(())
    }
    pub fn zero(&mut self) {
        self.bytes.fill(Some(0));
    }
    pub fn written(&self) -> usize {
        self.bytes.iter().filter(|b| b.is_some()).count()
    }
    pub fn primitive(
        &self,
        ty: &CanonicalType,
        target: &Target,
        order: ByteOrder,
    ) -> Result<Evidence> {
        let bytes: Vec<u8> = self
            .bytes
            .iter()
            .copied()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| model_error("incomplete encoding"))?;
        Ok(Evidence::Primitive(decode(ty, target, &bytes, order)?))
    }
    /// No API in LAB-004 grants native byte-readability evidence, including padding.
    pub fn native_readability_established(&self) -> bool {
        false
    }
}
fn model_error(detail: &'static str) -> Error {
    Error {
        category: Category::ByteEvidence,
        detail,
        cause: None,
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaticCondition {
    Vacant,
    Initialized,
    Conditional,
    Unreachable,
}
pub fn join(a: StaticCondition, b: StaticCondition) -> StaticCondition {
    use StaticCondition::*;
    match (a, b) {
        (Unreachable, x) | (x, Unreachable) => x,
        (x, y) if x == y => x,
        _ => Conditional,
    }
}
