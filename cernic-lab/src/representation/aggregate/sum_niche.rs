//! Shared selection, with scalar intervals and pointer exclusions kept distinct.
use super::*;
use crate::representation::pointer::{null_niche, PointerNullEvidence};
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NicheEvidence {
    Scalar(ScalarNiches),
    PointerNull {
        evidence: PointerNullEvidence,
        available: bool,
    },
}
impl State<'_, '_, '_> {
    pub(super) fn niche_for(&self, node: usize) -> Result<Option<NicheEvidence>> {
        match self.nodes[node].representation() {
            Representation::Primitive(_) => Ok(scalar_niches(
                self.nodes[node].identity(),
                self.resolver.target,
            )?
            .map(NicheEvidence::Scalar)),
            Representation::Pointer { kind, .. } => Ok(null_niche(self.resolver.target, *kind)?
                .map(|evidence| NicheEvidence::PointerNull {
                    evidence,
                    available: true,
                })),
            Representation::Sum(s) => match &s.encoding {
                SumEncoding::Niche { remaining, .. } => Ok(Some(remaining.clone())),
                _ => Ok(None), // single wrappers stay conservative (F27)
            },
            _ => Ok(None),
        }
    }
}
impl NicheEvidence {
    /// Width of the established encoding domain, not a scalar-validity claim.
    pub fn width(&self) -> u8 {
        match self {
            Self::Scalar(n) => n.width(),
            Self::PointerNull { evidence, .. } => evidence.target().pointers.address_bits,
        }
    }
    pub fn capacity(&self) -> u128 {
        match self {
            Self::Scalar(n) => n.capacity(),
            Self::PointerNull { available, .. } => u128::from(*available),
        }
    }
    /// Legacy scalar inspection. Pointer exclusions are not scalar intervals.
    /// Inspect the enum for pointer evidence; this list is empty for pointers.
    pub fn ranges(&self) -> &[ScalarRange] {
        match self {
            Self::Scalar(n) => n.ranges(),
            Self::PointerNull { .. } => &[],
        }
    }
    pub fn contains(&self, bits: u64) -> bool {
        match self {
            Self::Scalar(n) => n.contains(bits),
            Self::PointerNull {
                evidence,
                available,
            } => *available && bits == evidence.null(),
        }
    }
    pub fn allocate(&self, count: usize) -> Result<Option<(Vec<u64>, Self)>> {
        match self {
            Self::Scalar(n) => Ok(n
                .allocate(count)?
                .map(|(values, remaining)| (values, Self::Scalar(remaining)))),
            Self::PointerNull {
                evidence,
                available,
            } => {
                if count > 100_000 {
                    return Err(error("LAB007-E042", "numerical allocation limit 100000"));
                }
                if count == 0 {
                    return Ok(Some((vec![], self.clone())));
                }
                if !available || count != 1 {
                    return Ok(None);
                }
                Ok(Some((
                    vec![evidence.null()],
                    Self::PointerNull {
                        evidence: evidence.clone(),
                        available: false,
                    },
                )))
            }
        }
    }
    pub(super) fn select(
        self,
        state: &mut State<'_, '_, '_>,
        carrier_variant: usize,
        carrier_node: usize,
        others: Vec<usize>,
    ) -> Result<Option<SumEncoding>> {
        if let Self::Scalar(niches) = &self {
            if niches.available.len() > state.resolver.sum_limits.intervals {
                return Err(error("LAB007-E042", "interval limit"));
            }
            for _ in &niches.available {
                state.budget.work()?;
            }
        } else {
            state.budget.work()?;
        }
        Ok(self
            .allocate(others.len())?
            .map(|(values, remaining)| SumEncoding::Niche {
                carrier_variant,
                carrier_node,
                assigned: values.into_iter().zip(others).collect(),
                remaining,
            }))
    }
}
