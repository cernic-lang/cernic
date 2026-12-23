use crate::source::Span;

#[derive(Debug, Clone)]
pub struct Name {
    pub text: String,
    pub span: Span,
}
#[derive(Debug, Clone)]
pub struct Program {
    pub statics: Vec<StaticDeclaration>,
    pub constants: Vec<ConstantDeclaration>,
    pub assertions: Vec<std::sync::Arc<Expr>>,
    pub functions: Vec<Function>,
    pub type_annotations: Vec<TypeAnnotation>,
    pub index_candidates: Vec<std::sync::Arc<Expr>>,
    pub required_constants: Vec<std::sync::Arc<Expr>>,
    pub structs: Vec<Struct>,
}
#[derive(Debug, Clone)]
pub struct Struct {
    /// None is a product declaration; Some is a closed nominal sum.
    pub variants: Option<Vec<VariantDeclaration>>,
    pub copy: bool,
    pub name: Name,
    pub fields: Vec<FieldDeclaration>,
}
#[derive(Debug, Clone)]
pub struct VariantDeclaration {
    pub name: Name,
    pub kind: crate::enums::PayloadKind,
    pub fields: Vec<FieldDeclaration>,
}
#[derive(Debug, Clone)]
pub enum VariantArguments {
    Fieldless,
    Positional(Vec<Expr>),
    Named(Vec<(Name, Expr)>),
}
#[derive(Debug, Clone)]
pub struct FieldDeclaration {
    pub name: Name,
    pub ty: TypeAnnotation,
    pub default: Option<std::sync::Arc<Expr>>,
}
#[derive(Debug, Clone)]
pub struct Function {
    pub destructor: Option<Name>,
    pub name: Name,
    pub parameters: Vec<Parameter>,
    pub result: TypeAnnotation,
    pub return_origin: Option<Name>,
    pub return_field: Vec<Projection>,
    pub body: Vec<Statement>,
    pub span: Span,
}
#[derive(Debug, Clone)]
pub struct Parameter {
    pub name: Name,
    pub ty: TypeAnnotation,
}
#[derive(Debug, Clone)]
pub struct Statement {
    pub kind: StatementKind,
    pub span: Span,
}
#[derive(Debug, Clone)]
pub struct Block {
    pub statements: Vec<Statement>,
    pub span: Span,
}
#[derive(Debug, Clone)]
pub enum StatementKind {
    Match(Box<Match>),
    Block(Block),
    While {
        condition: Expr,
        body: Block,
    },
    Loop(Block),
    Break,
    Continue,
    If {
        condition: Expr,
        then_block: Block,
        otherwise: Option<Box<Statement>>,
    },
    Binding {
        mutable: bool,
        name: Name,
        ty: TypeAnnotation,
        value: Option<Expr>,
    },
    Assign {
        name: Name,
        value: Expr,
    },
    Write {
        target: Expr,
        value: Expr,
    },
    Call(Expr),
    Drop(Expr),
    Return(Option<Expr>),
}
#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}
#[derive(Debug, Clone)]
pub enum ExprKind {
    Match(Box<Match>),
    Variant {
        nominal: Name,
        variant: Name,
        payload: Box<VariantArguments>,
    },
    Convert {
        destination: Name,
        policy: crate::integer::ConversionPolicy,
        operand: Box<Expr>,
    },
    Unit,
    Repeat {
        value: Box<Expr>,
        count: std::sync::Arc<Expr>,
    },
    Borrow {
        mutable: bool,
        operand: Box<Expr>,
    },
    Deref(Box<Expr>),
    Move(Box<Expr>),
    Construct {
        name: Name,
        fields: Vec<(Name, Expr)>,
    },
    Array(Vec<Expr>),
    Field {
        owner: Box<Expr>,
        field: Projection,
    },
    Integer(String),
    Boolean(bool),
    Name(Name),
    Group(Box<Expr>),
    Call {
        name: Name,
        arguments: Vec<Expr>,
    },
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
}
#[derive(Debug, Clone)]
pub struct Match {
    pub mutable: bool,
    pub scrutinee: Expr,
    pub arms: Vec<MatchArm>,
    pub span: Span,
}
#[derive(Debug, Clone)]
pub struct MatchArm {
    pub guard: Option<Box<Expr>>,
    pub pattern: Pattern,
    pub body: MatchBody,
    pub span: Span,
}
#[derive(Debug, Clone)]
pub enum MatchBody {
    Expression(Expr),
    Block(Block),
}
#[derive(Debug, Clone)]
pub enum Pattern {
    Advanced(Box<crate::patterns::Syntax>),
    Wildcard(Span),
    Variant {
        nominal: Name,
        variant: Name,
        bindings: PatternBindings,
    },
}
#[derive(Debug, Clone)]
pub enum PatternBindings {
    Fieldless,
    Positional(Vec<Name>),
    Named(Vec<(Name, Name)>),
}
impl Pattern {
    pub(crate) fn binding_count(&self) -> usize {
        match self {
            Self::Advanced(p) => p.written_bindings(),
            Self::Variant {
                bindings: PatternBindings::Positional(names),
                ..
            } => names.len(),
            Self::Variant {
                bindings: PatternBindings::Named(names),
                ..
            } => names.len(),
            _ => 0,
        }
    }
    pub(crate) fn names(&self) -> Vec<&Name> {
        match self {
            Self::Advanced(p) => p.names(),
            Self::Variant {
                bindings: PatternBindings::Positional(names),
                ..
            } => names.iter().collect(),
            Self::Variant {
                bindings: PatternBindings::Named(names),
                ..
            } => names.iter().map(|(_, n)| n).collect(),
            _ => vec![],
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Negate,
    Not,
    Complement,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    ShiftLeft,
    ShiftRight,
    BitAnd,
    BitOr,
    BitXor,
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    ShortCircuitAnd,
    ShortCircuitOr,
}

/// Syntactic projections retain kind and source span before typed resolution.
#[derive(Debug, Clone)]
pub struct Projection {
    pub kind: ProjectionKind,
    pub span: Span,
}
#[derive(Debug, Clone)]
pub enum ProjectionKind {
    Field(Name),
    Index(std::sync::Arc<Expr>),
}
#[derive(Debug, Clone)]
pub struct TypeAnnotation {
    pub kind: TypeAnnotationKind,
    pub span: Span,
}
#[derive(Debug, Clone)]
pub enum TypeAnnotationKind {
    Named(Name),
    Reference {
        mutable: bool,
        base: Box<TypeAnnotation>,
    },
    Array {
        element: Box<TypeAnnotation>,
        length: std::sync::Arc<Expr>,
    },
}
impl TypeAnnotation {
    pub fn named(name: Name) -> Self {
        Self {
            span: name.span,
            kind: TypeAnnotationKind::Named(name),
        }
    }
}
impl Expr {
    /// Source-tree children, including required indices, for bounded AST handling.
    pub(crate) fn children(&self) -> Vec<&Expr> {
        match &self.kind {
            ExprKind::Match(m) => std::iter::once(&m.scrutinee)
                .chain(m.arms.iter().flat_map(|a| {
                    a.guard.as_deref().into_iter().chain(match &a.body {
                        MatchBody::Expression(e) => Some(e),
                        MatchBody::Block(_) => None,
                    })
                }))
                .collect(),
            ExprKind::Variant { payload, .. } => match payload.as_ref() {
                VariantArguments::Fieldless => vec![],
                VariantArguments::Positional(values) => values.iter().collect(),
                VariantArguments::Named(values) => values.iter().map(|(_, e)| e).collect(),
            },
            ExprKind::Convert { operand, .. }
            | ExprKind::Borrow { operand, .. }
            | ExprKind::Deref(operand)
            | ExprKind::Move(operand)
            | ExprKind::Group(operand)
            | ExprKind::Unary { operand, .. } => vec![operand],
            ExprKind::Binary { left, right, .. } => vec![left, right],
            ExprKind::Repeat { value, count } => vec![value, count],
            ExprKind::Field { owner, field } => {
                let mut v = vec![owner.as_ref()];
                if let ProjectionKind::Index(e) = &field.kind {
                    v.push(e);
                }
                v
            }
            ExprKind::Call { arguments, .. } | ExprKind::Array(arguments) => {
                arguments.iter().collect()
            }
            ExprKind::Construct { fields, .. } => fields.iter().map(|(_, e)| e).collect(),
            _ => vec![],
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConstantDeclaration {
    pub name: Name,
    pub ty: TypeAnnotation,
    pub value: std::sync::Arc<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct StaticDeclaration {
    pub name: Name,
    pub ty: TypeAnnotation,
    pub value: std::sync::Arc<Expr>,
    pub span: Span,
}
