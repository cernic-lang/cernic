//! LAB-001 semantic identity and LAB-007.01 primitive representation.
//! Bounded aggregate layout; no parser, compatibility checker or generic solver.
#![forbid(unsafe_code)]

pub mod initialization;
pub mod inspection;
pub mod representation;

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Primitive {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    Isize,
    Usize,
    F32,
    F64,
    Bool,
    Char,
    Unit,
    Never,
}

/// Representation category only. Lifetimes and access authorization are not solved here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerKind {
    ReadReference,
    MutableReference,
    RawRead,
    RawMutable,
}
impl PointerKind {
    pub fn is_reference(self) -> bool {
        matches!(self, Self::ReadReference | Self::MutableReference)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewKind {
    Read,
    Mutable,
}

/// Caller-assigned declaration identity, independent of display name or layout.
/// Package/module naming and persistence are deliberately not specified by LAB-001.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DeclId(pub String);
impl From<&str> for DeclId {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Type {
    /// Lifetime-erased representation-analysis description; not a full reference contract.
    Pointer {
        kind: PointerKind,
        referent: Box<Type>,
    },
    SequenceView {
        kind: ViewKind,
        element: Box<Type>,
    },
    Primitive(Primitive),
    Nominal(DeclId, Vec<Argument>),
    Alias(DeclId),
    Tuple(Vec<Type>),
    /// Already established, nonnegative length. No expression evaluation.
    Array(Box<Type>, u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Argument {
    Type(Type),
    Const(IntegerConstant),
}

/// Already evaluated integer value. Type and representability are checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntegerConstant {
    pub ty: Primitive,
    pub value: i128,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parameter {
    Type,
    Const(Primitive),
}

#[derive(Clone, Debug)]
pub enum Declaration {
    Nominal {
        parameters: Vec<Parameter>,
    },
    /// Transparent non-parameterized alias; may name a concrete generic instance.
    Alias(Type),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathElement {
    Referent,
    ViewElement,
    TupleElement(usize),
    ArrayElement,
    Argument(usize),
    Alias(DeclId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiagnosticKind {
    UnknownDeclaration(DeclId),
    DuplicateDeclaration(DeclId),
    ExpectedAlias(DeclId),
    ExpectedNominal(DeclId),
    ArgumentCount {
        expected: usize,
        actual: usize,
    },
    ArgumentKind {
        expected: Parameter,
    },
    ConstantType {
        expected: Primitive,
        actual: Primitive,
    },
    ConstantRange {
        ty: Primitive,
        value: i128,
    },
    UnsupportedConstantType(Primitive),
    AliasCycle(Vec<DeclId>),
    ResourceLimit {
        resource: &'static str,
        limit: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub kind: DiagnosticKind,
    pub path: Vec<PathElement>,
}
impl Diagnostic {
    fn new(kind: DiagnosticKind) -> Self {
        Self { kind, path: vec![] }
    }
    fn at(mut self, step: PathElement) -> Self {
        self.path.insert(0, step);
        self
    }
    pub fn code(&self) -> &'static str {
        match self.kind {
            DiagnosticKind::UnknownDeclaration(_) => "LAB001-E001",
            DiagnosticKind::DuplicateDeclaration(_) => "LAB001-E002",
            DiagnosticKind::ExpectedAlias(_) | DiagnosticKind::ExpectedNominal(_) => "LAB001-E003",
            DiagnosticKind::ArgumentCount { .. } => "LAB001-E004",
            DiagnosticKind::ArgumentKind { .. } => "LAB001-E005",
            DiagnosticKind::ConstantType { .. } => "LAB001-E006",
            DiagnosticKind::ConstantRange { .. } => "LAB001-E007",
            DiagnosticKind::UnsupportedConstantType(_) => "LAB001-E008",
            DiagnosticKind::AliasCycle(_) => "LAB001-E009",
            DiagnosticKind::ResourceLimit { .. } => "LAB001-E010",
        }
    }
}
impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {:?} at {:?}", self.code(), self.kind, self.path)
    }
}
impl std::error::Error for Diagnostic {}

#[derive(Clone, Debug, PartialEq, Eq)]
enum CanonicalNode {
    Pointer {
        kind: PointerKind,
        referent: Box<CanonicalNode>,
    },
    SequenceView {
        kind: ViewKind,
        element: Box<CanonicalNode>,
    },
    Primitive(Primitive),
    Nominal(DeclId, Vec<CanonicalArgument>),
    Tuple(Vec<CanonicalNode>),
    Array(Box<CanonicalNode>, u64),
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum CanonicalArgument {
    Type(CanonicalNode),
    Const(IntegerConstant),
}

/// An alias-free validated value, not an arena index or a machine representation.
/// Equality requires the same caller-assigned declaration identity universe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanonicalType(CanonicalNode);

impl CanonicalType {
    /// Returns only an established primitive identity. Nominals and aggregates
    /// remain opaque; aliases have already been normalized by Context.
    pub fn primitive(&self) -> Option<Primitive> {
        match &self.0 {
            CanonicalNode::Primitive(p) => Some(*p),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_depth: usize,
    pub max_nodes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_depth: 128,
            max_nodes: 10_000,
        }
    }
}

#[derive(Default)]
pub struct Context {
    declarations: BTreeMap<DeclId, Declaration>,
}
impl Context {
    /// Read-only declaration lookup; no second declaration authority.
    pub fn declaration(&self, id: &DeclId) -> Option<&Declaration> {
        self.declarations.get(id)
    }
    /// Forward aliases are allowed; formation and cycles are checked on use.
    pub fn declare(&mut self, id: DeclId, declaration: Declaration) -> Result<(), Diagnostic> {
        if self.declarations.contains_key(&id) {
            return Err(Diagnostic::new(DiagnosticKind::DuplicateDeclaration(id)));
        }
        if let Declaration::Nominal { parameters } = &declaration {
            for p in parameters {
                if let Parameter::Const(ty) = p {
                    integer_range(*ty)?;
                }
            }
        }
        self.declarations.insert(id, declaration);
        Ok(())
    }
    pub fn canonicalize(&self, ty: &Type) -> Result<CanonicalType, Diagnostic> {
        self.canonicalize_with_limits(ty, Limits::default())
    }
    pub fn canonicalize_with_limits(
        &self,
        ty: &Type,
        limits: Limits,
    ) -> Result<CanonicalType, Diagnostic> {
        // A hard ceiling protects this recursive prototype even if a caller supplies huge limits.
        let limits = Limits {
            max_depth: limits.max_depth.min(128),
            ..limits
        };
        let mut state = State {
            limits,
            visited: 0,
            aliases: vec![],
        };
        self.normalize(ty, 0, &mut state).map(CanonicalType)
    }
    /// Equality only. False does not assert incompatibility or lack of conversion.
    pub fn identical(&self, left: &Type, right: &Type) -> Result<bool, Diagnostic> {
        Ok(self.canonicalize(left)? == self.canonicalize(right)?)
    }
    fn normalize(
        &self,
        ty: &Type,
        depth: usize,
        state: &mut State,
    ) -> Result<CanonicalNode, Diagnostic> {
        state.visit(depth)?;
        match ty {
            Type::Pointer { kind, referent } => Ok(CanonicalNode::Pointer {
                kind: *kind,
                referent: Box::new(
                    self.normalize(referent, depth + 1, state)
                        .map_err(|e| e.at(PathElement::Referent))?,
                ),
            }),
            Type::SequenceView { kind, element } => Ok(CanonicalNode::SequenceView {
                kind: *kind,
                element: Box::new(
                    self.normalize(element, depth + 1, state)
                        .map_err(|e| e.at(PathElement::ViewElement))?,
                ),
            }),
            Type::Primitive(p) => Ok(CanonicalNode::Primitive(*p)),
            Type::Tuple(elements) => {
                let mut result = Vec::new();
                for (i, element) in elements.iter().enumerate() {
                    result.push(
                        self.normalize(element, depth + 1, state)
                            .map_err(|e| e.at(PathElement::TupleElement(i)))?,
                    );
                }
                Ok(CanonicalNode::Tuple(result))
            }
            Type::Array(element, length) => Ok(CanonicalNode::Array(
                Box::new(
                    self.normalize(element, depth + 1, state)
                        .map_err(|e| e.at(PathElement::ArrayElement))?,
                ),
                *length,
            )),
            Type::Alias(id) => {
                if state.aliases.contains(id) {
                    let mut chain = state.aliases.clone();
                    chain.push(id.clone());
                    return Err(Diagnostic::new(DiagnosticKind::AliasCycle(chain)));
                }
                let target = match self.declarations.get(id) {
                    Some(Declaration::Alias(target)) => target,
                    Some(_) => {
                        return Err(Diagnostic::new(DiagnosticKind::ExpectedAlias(id.clone())))
                    }
                    None => {
                        return Err(Diagnostic::new(DiagnosticKind::UnknownDeclaration(
                            id.clone(),
                        )))
                    }
                };
                state.aliases.push(id.clone());
                let result = self
                    .normalize(target, depth + 1, state)
                    .map_err(|e| e.at(PathElement::Alias(id.clone())));
                state.aliases.pop();
                result
            }
            Type::Nominal(id, args) => {
                let params = match self.declarations.get(id) {
                    Some(Declaration::Nominal { parameters }) => parameters,
                    Some(_) => {
                        return Err(Diagnostic::new(DiagnosticKind::ExpectedNominal(id.clone())))
                    }
                    None => {
                        return Err(Diagnostic::new(DiagnosticKind::UnknownDeclaration(
                            id.clone(),
                        )))
                    }
                };
                if params.len() != args.len() {
                    return Err(Diagnostic::new(DiagnosticKind::ArgumentCount {
                        expected: params.len(),
                        actual: args.len(),
                    }));
                }
                let mut result = Vec::new();
                for (i, (arg, param)) in args.iter().zip(params).enumerate() {
                    let canonical = match (arg, param) {
                        (Argument::Type(t), Parameter::Type) => self
                            .normalize(t, depth + 1, state)
                            .map(CanonicalArgument::Type),
                        (Argument::Const(c), Parameter::Const(expected)) => state
                            .visit(depth + 1)
                            .and_then(|()| validate_constant(c, *expected))
                            .map(|()| CanonicalArgument::Const(c.clone())),
                        _ => Err(Diagnostic::new(DiagnosticKind::ArgumentKind {
                            expected: param.clone(),
                        })),
                    }
                    .map_err(|e| e.at(PathElement::Argument(i)))?;
                    result.push(canonical);
                }
                Ok(CanonicalNode::Nominal(id.clone(), result))
            }
        }
    }
}

struct State {
    limits: Limits,
    visited: usize,
    aliases: Vec<DeclId>,
}
impl State {
    fn visit(&mut self, depth: usize) -> Result<(), Diagnostic> {
        if depth > self.limits.max_depth {
            return Err(Diagnostic::new(DiagnosticKind::ResourceLimit {
                resource: "depth",
                limit: self.limits.max_depth,
            }));
        }
        if self.visited >= self.limits.max_nodes {
            return Err(Diagnostic::new(DiagnosticKind::ResourceLimit {
                resource: "nodes",
                limit: self.limits.max_nodes,
            }));
        }
        self.visited += 1;
        Ok(())
    }
}
fn integer_range(ty: Primitive) -> Result<(i128, i128), Diagnostic> {
    use Primitive::*;
    let range = match ty {
        I8 => (i8::MIN as i128, i8::MAX as i128),
        I16 => (i16::MIN as i128, i16::MAX as i128),
        I32 => (i32::MIN as i128, i32::MAX as i128),
        I64 => (i64::MIN as i128, i64::MAX as i128),
        U8 => (0, u8::MAX as i128),
        U16 => (0, u16::MAX as i128),
        U32 => (0, u32::MAX as i128),
        U64 => (0, u64::MAX as i128),
        _ => return Err(Diagnostic::new(DiagnosticKind::UnsupportedConstantType(ty))),
    };
    Ok(range)
}
fn validate_constant(c: &IntegerConstant, expected: Primitive) -> Result<(), Diagnostic> {
    if c.ty != expected {
        return Err(Diagnostic::new(DiagnosticKind::ConstantType {
            expected,
            actual: c.ty,
        }));
    }
    let (min, max) = integer_range(c.ty)?;
    if !(min..=max).contains(&c.value) {
        return Err(Diagnostic::new(DiagnosticKind::ConstantRange {
            ty: c.ty,
            value: c.value,
        }));
    }
    Ok(())
}
