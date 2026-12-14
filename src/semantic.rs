use crate::aggregate::{ProjectionPath, ProjectionStep, Types};
use crate::{
    ast::*,
    diagnostics::{Diagnostic, Phase},
    source::Span,
};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Type {
    Reference { mutable: bool, to: Referent },
    I32,
    I64,
    U32,
    U64,
    Bool,
    Unit,
    Struct(usize),
    Array(usize),
}
/// A reference cannot itself be a referent in this milestone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Referent {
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
    pub fn is_integer(self) -> bool {
        matches!(self, Self::I32 | Self::I64 | Self::U32 | Self::U64)
    }
    fn signed(self) -> bool {
        matches!(self, Self::I32 | Self::I64)
    }
    /// Universally lossless conversions for the supported fixed-width integers.
    pub fn widens_to(self, target: Self) -> bool {
        matches!(
            (self, target),
            (Self::I32, Self::I64) | (Self::U32, Self::U64) | (Self::U32, Self::I64)
        )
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
        f.write_str(match self {
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::U32 => "u32",
            Self::U64 => "u64",
            Self::Bool => "bool",
            Self::Unit => "unit",
            Self::Struct(_) | Self::Array(_) => unreachable!(),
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
    pub origin_parameter: usize,
    pub field: ProjectionPath,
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
            (ProjectionStep::Index(_), _) => return Err("index projection requires an array"),
        };
    }
    Ok(ty)
}
fn resolve_projection(
    ty: Type,
    field: &Projection,
    types: Types<'_>,
) -> Result<(ProjectionStep, Type), Diagnostic> {
    let step = match field {
        Projection::Index(n) => ProjectionStep::Index(
            n.text
                .parse()
                .map_err(|_| error(n.span, "unrepresentable array index"))?,
        ),
        Projection::Field(n) => {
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
    let input = parameters
        .get(contract.origin_parameter)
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
#[derive(Debug, Clone, Default)]
pub struct FunctionSemantics {
    pub scopes: Vec<Scope>,
    /// Parameters first, then locals in declaration order. IDs are function-local.
    pub locals: Vec<Local>,
    pub uses: Vec<ResolvedUse>,
    pub expressions: Vec<ExpressionType>,
    pub widenings: Vec<Widening>,
}
#[derive(Debug, Clone)]
pub struct StructType {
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
fn type_name(name: &Name, types: Types<'_>) -> Result<Type, Diagnostic> {
    if let Some(target) = name.text.strip_prefix('&') {
        let mutable = target.starts_with("mut ");
        let text = target.strip_prefix("mut ").unwrap_or(target);
        let ty = type_name(
            &Name {
                text: text.into(),
                span: name.span,
            },
            types,
        )?;
        return ty
            .reference(mutable)
            .ok_or_else(|| error(name.span, "references to references are unsupported"));
    }
    if let Some(inner) = name
        .text
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
    {
        let (element, length) = inner
            .rsplit_once(';')
            .ok_or_else(|| error(name.span, "invalid array type"))?;
        let element = type_name(
            &Name {
                text: element.into(),
                span: name.span,
            },
            types,
        )?;
        let length = length
            .parse::<usize>()
            .map_err(|_| error(name.span, "invalid array length"))?;
        return types
            .arrays
            .iter()
            .position(|a| a.element == element && a.length == length)
            .map(Type::Array)
            .ok_or_else(|| error(name.span, "unresolved array type"));
    }
    Ok(match name.text.as_str() {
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
            .map(Type::Struct)
            .ok_or_else(|| {
                error(
                    name.span,
                    format!("unknown or unsupported type '{}'", name.text),
                )
            })?,
    })
}

fn intern_annotation(
    name: &Name,
    structs: &[StructType],
    arrays: &mut Vec<ArrayType>,
) -> Result<Type, Diagnostic> {
    if name.text.matches('[').count() > crate::aggregate::MAX_DEPTH {
        return Err(error(
            name.span,
            "array dependency depth resource limit exceeded",
        ));
    }
    if let Some(target) = name.text.strip_prefix('&') {
        let mutable = target.starts_with("mut ");
        return intern_annotation(
            &Name {
                text: target.strip_prefix("mut ").unwrap_or(target).into(),
                span: name.span,
            },
            structs,
            arrays,
        )?
        .reference(mutable)
        .ok_or_else(|| error(name.span, "references to references are unsupported"));
    }
    if let Some(inner) = name
        .text
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
    {
        let (element, length) = inner
            .rsplit_once(';')
            .ok_or_else(|| error(name.span, "invalid array type"))?;
        let element = intern_annotation(
            &Name {
                text: element.into(),
                span: name.span,
            },
            structs,
            arrays,
        )?;
        let length = length
            .parse::<usize>()
            .map_err(|_| error(name.span, "unrepresentable array length"))?;
        let array = ArrayType { element, length };
        if let Some(id) = arrays.iter().position(|a| *a == array) {
            return Ok(Type::Array(id));
        }
        if arrays.len() + structs.len() >= crate::aggregate::MAX_SUBOBJECTS {
            return Err(error(
                name.span,
                "aggregate type table resource limit exceeded",
            ));
        }
        arrays.push(array);
        return Ok(Type::Array(arrays.len() - 1));
    }
    type_name(name, Types { structs, arrays })
}

pub fn check(syntax: Program) -> Result<CheckedProgram, Diagnostic> {
    let mut structs = Vec::new();
    let mut arrays = Vec::new();
    for declaration in &syntax.structs {
        if type_name(
            &declaration.name,
            Types {
                structs: &structs,
                arrays: &arrays,
            },
        )
        .is_ok()
        {
            return Err(error(
                declaration.name.span,
                "duplicate or reserved struct name",
            ));
        }
        if declaration.fields.is_empty() {
            return Err(error(
                declaration.name.span,
                "empty structs are unsupported",
            ));
        }
        structs.push(StructType {
            copy: declaration.copy,
            destructor: None,
            name: declaration.name.text.clone(),
            fields: Vec::new(),
        });
    }
    for annotation in &syntax.type_annotations {
        intern_annotation(annotation, &structs, &mut arrays)?;
    }
    for (id, declaration) in syntax.structs.iter().enumerate() {
        let mut fields = Vec::new();
        for field in &declaration.fields {
            if fields.iter().any(|(name, _)| name == &field.name.text) {
                return Err(error(field.name.span, "duplicate field"));
            }
            let ty = type_name(
                &field.ty,
                Types {
                    structs: &structs,
                    arrays: &arrays,
                },
            )?;
            if ty.referent().is_some() {
                return Err(error(field.ty.span, "reference fields are unsupported"));
            }
            fields.push((field.name.text.clone(), ty));
        }
        structs[id].fields = fields;
    }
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
                            type_name(
                                name,
                                Types {
                                    structs: &structs,
                                    arrays: &arrays,
                                },
                            )
                            .ok()
                                == id.checked_sub(structs.len()).map(Type::Array)
                        })
                        .map(|name| name.span)
                })
                .unwrap_or(Span::new(0, 0)),
            msg,
        )
    })?;
    let mut names = HashMap::new();
    let mut signatures = Vec::new();
    for (id, function) in syntax.functions.iter().enumerate() {
        if let Some(target) = &function.destructor {
            let Type::Struct(s) = type_name(
                target,
                Types {
                    structs: &structs,
                    arrays: &arrays,
                },
            )?
            else {
                return Err(error(
                    target.span,
                    "destructor requires a nominal struct type",
                ));
            };
            if structs[s].destructor.replace(id).is_some() {
                return Err(error(target.span, "duplicate destructor declaration"));
            }
        }
        if names
            .insert(function.name.text.clone(), signatures.len())
            .is_some()
        {
            return Err(error(
                function.name.span,
                format!("duplicate function '{}'", function.name.text),
            ));
        }
        let borrowed_return = function
            .return_origin
            .as_ref()
            .map(|origin| {
                function
                    .parameters
                    .iter()
                    .position(|p| p.name.text == origin.text)
                    .map(|origin_parameter| BorrowedReturnContract {
                        origin_parameter,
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
            let input = type_name(
                &function.parameters[contract.origin_parameter].ty,
                Types {
                    structs: &structs,
                    arrays: &arrays,
                },
            )?;
            let mut ty = input.referent().ok_or_else(|| {
                error(
                    function.span,
                    "projected return requires a borrowed nominal struct input",
                )
            })?;
            for field in &function.return_field {
                let (step, next) = resolve_projection(
                    ty,
                    field,
                    Types {
                        structs: &structs,
                        arrays: &arrays,
                    },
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
                .map(|p| {
                    type_name(
                        &p.ty,
                        Types {
                            structs: &structs,
                            arrays: &arrays,
                        },
                    )
                })
                .collect::<Result<_, _>>()?,
            result: type_name(
                &function.result,
                Types {
                    structs: &structs,
                    arrays: &arrays,
                },
            )?,
            borrowed_return,
            declaration: function.name.span,
        };
        validate_return_contract(
            &signature.parameters,
            signature.result,
            borrowed_return,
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
    for (function, signature) in syntax.functions.iter().zip(&signatures) {
        let mut checker = Checker {
            capabilities: &capabilities,
            receiver: function.destructor.is_some(),
            signatures: &signatures,
            structs: &structs,
            arrays: &arrays,
            names: &names,
            locals: vec![HashMap::new()],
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
    capabilities: &'a crate::aggregate::Capabilities,
    receiver: bool,
    structs: &'a [StructType],
    arrays: &'a [ArrayType],
    signatures: &'a [Signature],
    names: &'a HashMap<String, usize>,
    locals: Vec<HashMap<String, usize>>,
    scope: usize,
    loop_depth: usize,
    info: FunctionSemantics,
}
impl Checker<'_> {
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
        self.locals.push(HashMap::new());
        let result = self.statements(&block.statements, result_type);
        self.locals.pop();
        self.scope = parent;
        result
    }
    fn statement(&mut self, statement: &Statement, result_type: Type) -> Result<Flow, Diagnostic> {
        match &statement.kind {
            StatementKind::Block(block) => return self.block(block, result_type),
            StatementKind::While { condition, body } => {
                self.expected(condition, Type::Bool, "while condition requires bool")?;
                self.loop_depth += 1;
                let flow = self.block(body, result_type)?;
                self.loop_depth -= 1;
                return Ok(Flow {
                    normal: true,
                    returns: flow.returns,
                    ..Flow::default()
                });
            }
            StatementKind::Loop(body) => {
                self.loop_depth += 1;
                let flow = self.block(body, result_type)?;
                self.loop_depth -= 1;
                return Ok(Flow {
                    normal: flow.breaks,
                    returns: flow.returns,
                    ..Flow::default()
                });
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
                return Ok(Flow {
                    breaks: is_break,
                    continues: !is_break,
                    ..Flow::default()
                });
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
                return Ok(yes.union(no));
            }
            StatementKind::Binding {
                mutable,
                name,
                ty,
                value,
            } => {
                self.unique(name)?;
                let ty = type_name(ty, self.types())?;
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
                        let (local, index, ty) = self.field(owner, field)?;
                        self.field_permission(local, true, target.span)?;
                        if ty.is_aggregate() {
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
                if ty.is_aggregate() {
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
        }
        Ok(Flow::normal())
    }

    fn unique(&self, name: &Name) -> Result<(), Diagnostic> {
        if self
            .locals
            .last()
            .is_some_and(|scope| scope.contains_key(&name.text))
        {
            Err(error(
                name.span,
                format!("duplicate declaration '{}'", name.text),
            ))
        } else {
            Ok(())
        }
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
        self.unique(name)?;
        self.locals
            .last_mut()
            .expect("function scope exists")
            .insert(name.text.clone(), self.info.locals.len());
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
        self.locals
            .iter()
            .rev()
            .find_map(|scope| scope.get(&name.text))
            .copied()
            .ok_or_else(|| error(name.span, format!("undefined identifier '{}'", name.text)))
    }
    fn function(&self, name: &Name) -> Result<usize, Diagnostic> {
        if self
            .locals
            .iter()
            .any(|scope| scope.contains_key(&name.text))
        {
            return Err(error(
                name.span,
                format!(
                    "'{}' is a local binding, not a callable function",
                    name.text
                ),
            ));
        }
        self.names
            .get(&name.text)
            .copied()
            .ok_or_else(|| error(name.span, format!("undefined function '{}'", name.text)))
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
    /// Established operands constrain unresolved literals before destination context.
    /// This does not evaluate expressions or assign default types prematurely.
    fn established(&self, expr: &Expr) -> Result<Option<Type>, Diagnostic> {
        Ok(match &expr.kind {
            ExprKind::Borrow { .. } | ExprKind::Array(_) => None,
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
                self.field(owner, field)?.2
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
            ExprKind::Name(name) => Some(self.info.locals[self.local(name)?].ty),
            ExprKind::Call { name, .. } => Some(self.signatures[self.function(name)?].result),
            ExprKind::Group(inner) => self.established(inner)?,
            ExprKind::Unary {
                op: UnaryOp::Not, ..
            } => Some(Type::Bool),
            ExprKind::Unary { operand, .. } => self.established(operand)?,
            ExprKind::Binary { op, left, right } => {
                if arithmetic(*op) {
                    merge(self.established(left)?, self.established(right)?, expr.span)?
                } else {
                    Some(Type::Bool)
                }
            }
        })
    }
    fn field(
        &self,
        owner: &Expr,
        field: &Projection,
    ) -> Result<(usize, ProjectionPath, Type), Diagnostic> {
        let (local, path, ty) = if let ExprKind::Field { owner: base, field } = &ungroup(owner).kind
        {
            self.field(base, field)?
        } else {
            let base = match &ungroup(owner).kind {
                ExprKind::Deref(base) => base.as_ref(),
                _ => owner,
            };
            let name = place_name(base).ok_or_else(|| {
                error(
                    owner.span,
                    "field access requires a local or parameter owner",
                )
            })?;
            let local = self.local(name)?;
            let ty = self.info.locals[local].ty;
            if base.span != owner.span && ty.referent().is_none() {
                return Err(error(owner.span, "expected reference type"));
            }
            (local, ProjectionPath::EMPTY, ty.referent().unwrap_or(ty))
        };
        let (step, next) = resolve_projection(ty, field, self.types())?;
        Ok((
            local,
            path.append(ProjectionPath::step(step))
                .map_err(|e| error(field.span, e))?,
            next,
        ))
    }
    fn length(&self, owner: &Expr, field: &Projection) -> Result<Option<usize>, Diagnostic> {
        if !matches!(field, Projection::Field(_)) || field.text != "len" {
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
    fn expression(&mut self, expr: &Expr, context: Option<Type>) -> Result<Type, Diagnostic> {
        let ty = match &expr.kind {
            ExprKind::Borrow { mutable, operand } => {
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
                if !self.capabilities.get(ty).copy {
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
            ExprKind::Construct { name, fields } => {
                let Type::Struct(s) = type_name(name, self.types())? else {
                    return Err(error(name.span, "construction requires a struct type"));
                };
                let mut seen = std::collections::HashSet::new();
                for (field, value) in fields {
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
                    self.info.uses.push(ResolvedUse {
                        span: field.span,
                        target: Resolution::Field(s, Box::new(ProjectionPath::single(index))),
                    });
                }
                if seen.len() != self.structs[s].fields.len() {
                    return Err(error(expr.span, "missing initializer field"));
                }
                Type::Struct(s)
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
                if !self.capabilities.get(ty).copy {
                    return Err(error(
                        expr.span,
                        "non-Copy aggregate field extraction is unsupported",
                    ));
                }
                if self.receiver && local == 0 && ty.is_aggregate() {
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
                if !self.capabilities.get(ty).copy {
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
            ExprKind::Unary {
                op: UnaryOp::Not,
                operand,
            } => {
                self.expected(operand, Type::Bool, "Boolean negation requires bool")?;
                Type::Bool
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
            ExprKind::Binary { op, left, right } => {
                if matches!(op, BinaryOp::ShortCircuitAnd | BinaryOp::ShortCircuitOr) {
                    // Both branches are statically checked, but AST operators retain laziness.
                    self.expected(left, Type::Bool, "Boolean operator requires bool")?;
                    self.expected(right, Type::Bool, "Boolean operator requires bool")?;
                    Type::Bool
                } else {
                    let established =
                        merge(self.established(left)?, self.established(right)?, expr.span)?;
                    let operand_ty = established
                        .or(if arithmetic(*op) {
                            context.filter(|t| t.is_integer())
                        } else {
                            None
                        })
                        .unwrap_or(Type::I32);
                    let equality = matches!(op, BinaryOp::Equal | BinaryOp::NotEqual);
                    if !operand_ty.is_integer() && !(equality && operand_ty == Type::Bool) {
                        return Err(error(
                            expr.span,
                            "operator requires integer operands (equality also accepts bool)",
                        ));
                    }
                    let a = self.expression(left, Some(operand_ty))?;
                    let b = self.expression(right, Some(operand_ty))?;
                    self.adapt(left.span, a, operand_ty, "incompatible left operand")?;
                    self.adapt(right.span, b, operand_ty, "incompatible right operand")?;
                    if arithmetic(*op) {
                        operand_ty
                    } else {
                        Type::Bool
                    }
                }
            }
        };
        Ok(self.record(expr, ty))
    }
}

fn arithmetic(op: BinaryOp) -> bool {
    matches!(
        op,
        BinaryOp::Add
            | BinaryOp::Subtract
            | BinaryOp::Multiply
            | BinaryOp::Divide
            | BinaryOp::Remainder
    )
}
fn merge(a: Option<Type>, b: Option<Type>, span: Span) -> Result<Option<Type>, Diagnostic> {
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

fn literal(digits: &str, negative: bool, ty: Type, span: Span) -> Result<(), Diagnostic> {
    let max = match (ty, negative) {
        (Type::I32, false) => i32::MAX as u64,
        (Type::I32, true) => i32::MAX as u64 + 1,
        (Type::I64, false) => i64::MAX as u64,
        (Type::I64, true) => i64::MAX as u64 + 1,
        (Type::U32, false) => u32::MAX as u64,
        (Type::U64, false) => u64::MAX,
        _ => {
            return Err(error(
                span,
                format!("integer literal is not valid for {ty}"),
            ));
        }
    };
    // Decimal accumulation is checked; arbitrarily long source literals cannot overflow Rust.
    let magnitude = digits.bytes().try_fold(0u64, |n, d| {
        n.checked_mul(10)?.checked_add(u64::from(d - b'0'))
    });
    if magnitude.is_none_or(|n| n > max) {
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
