use crate::source::Span;

#[derive(Debug, Clone)]
pub struct Name {
    pub text: String,
    pub span: Span,
}
#[derive(Debug, Clone)]
pub struct Program {
    pub functions: Vec<Function>,
    pub type_annotations: Vec<Name>,
    pub structs: Vec<Struct>,
}
#[derive(Debug, Clone)]
pub struct Struct {
    pub copy: bool,
    pub name: Name,
    pub fields: Vec<Parameter>,
}
#[derive(Debug, Clone)]
pub struct Function {
    pub destructor: Option<Name>,
    pub name: Name,
    pub parameters: Vec<Parameter>,
    pub result: Name,
    pub return_origin: Option<Name>,
    pub return_field: Vec<Projection>,
    pub body: Vec<Statement>,
    pub span: Span,
}
#[derive(Debug, Clone)]
pub struct Parameter {
    pub name: Name,
    pub ty: Name,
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
        ty: Name,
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Negate,
    Not,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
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
pub enum Projection {
    Field(Name),
    Index(Name),
}
impl std::ops::Deref for Projection {
    type Target = Name;
    fn deref(&self) -> &Name {
        match self {
            Self::Field(n) | Self::Index(n) => n,
        }
    }
}
