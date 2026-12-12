//! LAB-007.03 numerical aggregate model; not memory validity or a stable ABI.
mod definitions;
mod placement;
mod queries;
mod resolver;
mod substitution;
use super::{arithmetic::LayoutError, Error as PrimitiveError};
use crate::{DeclId, Diagnostic};
pub use definitions::*;
pub use placement::*;
pub use queries::*;
pub use resolver::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cause {
    Pointer(super::pointer::PointerError),
    InvalidSumScalar(PrimitiveError),
    Sum {
        code: &'static str,
        detail: String,
    },
    MissingDefinition(DeclId),
    InvalidDeclaration(String),
    ConflictingDefinition(DeclId),
    ParameterReference(usize),
    ParameterKind(usize),
    InvalidLength(i128),
    UnresolvedDependency(String),
    Cycle,
    Depth(usize),
    Work(usize),
    Substitution(usize),
    Fields {
        actual: usize,
        maximum: usize,
    },
    UnknownField(String),
    InvalidPath {
        reason: &'static str,
        index: usize,
    },
    InvalidLimits,
    AdditionOverflow {
        operation: &'static str,
        left: u64,
        right: u64,
    },
    Canonical(Diagnostic),
    Primitive(PrimitiveError),
    Layout(LayoutError),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dependency {
    Variant {
        index: usize,
        name: String,
    },
    Nominal(DeclId),
    /// At most eight shallow argument descriptions, never a recursive tree dump.
    Instantiation {
        declaration: DeclId,
        arguments: Vec<String>,
        omitted: usize,
    },
    Field {
        index: usize,
        name: String,
    },
    Tuple(usize),
    ArrayElement,
    Query(usize),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AggregateError {
    pub cause: Cause,
    pub path: Vec<Dependency>,
}
impl AggregateError {
    pub fn code(&self) -> &'static str {
        match &self.cause {
            Cause::Pointer(e) => e.code(),
            Cause::InvalidSumScalar(_) => "LAB007-E043",
            Cause::Sum { code, .. } => code,
            Cause::MissingDefinition(_) => "LAB007-E020",
            Cause::InvalidDeclaration(_) | Cause::InvalidLimits => "LAB007-E021",
            Cause::ConflictingDefinition(_) => "LAB007-E022",
            Cause::ParameterReference(_) => "LAB007-E023",
            Cause::ParameterKind(_) => "LAB007-E024",
            Cause::InvalidLength(_) => "LAB007-E025",
            Cause::UnresolvedDependency(_) => "LAB007-E026",
            Cause::Cycle => "LAB007-E027",
            Cause::Depth(_) => "LAB007-E028",
            Cause::Work(_) => "LAB007-E029",
            Cause::Substitution(_) => "LAB007-E030",
            Cause::Fields { .. } => "LAB007-E031",
            Cause::UnknownField(_) => "LAB007-E032",
            Cause::InvalidPath { .. } => "LAB007-E033",
            Cause::AdditionOverflow { .. } => "LAB007-E013",
            Cause::Canonical(e) => e.code(),
            Cause::Primitive(e) => e.code(),
            Cause::Layout(e) => e.code(),
        }
    }
    pub(crate) fn at(mut self, step: Dependency, limit: usize) -> Self {
        self.path.insert(0, step);
        self.path.truncate(limit);
        self
    }
}
impl From<Cause> for AggregateError {
    fn from(cause: Cause) -> Self {
        Self {
            cause,
            path: vec![],
        }
    }
}
impl From<super::pointer::PointerError> for AggregateError {
    fn from(e: super::pointer::PointerError) -> Self {
        Cause::Pointer(e).into()
    }
}
impl From<Diagnostic> for AggregateError {
    fn from(e: Diagnostic) -> Self {
        Cause::Canonical(e).into()
    }
}
impl From<PrimitiveError> for AggregateError {
    fn from(e: PrimitiveError) -> Self {
        Cause::Primitive(e).into()
    }
}
impl From<LayoutError> for AggregateError {
    fn from(e: LayoutError) -> Self {
        Cause::Layout(e).into()
    }
}
impl std::fmt::Display for AggregateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {:?} at {:?}", self.code(), self.cause, self.path)
    }
}
impl std::error::Error for AggregateError {}
pub type Result<T> = std::result::Result<T, AggregateError>;

#[derive(Clone, Copy, Debug)]
pub struct AnalysisLimits {
    pub depth: usize,
    pub work: usize,
    pub fields: usize,
    pub substitution: usize,
    pub diagnostic_path: usize,
}
impl Default for AnalysisLimits {
    fn default() -> Self {
        Self {
            depth: 64,
            work: 100_000,
            fields: 1024,
            substitution: 10_000,
            diagnostic_path: 64,
        }
    }
}
impl AnalysisLimits {
    pub fn validate(self) -> Result<Self> {
        if self.depth == 0
            || self.depth > 64
            || self.work == 0
            || self.work > 1_000_000
            || self.fields == 0
            || self.fields > 1024
            || self.substitution == 0
            || self.substitution > 100_000
            || self.diagnostic_path == 0
            || self.diagnostic_path > 64
        {
            return Err(Cause::InvalidLimits.into());
        }
        Ok(self)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Accounting {
    pub work: usize,
    pub constructed_nodes: usize,
}
pub(crate) struct Budget {
    pub limits: AnalysisLimits,
    pub used: Accounting,
}
impl Budget {
    pub fn new(limits: AnalysisLimits) -> Result<Self> {
        Ok(Self {
            limits: limits.validate()?,
            used: Accounting::default(),
        })
    }
    pub fn work(&mut self) -> Result<()> {
        if self.used.work >= self.limits.work {
            return Err(Cause::Work(self.limits.work).into());
        }
        self.used.work += 1;
        Ok(())
    }
    pub fn node(&mut self, depth: usize) -> Result<()> {
        self.work()?;
        if depth > 128 {
            return Err(Cause::Substitution(self.limits.substitution).into());
        }
        if self.used.constructed_nodes >= self.limits.substitution {
            return Err(Cause::Substitution(self.limits.substitution).into());
        }
        self.used.constructed_nodes += 1;
        Ok(())
    }
    pub fn fields(&self, n: usize) -> Result<()> {
        if n > self.limits.fields {
            Err(Cause::Fields {
                actual: n,
                maximum: self.limits.fields,
            }
            .into())
        } else {
            Ok(())
        }
    }
}
pub(crate) fn add(a: u64, b: u64, operation: &'static str) -> Result<u64> {
    a.checked_add(b).ok_or_else(|| {
        Cause::AdditionOverflow {
            operation,
            left: a,
            right: b,
        }
        .into()
    })
}
