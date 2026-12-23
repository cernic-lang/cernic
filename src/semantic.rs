use crate::aggregate::{ProjectionPath, ProjectionStep, Types};
use crate::{
    ast::*,
    diagnostics::{Diagnostic, Phase},
    source::Span,
};
use std::collections::HashMap;
#[path = "advanced_matching.rs"]
mod advanced_matching;
#[path = "matching.rs"]
mod matching;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Type {
    Reference {
        mutable: bool,
        to: Referent,
    },
    I8,
    U8,
    I16,
    U16,
    I32,
    I64,
    U32,
    U64,
    Bool,
    Unit,
    Enum(usize),
    /// Private captured variant observation; never a source type or owned enum.
    EnumObservation(usize),
    /// Private, immediately dispatched match capture; never a source value.
    EnumSelection(usize, bool),
    Struct(usize),
    Array(usize),
}
/// A reference cannot itself be a referent in this milestone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Referent {
    Enum(usize),
    I8,
    U8,
    I16,
    U16,
    I32,
    I64,
    U32,
    U64,
    Bool,
    Unit,
    Struct(usize),
    Array(usize),
}
impl Referent {
    pub fn ty(self) -> Type {
        match self {
            Self::Enum(n) => Type::Enum(n),
            Self::I8 => Type::I8,
            Self::U8 => Type::U8,
            Self::I16 => Type::I16,
            Self::U16 => Type::U16,
            Self::I32 => Type::I32,
            Self::I64 => Type::I64,
            Self::U32 => Type::U32,
            Self::U64 => Type::U64,
            Self::Bool => Type::Bool,
            Self::Unit => Type::Unit,
            Self::Struct(s) => Type::Struct(s),
            Self::Array(a) => Type::Array(a),
        }
    }
}
impl Type {
    pub fn reference(self, mutable: bool) -> Option<Self> {
        let to = match self {
            Self::Enum(n) => Referent::Enum(n),
            Self::EnumObservation(_) | Self::EnumSelection(..) => return None,
            Self::I8 => Referent::I8,
            Self::U8 => Referent::U8,
            Self::I16 => Referent::I16,
            Self::U16 => Referent::U16,
            Self::I32 => Referent::I32,
            Self::I64 => Referent::I64,
            Self::U32 => Referent::U32,
            Self::U64 => Referent::U64,
            Self::Bool => Referent::Bool,
            Self::Unit => Referent::Unit,
            Self::Struct(s) => Referent::Struct(s),
            Self::Array(a) => Referent::Array(a),
            Self::Reference { .. } => return None,
        };
        Some(Self::Reference { mutable, to })
    }
    pub fn referent(self) -> Option<Self> {
        if let Self::Reference { to, .. } = self {
            Some(to.ty())
        } else {
            None
        }
    }
    pub fn is_aggregate(self) -> bool {
        matches!(self, Self::Struct(_) | Self::Array(_))
    }
    pub fn integer(self) -> Option<crate::integer::Integer> {
        crate::integer::Integer::of(self)
    }
    pub fn is_integer(self) -> bool {
        self.integer().is_some()
    }
    pub fn signed(self) -> bool {
        self.integer().is_some_and(|n| n.signed())
    }
    /// Identity is exact compatibility; widening requires strict range inclusion.
    pub fn widens_to(self, target: Self) -> bool {
        self != target
            && match (self.integer(), target.integer()) {
                (Some(a), Some(b)) => b.min() <= a.min() && a.max() <= b.max(),
                _ => false,
            }
    }
}
impl std::fmt::Display for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Self::Reference { mutable, to } = self {
            return write!(f, "&{}{}", if *mutable { "mut " } else { "" }, to.ty());
        }
        if let Self::Array(id) = self {
            return write!(f, "array#{id}");
        }
        if let Self::Struct(id) = self {
            return write!(f, "struct#{id}");
        }
        if let Self::Enum(id) = self {
            return write!(f, "enum#{id}");
        }
        if let Self::EnumObservation(id) = self {
            return write!(f, "enum-observation#{id}");
        }
        if let Self::EnumSelection(id, consuming) = self {
            return write!(f, "enum-selection#{id}/{consuming}");
        }
        f.write_str(match self {
            Self::I8 => "i8",
            Self::U8 => "u8",
            Self::I16 => "i16",
            Self::U16 => "u16",
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::U32 => "u32",
            Self::U64 => "u64",
            Self::Bool => "bool",
            Self::Unit => "unit",
            Self::Struct(_)
            | Self::Array(_)
            | Self::Enum(_)
            | Self::EnumObservation(_)
            | Self::EnumSelection(..) => {
                unreachable!()
            }
            Self::Reference { .. } => unreachable!(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct Signature {
    pub name: String,
    pub parameters: Vec<Type>,
    pub result: Type,
    pub borrowed_return: Option<BorrowedReturnContract>,
    pub declaration: Span,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BorrowedReturnContract {
    pub origin: ReturnOrigin,
    pub field: ProjectionPath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnOrigin {
    Parameter(usize),
    Static(crate::static_data::StaticId),
}

pub(crate) fn projected_type(
    mut ty: Type,
    path: ProjectionPath,
    types: Types<'_>,
) -> Result<Type, &'static str> {
    for step in path.as_slice() {
        ty = match (*step, ty) {
            (ProjectionStep::Field(n), Type::Struct(s)) => types
                .structs
                .get(s)
                .and_then(|s| s.fields.get(n))
                .map(|(_, t)| *t)
                .ok_or("invalid field identity")?,
            (ProjectionStep::Index(n), Type::Array(a)) => {
                let a = types.arrays.get(a).ok_or("invalid array type identity")?;
                if n >= a.length {
                    return Err("array index out of bounds");
                }
                a.element
            }
            (ProjectionStep::Field(_), _) => {
                return Err("field projection requires a nominal struct");
            }
            (ProjectionStep::Variant { .. }, _) => {
                return Err("payload projection requires active-pattern authorization");
            }
            (ProjectionStep::Index(_), _) => return Err("index projection requires an array"),
        };
    }
    Ok(ty)
}
pub(crate) fn resolve_projection(
    ty: Type,
    field: &Projection,
    types: Types<'_>,
    constants: &HashMap<Span, usize>,
) -> Result<(ProjectionStep, Type), Diagnostic> {
    let step = match &field.kind {
        ProjectionKind::Index(n) => {
            ProjectionStep::Index(*constants.get(&n.span).ok_or_else(|| {
                error(
                    n.span,
                    "runtime-indexed borrowing or constant projection is unsupported",
                )
            })?)
        }
        ProjectionKind::Field(n) => {
            let Type::Struct(s) = ty else {
                return Err(error(n.span, "field access requires a struct"));
            };
            let index = types.structs[s]
                .fields
                .iter()
                .position(|(name, _)| name == &n.text)
                .ok_or_else(|| error(n.span, "unknown field"))?;
            ProjectionStep::Field(index)
        }
    };
    let result =
        projected_type(ty, ProjectionPath::step(step), types).map_err(|e| error(field.span, e))?;
    Ok((step, result))
}

/// Shared by signature resolution and raw IR validation; never infers a contract.
pub(crate) fn validate_return_contract(
    parameters: &[Type],
    result: Type,
    contract: Option<BorrowedReturnContract>,
    statics: &[crate::static_data::StaticData],
    types: Types<'_>,
) -> Result<(), &'static str> {
    let Type::Reference { mutable, to } = result else {
        return if contract.is_some() {
            Err("return origin contract requires a reference result")
        } else {
            Ok(())
        };
    };
    let contract = contract.ok_or("borrowed return requires an explicit 'from' origin contract")?;
    let parameter = match contract.origin {
        ReturnOrigin::Static(id) => {
            let storage = statics
                .get(id.0)
                .ok_or("invalid static return origin identity")?;
            if mutable {
                return Err("static return origin permits shared results only");
            }
            if projected_type(storage.ty, contract.field, types)? != to.ty() {
                return Err("borrowed return referent must match its static origin");
            }
            return Ok(());
        }
        ReturnOrigin::Parameter(p) => p,
    };
    let input = parameters
        .get(parameter)
        .ok_or("invalid borrowed return origin parameter index")?;
    let Type::Reference {
        mutable: input_mutable,
        to: input_to,
    } = input
    else {
        return Err("borrowed return origin must be a reference parameter");
    };
    if projected_type(input_to.ty(), contract.field, types)? != to.ty() {
        return Err("borrowed return referent must match its origin parameter");
    }
    if mutable && !input_mutable {
        return Err("borrowed return cannot grant exclusive access from a shared input");
    }
    Ok(())
}
#[derive(Debug, Clone)]
pub struct Local {
    pub name: String,
    pub ty: Type,
    pub mutable: bool,
    pub declaration: Span,
    pub scope: usize,
}
#[derive(Debug, Clone)]
pub struct Scope {
    pub parent: Option<usize>,
    pub span: Span,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    Declaration(Span),
    Pattern(Span),
    Static(crate::static_data::StaticId),
    StaticField(crate::static_data::StaticId, Box<ProjectionPath>),
    Constant(usize),
    ConstantField(usize, Box<ProjectionPath>),
    Function(usize),
    Local(usize),
    Field(usize, Box<ProjectionPath>),
    Length(usize),
}
#[derive(Debug, Clone)]
pub struct ResolvedUse {
    pub span: Span,
    pub target: Resolution,
}
#[derive(Debug, Clone)]
pub struct ExpressionType {
    pub span: Span,
    pub ty: Type,
}
#[derive(Debug, Clone)]
pub struct Widening {
    pub span: Span,
    pub from: Type,
    pub to: Type,
}
/// Checked source-order completion. Explicit entries index written initializers;
/// omitted entries hold immutable typed values, never default source expressions.
#[derive(Debug, Clone)]
pub enum FieldInitializer {
    Explicit(usize),
    Default(crate::const_eval::ConstValue),
}
#[derive(Debug, Clone)]
pub struct ConstructionPlan {
    pub nominal: usize,
    pub fields: Vec<(usize, FieldInitializer)>,
}
#[derive(Debug, Clone, Default)]
pub struct FunctionSemantics {
    pub matches: HashMap<Span, crate::enums::MatchPlan>,
    pub advanced_matches: HashMap<Span, crate::patterns::RuntimePlan>,
    pub required_patterns: HashMap<Span, crate::patterns::RequiredPlan>,
    pub variants: HashMap<Span, (crate::enums::VariantId, Vec<usize>)>,
    pub inspections: std::collections::HashSet<Span>,
    pub indexed: HashMap<Span, crate::indexed::AccessPlan>,
    pub materializations: Vec<(Span, crate::const_eval::ConstValue)>,
    pub repetitions: HashMap<Span, usize>,
    pub constructions: HashMap<Span, ConstructionPlan>,
    pub scopes: Vec<Scope>,
    /// Parameters first, then locals in declaration order. IDs are function-local.
    pub locals: Vec<Local>,
    pub uses: Vec<ResolvedUse>,
    pub expressions: Vec<ExpressionType>,
    pub widenings: Vec<Widening>,
}
#[derive(Debug, Clone)]
pub struct StructType {
    /// Nominal table entries distinguish products from closed sums.
    pub variants: Option<Vec<crate::enums::VariantType>>,
    /// Declaration opt-in, not proof of Copy eligibility.
    pub copy: bool,
    pub destructor: Option<usize>,
    pub name: String,
    pub fields: Vec<(String, Type)>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArrayType {
    pub element: Type,
    pub length: usize,
}
#[derive(Debug, Clone)]
pub struct CheckedProgram {
    pub statics: Vec<crate::static_data::StaticData>,
    pub constants: Vec<crate::named_constants::NamedConstant>,
    pub defaults: HashMap<(usize, usize), crate::const_eval::ConstValue>,
    pub constant_arena: crate::constant_values::ValueArena,
    pub(crate) capabilities: crate::aggregate::Capabilities,
    pub arrays: Vec<ArrayType>,
    pub structs: Vec<StructType>,
    pub syntax: Program,
    /// Function IDs are indices in these parallel vectors and syntax.functions.
    pub signatures: Vec<Signature>,
    pub functions: Vec<FunctionSemantics>,
}

fn error(span: Span, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Phase::Semantic, span, message)
}
pub(crate) fn type_name(name: &Name, types: Types<'_>) -> Result<Type, Diagnostic> {
    Ok(match name.text.as_str() {
        "i8" => Type::I8,
        "u8" => Type::U8,
        "i16" => Type::I16,
        "u16" => Type::U16,
        "i32" => Type::I32,
        "i64" => Type::I64,
        "u32" => Type::U32,
        "u64" => Type::U64,
        "bool" => Type::Bool,
        "unit" => Type::Unit,
        _ => types
            .structs
            .iter()
            .position(|s| s.name == name.text)
            .map(|id| {
                if types.structs[id].variants.is_some() {
                    Type::Enum(id)
                } else {
                    Type::Struct(id)
                }
            })
            .ok_or_else(|| {
                error(
                    name.span,
                    format!("unknown or unsupported type '{}'", name.text),
                )
            })?,
    })
}

pub fn check(syntax: Program) -> Result<CheckedProgram, Diagnostic> {
    if syntax.statics.len() > crate::static_data::MAX_STATICS {
        return Err(error(
            Span::new(0, 0),
            "static declaration resource limit exceeded (4096)",
        ));
    }
    let mut module = HashMap::new();
    for (id, c) in syntax.constants.iter().enumerate() {
        if module
            .insert(c.name.text.clone(), Resolution::Constant(id))
            .is_some()
        {
            return Err(error(
                c.name.span,
                format!("duplicate constant '{}'", c.name.text),
            ));
        }
    }
    for (id, s) in syntax.statics.iter().enumerate() {
        if module
            .insert(
                s.name.text.clone(),
                Resolution::Static(crate::static_data::StaticId(id)),
            )
            .is_some()
        {
            return Err(error(
                s.name.span,
                format!("duplicate static/value declaration '{}'", s.name.text),
            ));
        }
    }
    for (id, f) in syntax.functions.iter().enumerate() {
        if f.destructor.is_some() {
            continue;
        }
        if let Some(old) = module.insert(f.name.text.clone(), Resolution::Function(id)) {
            return Err(error(
                f.name.span,
                match old {
                    Resolution::Constant(_) => {
                        format!("constant/function name collision '{}'", f.name.text)
                    }
                    Resolution::Static(_) => {
                        format!("static/function name collision '{}'", f.name.text)
                    }
                    _ => format!("duplicate function '{}'", f.name.text),
                },
            ));
        }
    }
    let resolutions = crate::name_resolution::resolve(&syntax, &module)?;
    let prepared = crate::named_constants::evaluate(&syntax, &resolutions)?;
    let static_values = prepared.statics;
    let named = prepared.named;
    let arena = prepared.arena;
    let defaults = prepared.defaults;
    let structs = prepared.structs;
    let arrays = prepared.arrays;
    let annotations = prepared.annotations;
    let constants = prepared.integers;
    let shapes = crate::aggregate::validate_graph(Types {
        structs: &structs,
        arrays: &arrays,
    })
    .map_err(|(id, msg)| {
        error(
            syntax
                .structs
                .get(id)
                .map(|s| s.name.span)
                .or_else(|| {
                    syntax
                        .type_annotations
                        .iter()
                        .find(|name| {
                            annotations.get(&name.span).copied()
                                == id.checked_sub(structs.len()).map(Type::Array)
                        })
                        .map(|name| name.span)
                })
                .unwrap_or(Span::new(0, 0)),
            msg,
        )
    })?;
    let mut static_bytes = 0;
    for storage in &static_values {
        let layout = crate::native_layout::layout(
            storage.ty,
            Types {
                structs: &structs,
                arrays: &arrays,
            },
        )
        .map_err(|e| error(storage.declaration, e))?;
        crate::static_data::charge_bytes(&mut static_bytes, layout.size.max(1) as usize)
            .map_err(|e| error(storage.declaration, e))?;
    }
    let statics: Vec<_> = static_values
        .iter()
        .enumerate()
        .map(|(id, s)| crate::static_data::materialize(id, s, &arena))
        .collect();
    let mut signatures = Vec::new();
    for function in &syntax.functions {
        let borrowed_return = function
            .return_origin
            .as_ref()
            .map(|origin| {
                function
                    .parameters
                    .iter()
                    .position(|p| p.name.text == origin.text)
                    .map(ReturnOrigin::Parameter)
                    .or_else(|| match module.get(&origin.text) {
                        Some(Resolution::Static(id)) => Some(ReturnOrigin::Static(*id)),
                        _ => None,
                    })
                    .map(|origin| BorrowedReturnContract {
                        origin,
                        field: ProjectionPath::EMPTY,
                    })
                    .ok_or_else(|| {
                        error(
                            origin.span,
                            format!("unknown return origin parameter '{}'", origin.text),
                        )
                    })
            })
            .transpose()?;
        let mut borrowed_return = borrowed_return;
        if !function.return_field.is_empty() {
            let contract = borrowed_return
                .as_mut()
                .ok_or_else(|| error(function.span, "projected return requires an origin"))?;
            let mut ty = match contract.origin {
                ReturnOrigin::Parameter(p) => annotations[&function.parameters[p].ty.span]
                    .referent()
                    .ok_or_else(|| {
                        error(
                            function.span,
                            "projected return requires a borrowed nominal struct input",
                        )
                    })?,
                ReturnOrigin::Static(id) => statics[id.0].ty,
            };
            for field in &function.return_field {
                let (step, next) = resolve_projection(
                    ty,
                    field,
                    Types {
                        structs: &structs,
                        arrays: &arrays,
                    },
                    &constants,
                )
                .map_err(|e| {
                    error(
                        e.span,
                        if e.message == "unknown field" {
                            "unknown return origin field".into()
                        } else if e.message == "field access requires a struct" {
                            "projected return requires a borrowed nominal struct input".into()
                        } else {
                            format!("invalid return origin field/index: {}", e.message)
                        },
                    )
                })?;
                contract.field = contract
                    .field
                    .append(ProjectionPath::step(step))
                    .map_err(|e| error(field.span, e))?;
                ty = next;
            }
        }
        let signature = Signature {
            name: function.name.text.clone(),
            parameters: function
                .parameters
                .iter()
                .map(|p| annotations[&p.ty.span])
                .collect(),
            result: annotations[&function.result.span],
            borrowed_return,
            declaration: function.name.span,
        };
        validate_return_contract(
            &signature.parameters,
            signature.result,
            borrowed_return,
            &statics,
            Types {
                structs: &structs,
                arrays: &arrays,
            },
        )
        .map_err(|message| {
            error(
                function
                    .return_origin
                    .as_ref()
                    .map_or(function.result.span, |n| n.span),
                message,
            )
        })?;
        crate::aggregate::validate_signature(
            &signature.parameters,
            signature.result,
            &shapes,
            Types {
                structs: &structs,
                arrays: &arrays,
            },
        )
        .map_err(|e| error(function.span, e))?;
        signatures.push(signature);
    }
    let capabilities = crate::aggregate::Capabilities::derive(Types {
        structs: &structs,
        arrays: &arrays,
    })
    .map_err(|(id, message)| error(syntax.structs[id].name.span, message))?;
    let mut functions = Vec::new();
    let mut materialization_work = 0;
    let mut match_work = 0;
    for (function, signature) in syntax.functions.iter().zip(&signatures) {
        let mut checker = Checker {
            statics: &statics,
            arena: &arena,
            defaults: &defaults,
            shapes: &shapes,
            materialization_work: &mut materialization_work,
            match_work: &mut match_work,
            unavailable_guard_bindings: std::collections::HashSet::new(),
            annotations: &annotations,
            constants: &constants,
            capabilities: &capabilities,
            receiver: function.destructor.is_some(),
            signatures: &signatures,
            structs: &structs,
            arrays: &arrays,
            resolutions: &resolutions,
            named: &named,
            scope: 0,
            loop_depth: 0,
            info: FunctionSemantics {
                scopes: vec![Scope {
                    parent: None,
                    span: function.span,
                }],
                ..FunctionSemantics::default()
            },
        };
        for (parameter, ty) in function.parameters.iter().zip(&signature.parameters) {
            checker.declare(&parameter.name, *ty, false)?;
        }
        if checker.statements(&function.body, signature.result)?.normal
            && function.destructor.is_none()
        {
            return Err(error(
                function.name.span,
                "function is missing an explicit return statement on a reachable exit",
            ));
        }
        functions.push(checker.info);
    }
    Ok(CheckedProgram {
        statics,
        constants: named,
        constant_arena: arena,
        defaults,
        capabilities,
        arrays,
        structs,
        syntax,
        signatures,
        functions,
    })
}

/// Possible structural outcomes. No outcome means non-completing execution.
#[derive(Clone, Copy, Default)]
struct Flow {
    normal: bool,
    returns: bool,
    breaks: bool,
    continues: bool,
}
impl Flow {
    fn normal() -> Self {
        Self {
            normal: true,
            ..Self::default()
        }
    }
    fn union(self, other: Self) -> Self {
        Self {
            normal: self.normal || other.normal,
            returns: self.returns || other.returns,
            breaks: self.breaks || other.breaks,
            continues: self.continues || other.continues,
        }
    }
}
struct Checker<'a> {
    statics: &'a [crate::static_data::StaticData],
    defaults: &'a HashMap<(usize, usize), crate::const_eval::ConstValue>,
    arena: &'a crate::constant_values::ValueArena,
    shapes: &'a [crate::aggregate::Shape],
    materialization_work: &'a mut usize,
    match_work: &'a mut usize,
    unavailable_guard_bindings: std::collections::HashSet<usize>,
    annotations: &'a HashMap<Span, Type>,
    constants: &'a HashMap<Span, usize>,
    capabilities: &'a crate::aggregate::Capabilities,
    receiver: bool,
    structs: &'a [StructType],
    arrays: &'a [ArrayType],
    signatures: &'a [Signature],
    resolutions: &'a HashMap<Span, Resolution>,
    named: &'a [crate::named_constants::NamedConstant],
    scope: usize,
    loop_depth: usize,
    info: FunctionSemantics,
}
/// Syntactic decomposition only: constant values and runtime places retain
/// separate base resolution, typing, identity records and ownership checks.
struct ProjectionChain<'a> {
    base: &'a Expr,
    // Stored outermost first, consumed in source projection order.
    projections: Vec<&'a Projection>,
}
impl<'a> ProjectionChain<'a> {
    fn collect(mut base: &'a Expr, outer: Option<&'a Projection>) -> Result<Self, Diagnostic> {
        let mut projections = Vec::new();
        if let Some(outer) = outer {
            projections.push(outer);
        }
        while let ExprKind::Field { owner, field } = &ungroup(base).kind {
            if projections.len() == crate::aggregate::MAX_DEPTH {
                return Err(error(
                    field.span,
                    "projection path resource limit exceeded (64)",
                ));
            }
            projections.push(field);
            base = owner;
        }
        Ok(Self { base, projections })
    }
}
impl Checker<'_> {
    fn static_borrow(&mut self, operand: &Expr, mutable: bool) -> Result<Option<Type>, Diagnostic> {
        let chain = ProjectionChain::collect(operand, None)?;
        let ExprKind::Name(name) = &ungroup(chain.base).kind else {
            return Ok(None);
        };
        let Some(Resolution::Static(id)) = self.resolutions.get(&name.span) else {
            return Ok(None);
        };
        if mutable {
            return Err(error(
                operand.span,
                "exclusive borrowing of immutable static storage is forbidden",
            ));
        }
        let mut ty = self.statics[id.0].ty;
        let mut path = ProjectionPath::EMPTY;
        for field in chain.projections.into_iter().rev() {
            let (step, next) = resolve_projection(ty, field, self.types(), self.constants)?;
            path = path
                .append(ProjectionPath::step(step))
                .map_err(|e| error(field.span, e))?;
            ty = next;
        }
        self.info.uses.push(ResolvedUse {
            span: operand.span,
            target: Resolution::StaticField(*id, Box::new(path)),
        });
        Ok(ty.reference(false))
    }

    fn constant_value(
        &self,
        expr: &Expr,
    ) -> Result<Option<(usize, Box<ProjectionPath>, crate::const_eval::ConstValue)>, Diagnostic>
    {
        let chain = ProjectionChain::collect(expr, None)?;
        let ExprKind::Name(name) = &ungroup(chain.base).kind else {
            return Ok(None);
        };
        let Some(Resolution::Constant(id)) = self.resolutions.get(&name.span) else {
            // Runtime chains stop after base classification: do not resolve their
            // prefixes as constant values before ordinary place checking.
            return Ok(None);
        };
        let mut value = self.named[*id].value;
        let mut path = ProjectionPath::EMPTY;
        for field in chain.projections.into_iter().rev() {
            let (step, _) = resolve_projection(value.ty(), field, self.types(), self.constants)?;
            path = path
                .append(ProjectionPath::step(step))
                .map_err(|m| error(field.span, m))?;
            let (ProjectionStep::Field(index) | ProjectionStep::Index(index)) = step else {
                return Err(error(expr.span, "invalid constant projection"));
            };
            value = self.arena.children(value)[index];
        }
        Ok(Some((*id, Box::new(path), value)))
    }
    fn types(&self) -> Types<'_> {
        Types {
            structs: self.structs,
            arrays: self.arrays,
        }
    }
    fn statements(
        &mut self,
        statements: &[Statement],
        result_type: Type,
    ) -> Result<Flow, Diagnostic> {
        let mut flow = Flow::normal();
        for statement in statements {
            // Always check unreachable source, but exclude its outcomes.
            let next = self.statement(statement, result_type)?;
            if flow.normal {
                flow.normal = false;
                flow = flow.union(next);
            }
        }
        Ok(flow)
    }
    fn block(&mut self, block: &Block, result_type: Type) -> Result<Flow, Diagnostic> {
        let parent = self.scope;
        self.scope = self.info.scopes.len();
        self.info.scopes.push(Scope {
            parent: Some(parent),
            span: block.span,
        });
        let result = self.statements(&block.statements, result_type);
        self.scope = parent;
        result
    }
    fn statement(&mut self, statement: &Statement, result_type: Type) -> Result<Flow, Diagnostic> {
        match &statement.kind {
            StatementKind::Match(m) => self.match_statement(m, result_type),
            StatementKind::Block(block) => self.block(block, result_type),
            StatementKind::While { condition, body } => {
                self.expected(condition, Type::Bool, "while condition requires bool")?;
                self.loop_depth += 1;
                let flow = self.block(body, result_type)?;
                self.loop_depth -= 1;
                Ok(Flow {
                    normal: true,
                    returns: flow.returns,
                    ..Flow::default()
                })
            }
            StatementKind::Loop(body) => {
                self.loop_depth += 1;
                let flow = self.block(body, result_type)?;
                self.loop_depth -= 1;
                Ok(Flow {
                    normal: flow.breaks,
                    returns: flow.returns,
                    ..Flow::default()
                })
            }
            StatementKind::Break | StatementKind::Continue => {
                let is_break = matches!(statement.kind, StatementKind::Break);
                if self.loop_depth == 0 {
                    return Err(error(
                        statement.span,
                        if is_break {
                            "break outside a loop"
                        } else {
                            "continue outside a loop"
                        },
                    ));
                }
                Ok(Flow {
                    breaks: is_break,
                    continues: !is_break,
                    ..Flow::default()
                })
            }
            StatementKind::If {
                condition,
                then_block,
                otherwise,
            } => {
                self.expected(condition, Type::Bool, "if condition requires bool")?;
                let yes = self.block(then_block, result_type)?;
                let no = if let Some(otherwise) = otherwise {
                    self.statement(otherwise, result_type)?
                } else {
                    Flow::normal()
                };
                Ok(yes.union(no))
            }
            _ => self.value_statement(statement, result_type),
        }
    }
    fn value_statement(
        &mut self,
        statement: &Statement,
        result_type: Type,
    ) -> Result<Flow, Diagnostic> {
        match &statement.kind {
            StatementKind::Binding {
                mutable,
                name,
                ty,
                value,
            } => {
                let ty = self.annotations[&ty.span];
                if let Some(value) = value {
                    self.expected(value, ty, "incompatible initializer type")?;
                }
                self.declare(name, ty, *mutable)?;
            }
            StatementKind::Assign { name, value } => {
                let id = self.local(name)?;
                self.owned_place(id, name.span)?;
                let local = &self.info.locals[id];
                let ty = local.ty;
                self.info.uses.push(ResolvedUse {
                    span: name.span,
                    target: Resolution::Local(id),
                });
                self.expected(value, ty, "incompatible assignment type")?;
            }
            StatementKind::Write { target, value } => {
                let ty = match &ungroup(target).kind {
                    ExprKind::Deref(reference) => self.reference_place(reference, true)?.1,
                    ExprKind::Field { owner, field } => {
                        if let Some(ty) = self.indexed_expression(target, true)? {
                            self.expected(value, ty, "incompatible indexed assignment type")?;
                            return Ok(Flow::normal());
                        }
                        let (local, index, ty) = self.field(owner, field)?;
                        self.field_permission(local, true, target.span)?;
                        if ty.is_aggregate() || matches!(ty, Type::Enum(_)) {
                            return Err(error(
                                target.span,
                                "aggregate-field replacement is unsupported",
                            ));
                        }
                        self.info.uses.push(ResolvedUse {
                            span: owner.span,
                            target: Resolution::Local(local),
                        });
                        self.info.uses.push(ResolvedUse {
                            span: field.span,
                            target: Resolution::Field(local, Box::new(index)),
                        });
                        ty
                    }
                    _ => {
                        return Err(error(
                            target.span,
                            "assignment requires a local or supported borrowed place",
                        ));
                    }
                };
                if ty.is_aggregate() || matches!(ty, Type::Enum(_)) {
                    return Err(error(
                        target.span,
                        "whole-aggregate replacement through references is unsupported",
                    ));
                }
                self.expected(value, ty, "incompatible borrowed assignment type")?;
            }
            StatementKind::Call(expr) => {
                self.expression(expr, None)?;
            }
            StatementKind::Drop(expr) => {
                let name = place_name(expr)
                    .ok_or_else(|| error(expr.span, "drop requires a whole local or parameter"))?;
                let id = self.local(name)?;
                self.owned_place(id, expr.span)?;
                self.info.uses.push(ResolvedUse {
                    span: expr.span,
                    target: Resolution::Local(id),
                });
            }
            StatementKind::Return(value) => {
                if let Some(value) = value {
                    self.expected(value, result_type, "incompatible return type")?;
                } else if result_type != Type::Unit {
                    return Err(error(
                        statement.span,
                        format!("expected return value of type {}, found unit", result_type),
                    ));
                }
                return Ok(Flow {
                    returns: true,
                    ..Flow::default()
                });
            }
            _ => unreachable!("dispatched statement"),
        }
        Ok(Flow::normal())
    }

    fn owned_place(&self, id: usize, span: Span) -> Result<(), Diagnostic> {
        if self.receiver && id == 0 {
            Err(error(
                span,
                "destructor receiver is not a transferable owned place",
            ))
        } else {
            Ok(())
        }
    }
    fn declare(&mut self, name: &Name, ty: Type, mutable: bool) -> Result<(), Diagnostic> {
        self.info.locals.push(Local {
            name: name.text.clone(),
            ty,
            mutable,
            declaration: name.span,
            scope: self.scope,
        });
        Ok(())
    }
    fn local(&self, name: &Name) -> Result<usize, Diagnostic> {
        let id = match self.resolutions.get(&name.span) {
            Some(Resolution::Declaration(span) | Resolution::Pattern(span)) => self
                .info
                .locals
                .iter()
                .rposition(|l| {
                    l.declaration == *span && {
                        let mut at = Some(self.scope);
                        let mut found = false;
                        while let Some(s) = at {
                            if s == l.scope {
                                found = true;
                                break;
                            }
                            at = self.info.scopes[s].parent;
                        }
                        found
                    }
                })
                .ok_or_else(|| error(name.span, "binding is unavailable in this context")),
            Some(Resolution::Local(id)) => Ok(*id),
            Some(Resolution::Static(_)) => Err(error(
                name.span,
                "direct static reads, assignment, move and drop are unsupported; use an explicit shared borrow",
            )),
            Some(Resolution::Constant(_)) => Err(error(
                name.span,
                "named constant is a value, not a local place; direct assignment, move, drop and borrowing are unsupported",
            )),
            _ => Err(error(
                name.span,
                format!("undefined identifier '{}'", name.text),
            )),
        }?;
        if self.unavailable_guard_bindings.contains(&id) {
            return Err(error(
                name.span,
                "non-Copy and exclusive pattern bindings are unavailable before guard commitment",
            ));
        }
        Ok(id)
    }
    fn function(&self, name: &Name) -> Result<usize, Diagnostic> {
        match self.resolutions.get(&name.span) {
            Some(Resolution::Function(id)) => Ok(*id),
            Some(Resolution::Local(_) | Resolution::Declaration(_) | Resolution::Pattern(_)) => {
                Err(error(
                    name.span,
                    format!(
                        "'{}' is a local binding, not a callable function",
                        name.text
                    ),
                ))
            }
            Some(Resolution::Constant(_)) => Err(error(
                name.span,
                "named constant is not a callable function",
            )),
            _ => Err(error(
                name.span,
                format!("undefined function '{}'", name.text),
            )),
        }
    }
    fn name_type(&self, name: &Name) -> Result<Type, Diagnostic> {
        match self.resolutions.get(&name.span) {
            Some(Resolution::Constant(id)) => Ok(self.named[*id].ty),
            Some(Resolution::Function(_)) => Err(error(
                name.span,
                "function identity is not a primitive value",
            )),
            _ => Ok(self.info.locals[self.local(name)?].ty),
        }
    }
    fn adapt(&mut self, span: Span, from: Type, to: Type, reason: &str) -> Result<(), Diagnostic> {
        if from == to {
            return Ok(());
        }
        if from.widens_to(to) {
            self.info.widenings.push(Widening { span, from, to });
            Ok(())
        } else {
            Err(error(
                span,
                format!(
                    "{reason}: expected {to}, found {from}; no implicit conversion is permitted"
                ),
            ))
        }
    }
    fn expected(&mut self, expr: &Expr, ty: Type, reason: &str) -> Result<(), Diagnostic> {
        let actual = self.expression(expr, Some(ty))?;
        self.adapt(expr.span, actual, ty, reason)
    }
    fn constant_type(&self, expr: &Expr) -> Result<Option<Type>, Diagnostic> {
        Ok(self.constant_value(expr)?.map(|(_, _, value)| value.ty()))
    }
    /// Discover operand types without retaining large place/projection temporaries
    /// in recursive frames or assigning default types prematurely.
    fn established(&mut self, expr: &Expr) -> Result<Option<Type>, Diagnostic> {
        match &expr.kind {
            ExprKind::Match(m) => self.established_match(m),
            ExprKind::Group(inner) => self.established(inner),
            ExprKind::Unary {
                op: UnaryOp::Not, ..
            } => Ok(Some(Type::Bool)),
            ExprKind::Unary { operand, .. } => self.established(operand),
            ExprKind::Binary { op, left, right } => {
                if shift_operation(*op) {
                    self.established(left)
                } else if integer_operation(*op) {
                    established_operands(
                        *op,
                        self.established(left)?,
                        self.established(right)?,
                        expr.span,
                    )
                } else {
                    Ok(Some(Type::Bool))
                }
            }
            _ => self.established_leaf(expr),
        }
    }
    fn established_leaf(&self, expr: &Expr) -> Result<Option<Type>, Diagnostic> {
        if let Some(ty) = self.constant_type(expr)? {
            return Ok(Some(ty));
        }
        Ok(match &expr.kind {
            ExprKind::Match(_) => None,
            ExprKind::Variant {
                nominal, variant, ..
            } => Some(Type::Enum(
                crate::enums::resolve(nominal, variant, self.types())?.nominal,
            )),
            ExprKind::Unit => Some(Type::Unit),
            ExprKind::Borrow { .. } | ExprKind::Array(_) | ExprKind::Repeat { .. } => None,
            ExprKind::Deref(reference) => {
                let name = place_name(reference).ok_or_else(|| {
                    error(reference.span, "dereference requires a reference binding")
                })?;
                self.info.locals[self.local(name)?].ty.referent()
            }
            ExprKind::Construct { name, .. } => Some(type_name(name, self.types())?),
            ExprKind::Field { owner, field } => Some(if self.length(owner, field)?.is_some() {
                Type::U64
            } else {
                self.field_type(owner, field)?
            }),
            ExprKind::Move(operand) => {
                let name = place_name(operand).ok_or_else(|| {
                    error(
                        operand.span,
                        "move requires a whole local or parameter place",
                    )
                })?;
                Some(self.info.locals[self.local(name)?].ty)
            }
            ExprKind::Integer(_) => None,
            ExprKind::Boolean(_) => Some(Type::Bool),
            ExprKind::Name(name) => Some(self.name_type(name)?),
            ExprKind::Convert { destination, .. } => {
                Some(conversion_type(destination, self.types())?)
            }
            ExprKind::Call { name, .. } => Some(self.signatures[self.function(name)?].result),
            _ => unreachable!("dispatched expression"),
        })
    }
    fn field(
        &self,
        owner: &Expr,
        field: &Projection,
    ) -> Result<(usize, ProjectionPath, Type), Diagnostic> {
        let chain = ProjectionChain::collect(owner, Some(field))?;
        let base = match &ungroup(chain.base).kind {
            ExprKind::Deref(base) => base.as_ref(),
            _ => chain.base,
        };
        let name = place_name(base).ok_or_else(|| {
            error(
                chain.base.span,
                "field access requires a local or parameter owner",
            )
        })?;
        let local = self.local(name)?;
        let owner_ty = self.info.locals[local].ty;
        if base.span != chain.base.span && owner_ty.referent().is_none() {
            return Err(error(chain.base.span, "expected reference type"));
        }
        let mut ty = owner_ty.referent().unwrap_or(owner_ty);
        let mut path = ProjectionPath::EMPTY;
        for field in chain.projections.into_iter().rev() {
            let (step, next) = resolve_projection(ty, field, self.types(), self.constants)?;
            path = path
                .append(ProjectionPath::step(step))
                .map_err(|m| error(field.span, m))?;
            ty = next;
        }
        Ok((local, path, ty))
    }
    // Type evidence only: dynamic steps produce no fabricated canonical path.
    fn field_type(&self, owner: &Expr, field: &Projection) -> Result<Type, Diagnostic> {
        let chain = ProjectionChain::collect(owner, Some(field))?;
        let base = match &ungroup(chain.base).kind {
            ExprKind::Deref(e) => e.as_ref(),
            _ => chain.base,
        };
        let name = place_name(base).ok_or_else(|| {
            error(
                base.span,
                "field access requires a local or parameter owner",
            )
        })?;
        let root = self.info.locals[self.local(name)?].ty;
        if base.span != chain.base.span && root.referent().is_none() {
            return Err(error(base.span, "expected reference type"));
        }
        let mut ty = root.referent().unwrap_or(root);
        for p in chain.projections.into_iter().rev() {
            ty = if let ProjectionKind::Index(e) = &p.kind
                && !self.constants.contains_key(&e.span)
            {
                let Type::Array(a) = ty else {
                    return Err(error(p.span, "index projection requires an array"));
                };
                self.arrays[a].element
            } else {
                resolve_projection(ty, p, self.types(), self.constants)?.1
            };
        }
        Ok(ty)
    }
    fn has_runtime_index(&self, expr: &Expr) -> Result<bool, Diagnostic> {
        Ok(ProjectionChain::collect(expr, None)?.projections.iter().any(|p|
            matches!(&p.kind, ProjectionKind::Index(e) if !self.constants.contains_key(&e.span))))
    }
    fn indexed_expression(&mut self, expr: &Expr, write: bool) -> Result<Option<Type>, Diagnostic> {
        if !self.has_runtime_index(expr)? {
            return Ok(None);
        }
        let chain = ProjectionChain::collect(expr, None)?;
        let base = match &ungroup(chain.base).kind {
            ExprKind::Deref(e) => e.as_ref(),
            _ => chain.base,
        };
        let name = place_name(base).ok_or_else(|| {
            error(
                base.span,
                "indexed access requires a local or reference binding",
            )
        })?;
        let local = self.local(name)?;
        if write {
            self.field_permission(local, true, expr.span)?;
        }
        let root = self.info.locals[local].ty;
        if base.span != chain.base.span && root.referent().is_none() {
            return Err(error(base.span, "expected reference type"));
        }
        let mut ty = root.referent().unwrap_or(root);
        let mut path = Vec::new();
        for p in chain.projections.into_iter().rev() {
            if let ProjectionKind::Index(index) = &p.kind
                && !self.constants.contains_key(&index.span)
            {
                let Type::Array(a) = ty else {
                    return Err(error(p.span, "index projection requires an array"));
                };
                let element = self.arrays[a].element;
                let it = self.expression(index, None)?;
                if !it.is_integer() {
                    return Err(error(index.span, "runtime array index requires an integer"));
                }
                path.push(crate::indexed::Step::Runtime);
                ty = element;
            } else {
                let (step, next) = resolve_projection(ty, p, self.types(), self.constants)?;
                path.push(crate::indexed::Step::Fixed(step));
                ty = next;
            }
        }
        if write && (ty.is_aggregate() || matches!(ty, Type::Enum(_))) {
            return Err(error(
                expr.span,
                "indexed assignment requires a primitive subobject",
            ));
        }
        if !write
            && !self.capabilities.get(ty).copy
            && !self.info.inspections.contains(&ungroup(expr).span)
        {
            return Err(error(expr.span, "runtime-indexed extraction requires Copy"));
        }
        if self.receiver
            && local == 0
            && (write
                || ty.is_aggregate()
                || (matches!(ty, Type::Enum(_))
                    && !self.info.inspections.contains(&ungroup(expr).span)))
        {
            return Err(error(
                expr.span,
                "restricted receiver permits only primitive field inspection",
            ));
        }
        self.info.indexed.insert(
            ungroup(expr).span,
            crate::indexed::AccessPlan {
                root: crate::ir::PlaceId(local),
                path: path.into_boxed_slice(),
            },
        );
        Ok(Some(ty))
    }
    fn length(&self, owner: &Expr, field: &Projection) -> Result<Option<usize>, Diagnostic> {
        if !matches!(&field.kind, ProjectionKind::Field(n) if n.text == "len") {
            return Ok(None);
        }
        if let Some(name) = place_name(owner) {
            let local = self.local(name)?;
            let ty = self.info.locals[local].ty;
            if matches!(ty.referent().unwrap_or(ty), Type::Array(_)) {
                return Ok(Some(local));
            }
        }
        Ok(None)
    }

    fn field_permission(&self, local: usize, mutable: bool, span: Span) -> Result<(), Diagnostic> {
        self.owned_place(local, span)?;
        let local = &self.info.locals[local];
        let allowed = match local.ty {
            Type::Reference { mutable, .. } => mutable,
            _ => local.mutable,
        };
        if mutable && !allowed {
            return Err(error(
                span,
                "field mutation or exclusive borrow requires a mutable owner or exclusive reference",
            ));
        }
        Ok(())
    }
    fn reference_place(
        &mut self,
        expr: &Expr,
        exclusive: bool,
    ) -> Result<(usize, Type), Diagnostic> {
        let name = place_name(expr)
            .ok_or_else(|| error(expr.span, "reference access requires a reference binding"))?;
        let id = self.local(name)?;
        let Type::Reference { mutable, to } = self.info.locals[id].ty else {
            return Err(error(expr.span, "expected reference type"));
        };
        if exclusive && !mutable {
            return Err(error(
                expr.span,
                "exclusive access requires an exclusive reference",
            ));
        }
        self.info.uses.push(ResolvedUse {
            span: expr.span,
            target: Resolution::Local(id),
        });
        Ok((id, to.ty()))
    }
    fn record(&mut self, expr: &Expr, ty: Type) -> Type {
        self.info.expressions.push(ExpressionType {
            span: expr.span,
            ty,
        });
        ty
    }
    // Keep recursive dispatch separate from inline projection paths and from
    // large per-variant temporaries, including Result propagation temporaries.
    fn expression(&mut self, expr: &Expr, context: Option<Type>) -> Result<Type, Diagnostic> {
        if let Some(ty) = self.materialized_expression(expr)? {
            return Ok(ty);
        }
        if matches!(expr.kind, ExprKind::Field { .. })
            && let Some(ty) = self.indexed_expression(expr, false)?
        {
            return Ok(self.record(expr, ty));
        }
        let ty = match &expr.kind {
            ExprKind::Convert { .. } => self.conversion_expression(expr),
            ExprKind::Binary { op, .. } if shift_operation(*op) => {
                self.shift_expression(expr, context)
            }
            ExprKind::Call { .. } => self.call_expression(expr),
            ExprKind::Binary {
                op: BinaryOp::ShortCircuitAnd | BinaryOp::ShortCircuitOr,
                left,
                right,
            } => self.logical_expression(left, right),
            ExprKind::Binary { .. } => self.binary_expression(expr, context),
            ExprKind::Match(m) => self.match_value(m, context),
            ExprKind::Unary { .. } => self.unary_expression(expr, context),
            ExprKind::Variant { .. }
            | ExprKind::Integer(_)
            | ExprKind::Boolean(_)
            | ExprKind::Unit
            | ExprKind::Name(_)
            | ExprKind::Group(_) => self.primitive_expression(expr, context),
            ExprKind::Repeat { .. } => self.repetition_expression(expr, context),
            ExprKind::Array(_) => self.array_expression(expr, context),
            ExprKind::Construct { .. } => self.construct_expression(expr),
            _ => self.place_expression(expr),
        }?;
        Ok(self.record(expr, ty))
    }
    fn materialized_expression(&mut self, expr: &Expr) -> Result<Option<Type>, Diagnostic> {
        if matches!(expr.kind, ExprKind::Name(_) | ExprKind::Field { .. })
            && let Some((id, path, value)) = self.constant_value(expr)?
        {
            crate::constant_values::charge(
                self.materialization_work,
                self.arena.expanded(value),
                crate::constant_values::MAX_MATERIALIZATION_UNITS,
                expr.span,
                "cumulative constant materialization/repetition",
            )?;
            self.info.materializations.push((expr.span, value));
            self.info.uses.push(ResolvedUse {
                span: expr.span,
                target: if path.is_empty() {
                    Resolution::Constant(id)
                } else {
                    Resolution::ConstantField(id, path)
                },
            });
            return Ok(Some(self.record(expr, value.ty())));
        }
        Ok(None)
    }
    fn conversion_expression(&mut self, expr: &Expr) -> Result<Type, Diagnostic> {
        let ExprKind::Convert {
            destination,
            operand,
            ..
        } = &expr.kind
        else {
            unreachable!()
        };
        let target = conversion_type(destination, self.types())?;
        if !self.expression(operand, None)?.is_integer() {
            return Err(error(
                operand.span,
                "integer conversion requires an integer operand",
            ));
        }
        Ok(target)
    }
    fn call_expression(&mut self, expr: &Expr) -> Result<Type, Diagnostic> {
        Ok(match &expr.kind {
            ExprKind::Call { name, arguments } => {
                let id = self.function(name)?;
                let signature = &self.signatures[id];
                if arguments.len() != signature.parameters.len() {
                    return Err(error(
                        expr.span,
                        format!(
                            "function '{}' expects {} arguments, found {}",
                            name.text,
                            signature.parameters.len(),
                            arguments.len()
                        ),
                    ));
                }
                let result = signature.result;
                for (arg, ty) in arguments.iter().zip(signature.parameters.clone()) {
                    self.expected(arg, ty, "incompatible argument type")?;
                }
                self.info.uses.push(ResolvedUse {
                    span: name.span,
                    target: Resolution::Function(id),
                });
                result
            }
            _ => unreachable!("dispatched expression"),
        })
    }
    fn unary_expression(&mut self, expr: &Expr, context: Option<Type>) -> Result<Type, Diagnostic> {
        Ok(match &expr.kind {
            ExprKind::Unary {
                op: UnaryOp::Not,
                operand,
            } => {
                self.expected(operand, Type::Bool, "Boolean negation requires bool")?;
                Type::Bool
            }
            ExprKind::Unary {
                op: UnaryOp::Complement,
                operand,
            } => {
                let ty = self
                    .established(operand)?
                    .or(context.filter(|t| t.is_integer()))
                    .unwrap_or(Type::I32);
                if !ty.is_integer() {
                    return Err(error(expr.span, "bitwise complement requires an integer"));
                }
                self.expected(operand, ty, "incompatible complement operand")?;
                ty
            }
            ExprKind::Unary {
                op: UnaryOp::Negate,
                operand,
            } => {
                let ty = self
                    .established(operand)?
                    .or(context.filter(|t| t.is_integer()))
                    .unwrap_or(Type::I32);
                if !ty.signed() {
                    return Err(error(
                        expr.span,
                        format!("arithmetic negation requires a signed integer, found {ty}"),
                    ));
                }
                // Only a directly signed literal receives the minimum-value exception.
                if let ExprKind::Integer(digits) = &operand.kind {
                    literal(digits, true, ty, expr.span)?;
                    self.record(operand, ty);
                } else {
                    self.expected(operand, ty, "incompatible negation operand")?;
                }
                ty
            }
            _ => unreachable!("dispatched expression"),
        })
    }
    fn logical_expression(&mut self, left: &Expr, right: &Expr) -> Result<Type, Diagnostic> {
        // Both branches remain statically checked; runtime lowering retains laziness.
        self.expected(left, Type::Bool, "Boolean operator requires bool")?;
        self.expected(right, Type::Bool, "Boolean operator requires bool")?;
        Ok(Type::Bool)
    }
    fn shift_expression(&mut self, expr: &Expr, context: Option<Type>) -> Result<Type, Diagnostic> {
        let ExprKind::Binary { left, right, .. } = &expr.kind else {
            unreachable!()
        };
        let left_context = self
            .established(left)?
            .or(context.filter(|t| t.is_integer()));
        let ty = self.expression(left, left_context)?;
        if !ty.is_integer() {
            return Err(error(left.span, "shift left operand must be an integer"));
        }
        if !self.expression(right, None)?.is_integer() {
            return Err(error(right.span, "shift count must be an integer"));
        }
        Ok(ty)
    }
    fn binary_expression(
        &mut self,
        expr: &Expr,
        context: Option<Type>,
    ) -> Result<Type, Diagnostic> {
        Ok(match &expr.kind {
            ExprKind::Binary { op, left, right } => {
                let operand_ty = primitive_operand_type(
                    *op,
                    self.established(left)?,
                    self.established(right)?,
                    context,
                    expr.span,
                )?;
                if matches!(operand_ty, Type::Enum(_)) {
                    if self.types().has_payload(operand_ty) {
                        return Err(error(expr.span, "payload enum equality is unsupported"));
                    }
                    self.info.inspections.insert(ungroup(left).span);
                    self.info.inspections.insert(ungroup(right).span);
                }
                let a = self.expression(left, Some(operand_ty))?;
                let b = self.expression(right, Some(operand_ty))?;
                self.adapt(left.span, a, operand_ty, "incompatible left operand")?;
                self.adapt(right.span, b, operand_ty, "incompatible right operand")?;
                if integer_operation(*op) {
                    operand_ty
                } else {
                    Type::Bool
                }
            }
            _ => unreachable!("dispatched expression"),
        })
    }
    fn primitive_expression(
        &mut self,
        expr: &Expr,
        context: Option<Type>,
    ) -> Result<Type, Diagnostic> {
        Ok(match &expr.kind {
            ExprKind::Variant {
                nominal,
                variant,
                payload,
            } => {
                let v = crate::enums::resolve(nominal, variant, self.types())?;
                let declaration = v.declaration(self.types()).unwrap().clone();
                let arguments = crate::enums::arguments(&declaration, payload, expr.span)?;
                let order = arguments.iter().map(|(i, _)| *i).collect();
                for (i, value) in arguments {
                    let expected = declaration.fields[i].1;
                    let actual = self.expression(value, Some(expected))?;
                    self.adapt(
                        value.span,
                        actual,
                        expected,
                        "incompatible enum payload initializer",
                    )?;
                }
                self.info.variants.insert(expr.span, (v, order));
                Type::Enum(v.nominal)
            }
            ExprKind::Unit => Type::Unit,
            ExprKind::Integer(digits) => {
                let ty = context.filter(|t| t.is_integer()).unwrap_or(Type::I32);
                literal(digits, false, ty, expr.span)?;
                ty
            }
            ExprKind::Boolean(_) => Type::Bool,
            ExprKind::Name(name) => {
                let id = self.local(name)?;
                self.info.uses.push(ResolvedUse {
                    span: name.span,
                    target: Resolution::Local(id),
                });
                let ty = self.info.locals[id].ty;
                if !self.capabilities.get(ty).copy && !self.info.inspections.contains(&expr.span) {
                    return Err(error(
                        name.span,
                        if matches!(ty, Type::Array(_)) {
                            "non-Copy array element capability requires explicit move"
                        } else {
                            "non-Copy owner requires explicit move"
                        },
                    ));
                }
                ty
            }
            ExprKind::Group(inner) => self.expression(inner, context)?,
            _ => unreachable!("dispatched expression"),
        })
    }
    fn repetition_expression(
        &mut self,
        expr: &Expr,
        context: Option<Type>,
    ) -> Result<Type, Diagnostic> {
        Ok(match &expr.kind {
            ExprKind::Repeat { value, count } => {
                let Some(Type::Array(id)) = context else {
                    return Err(error(
                        expr.span,
                        "array literal requires an expected array type",
                    ));
                };
                let array = self.arrays[id];
                let count = self.constants[&count.span];
                if count != array.length {
                    return Err(error(
                        expr.span,
                        "array repetition count does not match declared length",
                    ));
                }
                if !self.capabilities.get(array.element).copy {
                    return Err(error(
                        value.span,
                        "array repetition requires a Copy element type at every length",
                    ));
                }
                self.expected(value, array.element, "incompatible repetition initializer")?;
                let units = self.shapes[self.structs.len() + id].subobjects;
                crate::constant_values::charge(
                    self.materialization_work,
                    units,
                    crate::constant_values::MAX_MATERIALIZATION_UNITS,
                    expr.span,
                    "cumulative constant materialization/repetition",
                )?;
                self.info.repetitions.insert(expr.span, count);
                Type::Array(id)
            }
            _ => unreachable!("dispatched expression"),
        })
    }
    fn array_expression(&mut self, expr: &Expr, context: Option<Type>) -> Result<Type, Diagnostic> {
        Ok(match &expr.kind {
            ExprKind::Array(elements) => {
                let Some(Type::Array(id)) = context else {
                    return Err(error(
                        expr.span,
                        "array literal requires an expected array type",
                    ));
                };
                let array = self.arrays[id];
                if elements.len() != array.length {
                    return Err(error(
                        expr.span,
                        "array initializer count does not match declared length",
                    ));
                }
                for element in elements {
                    self.expected(element, array.element, "incompatible array initializer")?;
                }
                Type::Array(id)
            }
            _ => unreachable!("dispatched expression"),
        })
    }
    fn construct_expression(&mut self, expr: &Expr) -> Result<Type, Diagnostic> {
        Ok(match &expr.kind {
            ExprKind::Construct { name, fields } => {
                let Type::Struct(s) = type_name(name, self.types())? else {
                    return Err(error(name.span, "construction requires a struct type"));
                };
                let mut seen = std::collections::HashSet::new();
                let mut plan = ConstructionPlan {
                    nominal: s,
                    fields: Vec::new(),
                };
                for (written, (field, value)) in fields.iter().enumerate() {
                    let index = self.structs[s]
                        .fields
                        .iter()
                        .position(|(n, _)| n == &field.text)
                        .ok_or_else(|| error(field.span, "unknown initializer field"))?;
                    if !seen.insert(index) {
                        return Err(error(field.span, "duplicate initializer field"));
                    }
                    self.expected(
                        value,
                        self.structs[s].fields[index].1,
                        "incompatible field initializer",
                    )?;
                    plan.fields
                        .push((index, FieldInitializer::Explicit(written)));
                    self.info.uses.push(ResolvedUse {
                        span: field.span,
                        target: Resolution::Field(s, Box::new(ProjectionPath::single(index))),
                    });
                }
                for index in 0..self.structs[s].fields.len() {
                    if seen.contains(&index) {
                        continue;
                    }
                    let value = *self.defaults.get(&(s, index)).ok_or_else(|| {
                        error(
                            expr.span,
                            format!(
                                "missing initializer field '{}'",
                                self.structs[s].fields[index].0
                            ),
                        )
                    })?;
                    crate::constant_values::charge(
                        self.materialization_work,
                        self.arena.expanded(value),
                        crate::constant_values::MAX_MATERIALIZATION_UNITS,
                        expr.span,
                        "cumulative constant materialization/repetition",
                    )?;
                    plan.fields.push((index, FieldInitializer::Default(value)));
                }
                self.info.constructions.insert(expr.span, plan);
                Type::Struct(s)
            }
            _ => unreachable!("dispatched expression"),
        })
    }
    fn place_expression(&mut self, expr: &Expr) -> Result<Type, Diagnostic> {
        Ok(match &expr.kind {
            ExprKind::Borrow { mutable, operand } => {
                if self.has_runtime_index(operand)? {
                    return Err(error(
                        operand.span,
                        "runtime-indexed persistent borrowing is unsupported",
                    ));
                }
                if let Some(ty) = self.static_borrow(operand, *mutable)? {
                    return Ok(ty);
                }
                let base = if let ExprKind::Field { owner, field } = &ungroup(operand).kind {
                    let (local, index, ty) = self.field(owner, field)?;
                    self.field_permission(local, *mutable, operand.span)?;
                    self.info.uses.push(ResolvedUse {
                        span: owner.span,
                        target: Resolution::Local(local),
                    });
                    self.info.uses.push(ResolvedUse {
                        span: field.span,
                        target: Resolution::Field(local, Box::new(index)),
                    });
                    ty
                } else if let ExprKind::Deref(parent) = &ungroup(operand).kind {
                    self.reference_place(parent, *mutable)?.1
                } else {
                    let name = place_name(operand).ok_or_else(|| error(operand.span, "borrow requires a whole owner or supported field; temporary borrowing is unsupported"))?;
                    let id = self.local(name)?;
                    self.owned_place(id, operand.span)?;
                    let local = &self.info.locals[id];
                    if local.ty.referent().is_some() {
                        return Err(error(
                            operand.span,
                            "cannot borrow reference descriptor storage",
                        ));
                    }
                    if *mutable && !local.mutable {
                        return Err(error(
                            operand.span,
                            "exclusive borrow requires a mutable owner",
                        ));
                    }
                    self.info.uses.push(ResolvedUse {
                        span: operand.span,
                        target: Resolution::Local(id),
                    });
                    local.ty
                };
                base.reference(*mutable)
                    .ok_or_else(|| error(expr.span, "unsupported referent"))?
            }
            ExprKind::Deref(reference) => {
                let ty = self.reference_place(reference, false)?.1;
                if !self.capabilities.get(ty).copy && !self.info.inspections.contains(&expr.span) {
                    return Err(error(
                        expr.span,
                        if matches!(ty, Type::Array(_)) {
                            "cannot copy a non-Copy array through a reference"
                        } else {
                            "cannot extract a non-Copy owner through a reference"
                        },
                    ));
                }
                ty
            }
            ExprKind::Move(operand) => {
                let name = place_name(operand).ok_or_else(|| {
                    error(
                        operand.span,
                        "move requires a whole local or parameter place",
                    )
                })?;
                let local = self.local(name)?;
                self.owned_place(local, operand.span)?;
                self.info.uses.push(ResolvedUse {
                    span: operand.span,
                    target: Resolution::Local(local),
                });
                self.info.locals[local].ty
            }
            ExprKind::Field { owner, field } => {
                if let Some(local) = self.length(owner, field)? {
                    self.info.uses.push(ResolvedUse {
                        span: expr.span,
                        target: Resolution::Length(local),
                    });
                    return Ok(self.record(expr, Type::U64));
                }
                let (local, index, ty) = self.field(owner, field)?;
                if !self.capabilities.get(ty).copy && !self.info.inspections.contains(&expr.span) {
                    return Err(error(
                        expr.span,
                        "non-Copy aggregate field extraction is unsupported",
                    ));
                }
                if self.receiver
                    && local == 0
                    && (ty.is_aggregate()
                        || (matches!(ty, Type::Enum(_))
                            && !self.info.inspections.contains(&expr.span)))
                {
                    return Err(error(
                        expr.span,
                        "restricted receiver permits only primitive field inspection",
                    ));
                }
                self.info.uses.push(ResolvedUse {
                    span: owner.span,
                    target: Resolution::Local(local),
                });
                self.info.uses.push(ResolvedUse {
                    span: field.span,
                    target: Resolution::Field(local, Box::new(index)),
                });
                ty
            }

            _ => unreachable!("dispatched expression"),
        })
    }
}

pub(crate) fn shift_operation(op: BinaryOp) -> bool {
    matches!(op, BinaryOp::ShiftLeft | BinaryOp::ShiftRight)
}

/// Binary operators whose result retains the resolved integer operand type.
pub(crate) fn integer_operation(op: BinaryOp) -> bool {
    matches!(
        op,
        BinaryOp::ShiftLeft
            | BinaryOp::ShiftRight
            | BinaryOp::BitAnd
            | BinaryOp::BitOr
            | BinaryOp::BitXor
            | BinaryOp::Add
            | BinaryOp::Subtract
            | BinaryOp::Multiply
            | BinaryOp::Divide
            | BinaryOp::Remainder
    )
}
pub(crate) fn merge(
    a: Option<Type>,
    b: Option<Type>,
    span: Span,
) -> Result<Option<Type>, Diagnostic> {
    match (a, b) {
        (Some(a), Some(b)) if a == b => Ok(Some(a)),
        (Some(a), Some(b)) if a.widens_to(b) => Ok(Some(b)),
        (Some(a), Some(b)) if b.widens_to(a) => Ok(Some(a)),
        (Some(a), Some(b)) => Err(error(
            span,
            format!("incompatible operand types {a} and {b}; no unambiguous lossless widening"),
        )),
        (a, b) => Ok(a.or(b)),
    }
}

pub(crate) fn literal(
    digits: &str,
    negative: bool,
    ty: Type,
    span: Span,
) -> Result<(), Diagnostic> {
    let integer = ty
        .integer()
        .filter(|i| !negative || i.signed())
        .ok_or_else(|| error(span, format!("integer literal is not valid for {ty}")))?;
    let max = if negative {
        -integer.min()
    } else {
        integer.max()
    } as u64;
    let magnitude =
        crate::integer::literal_magnitude(digits).map_err(|m| error(span, m.message()))?;
    if magnitude > max {
        Err(error(
            span,
            format!("integer literal is out of range for {ty}"),
        ))
    } else {
        Ok(())
    }
}

pub(crate) fn place_name(expr: &Expr) -> Option<&Name> {
    match &expr.kind {
        ExprKind::Name(n) => Some(n),
        ExprKind::Group(e) => place_name(e),
        _ => None,
    }
}

pub(crate) fn ungroup(mut expr: &Expr) -> &Expr {
    while let ExprKind::Group(inner) = &expr.kind {
        expr = inner;
    }
    expr
}

/// Shared operator policy for runtime and required primitive expressions.
pub(crate) fn primitive_operand_type(
    op: BinaryOp,
    left: Option<Type>,
    right: Option<Type>,
    context: Option<Type>,
    span: Span,
) -> Result<Type, Diagnostic> {
    let ty = established_operands(op, left, right, span)?
        .or(if integer_operation(op) {
            context.filter(|t| t.is_integer())
        } else {
            None
        })
        .unwrap_or(Type::I32);
    if !ty.is_integer()
        && !(matches!(op, BinaryOp::Equal | BinaryOp::NotEqual)
            && matches!(ty, Type::Bool | Type::Enum(_)))
    {
        return Err(error(
            span,
            "operator requires integer operands (equality also accepts bool or the exact same enum type)",
        ));
    }
    Ok(ty)
}

/// Bitwise operators accept identical established types; literals remain contextual.
pub(crate) fn established_operands(
    op: BinaryOp,
    a: Option<Type>,
    b: Option<Type>,
    span: Span,
) -> Result<Option<Type>, Diagnostic> {
    if matches!(op, BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::BitXor) {
        if let (Some(a), Some(b)) = (a, b)
            && a != b
        {
            return Err(error(
                span,
                "bitwise operands require identical established integer types",
            ));
        }
        Ok(a.or(b))
    } else {
        merge(a, b, span)
    }
}

pub(crate) fn conversion_type(name: &Name, types: Types<'_>) -> Result<Type, Diagnostic> {
    let ty = type_name(name, types)?;
    if !ty.is_integer() {
        return Err(error(
            name.span,
            "conversion destination must be an integer type",
        ));
    }
    Ok(ty)
}
