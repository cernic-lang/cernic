//! Typed primitive and aggregate IR. Places are semantic locations, not physical stack slots.
//! Vector positions are unique function/place/block/scope identities. Value IDs
//! are function-local but each result can only be used in its defining block.
use crate::aggregate::ProjectionPath;
use crate::{
    semantic::{Scope, Type},
    source::Span,
};
use std::fmt::{self, Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FunctionId(pub usize);
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlaceId(pub usize);
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ValueId(pub usize);
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockId(pub usize);

#[derive(Debug, Clone)]
pub struct Program {
    pub statics: Vec<crate::static_data::StaticData>,
    pub arrays: Vec<crate::semantic::ArrayType>,
    pub functions: Vec<Function>,
    pub structs: Vec<crate::semantic::StructType>,
}
impl Program {
    pub(crate) fn types(&self) -> crate::aggregate::Types<'_> {
        crate::aggregate::Types {
            structs: &self.structs,
            arrays: &self.arrays,
        }
    }
}
#[derive(Debug, Clone)]
pub struct Function {
    pub accesses: Vec<crate::indexed::AccessPlan>,
    pub name: String,
    pub parameters: Vec<Type>,
    pub result: Type,
    pub borrowed_return: Option<crate::semantic::BorrowedReturnContract>,
    pub places: Vec<Place>,
    pub scopes: Vec<Scope>,
    pub blocks: Vec<BasicBlock>,
    pub entry: BlockId,
    pub span: Span,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaceKind {
    Receiver,
    Parameter(usize),
    Local,
    Internal,
}
#[derive(Debug, Clone)]
pub struct Place {
    pub name: Option<String>,
    pub ty: Type,
    pub mutable: bool,
    pub kind: PlaceKind,
    pub scope: usize,
    pub span: Span,
}
#[derive(Debug, Clone, Default)]
pub struct BasicBlock {
    pub instructions: Vec<Instruction>,
    // A separate, singular terminator makes multiple terminators and
    // instructions after a terminator unrepresentable in completed IR.
    pub terminator: Option<Terminator>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Value {
    pub id: ValueId,
    pub ty: Type,
}
#[derive(Debug, Clone)]
pub struct Instruction {
    pub result: Option<Value>,
    pub kind: InstructionKind,
    pub scope: usize,
    pub span: Span,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Constant {
    Enum(crate::enums::VariantId),
    Integer(i128),
    Boolean(bool),
    Unit,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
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
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}
#[derive(Debug, Clone)]
pub enum InstructionKind {
    MatchCapture(Box<crate::advanced_ir::Capture>),
    MatchProbe {
        capture: BlockId,
        candidate: usize,
    },
    MatchGuard {
        capture: BlockId,
        candidate: usize,
        condition: ValueId,
    },
    MatchBind {
        capture: BlockId,
        candidate: usize,
        tentative: bool,
        bindings: Vec<crate::advanced_ir::Binding>,
    },
    MatchFail(BlockId),

    EnumSelect {
        source: Box<crate::enums::ObservationSource>,
        consuming: bool,
    },
    EnumBind {
        selection: ValueId,
        variant: Option<usize>,
        bindings: Vec<Option<PlaceId>>,
    },
    EnumConstruct {
        variant: crate::enums::VariantId,
        fields: Vec<ValueId>,
    },
    /// Captures one variant without constructing a second semantic enum owner.
    EnumObserve(Box<crate::enums::ObservationSource>),
    BeginIndexed(crate::indexed::AccessId),
    CheckIndex {
        access: crate::indexed::AccessId,
        step: usize,
        value: ValueId,
    },
    ReadIndexed(crate::indexed::AccessId),
    ProtectIndexed(crate::indexed::AccessId),
    WriteIndexed {
        access: crate::indexed::AccessId,
        value: ValueId,
    },
    StaticRef {
        storage: crate::static_data::StaticId,
        field: ProjectionPath,
    },
    /// Type-derived length. Checks descriptor state, but never uses its capability.
    Length(PlaceId),
    Array {
        array: usize,
        elements: Vec<ValueId>,
    },
    Borrow {
        field: ProjectionPath,
        place: PlaceId,
        mutable: bool,
    },
    Reborrow {
        field: ProjectionPath,
        parent: PlaceId,
        mutable: bool,
    },
    ReadRef {
        reference: PlaceId,
        field: ProjectionPath,
    },
    ProtectRef(PlaceId),
    ProtectField {
        place: PlaceId,
        field: ProjectionPath,
    },
    ProtectRefField {
        reference: PlaceId,
        field: ProjectionPath,
    },
    WriteField {
        owner: PlaceId,
        field: ProjectionPath,
        value: ValueId,
    },
    WriteRef {
        reference: PlaceId,
        field: ProjectionPath,
        value: ValueId,
    },
    /// Full-expression boundary: no pending owned intermediates may remain.
    EndExpression,
    /// Initialize a restricted lifecycle receiver directly from the native input.
    Receiver(PlaceId),
    /// End a whole value lifetime; no storage release or receiver ownership transfer.
    Destroy(PlaceId),
    /// Automatic destruction at the immediately following lexical exit/return.
    Cleanup(PlaceId),
    /// Test this place's own cleanup flag, destroy only when occupied, clear it.
    CleanupIf(PlaceId),
    /// Install into a vacant place (including after move/destruction).
    Initialize {
        place: PlaceId,
        value: ValueId,
    },
    /// Atomic exclusive replacement: value is already complete; destroy the old
    /// owner (conditionally if requested), install value, discharge protection.
    Replace {
        place: PlaceId,
        value: ValueId,
        conditional: bool,
    },
    #[cfg(test)]
    Trace(ValueId),
    /// Incoming ABI-independent argument value, available only at entry.
    Parameter(usize),
    /// Begin a fresh lexical scope instance; reset its places and descendants.
    /// Reset associated conditional cleanup state as well as static facts.
    EnterScope(usize),
    ExitScope(usize),
    Declare(PlaceId),
    Construct {
        nominal: usize,
        fields: Vec<ValueId>,
    },
    Field {
        owner: PlaceId,
        field: ProjectionPath,
    },
    Move(PlaceId),
    /// Protect a user-local assignment destination until its installation.
    /// Establishment must be fresh on every path; installation requires definite
    /// protection and discharges it. Parameters/internal places cannot be protected.
    Protect(PlaceId),
    Const(Constant),
    Load(PlaceId),
    /// Pre-cleanup value installation, also retained for trivial types. Validated
    /// IR requires Initialize/Replace for recursively destructible owners.
    Store {
        place: PlaceId,
        value: ValueId,
    },
    Widen(ValueId),
    Convert {
        value: ValueId,
        destination: Type,
        policy: crate::integer::ConversionPolicy,
    },
    Unary {
        op: UnaryOp,
        value: ValueId,
    },
    Binary {
        op: BinaryOp,
        left: ValueId,
        right: ValueId,
    },
    Call {
        function: FunctionId,
        arguments: Vec<ValueId>,
    },
}
#[derive(Debug, Clone)]
pub struct Terminator {
    pub kind: TerminatorKind,
    pub scope: usize,
    pub span: Span,
}
#[derive(Debug, Clone)]
pub enum TerminatorKind {
    EnumSwitch {
        selection: ValueId,
        targets: Vec<BlockId>,
    },
    Return(Option<ValueId>),
    Jump(BlockId),
    Branch {
        condition: ValueId,
        then_block: BlockId,
        else_block: BlockId,
    },
}
impl TerminatorKind {
    pub fn successors(&self) -> Vec<BlockId> {
        match self {
            Self::EnumSwitch { targets, .. } => targets.clone(),
            Self::Return(_) => vec![],
            Self::Jump(target) => vec![*target],
            Self::Branch {
                then_block,
                else_block,
                ..
            } => vec![*then_block, *else_block],
        }
    }
}

/// Only validated programs are returned by lowering to consumers.
#[derive(Debug, Clone)]
pub struct ValidatedProgram(Program);
impl ValidatedProgram {
    pub fn new(program: Program) -> Result<Self, crate::ir_validation::ValidationError> {
        crate::ir_validation::validate(&program)?;
        Ok(Self(program))
    }
    pub fn program(&self) -> &Program {
        &self.0
    }
}
impl fmt::Display for ValidatedProgram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
impl fmt::Display for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for s in &self.statics {
            writeln!(
                f,
                "static #{} {}: {} = {:?}",
                s.id.0, s.name, s.ty, s.initializer
            )?;
        }
        for (id, structure) in self.structs.iter().enumerate() {
            writeln!(
                f,
                "{}{} #{id} {} {{",
                if structure.copy { "copy " } else { "" },
                if structure.variants.is_some() {
                    "enum"
                } else {
                    "struct"
                },
                structure.name
            )?;
            if let Some(variants) = &structure.variants {
                for (variant, name) in variants.iter().enumerate() {
                    writeln!(f, "    variant #{variant} {name}")?;
                }
            }
            if let Some(destructor) = structure.destructor {
                writeln!(f, "    destructor fn #{destructor}")?;
            }
            for (field, (name, ty)) in structure.fields.iter().enumerate() {
                writeln!(f, "    field #{field} {name}: {ty}")?;
            }
            writeln!(f, "}}")?;
        }
        for (id, a) in self.arrays.iter().enumerate() {
            writeln!(f, "array#{id} = [{}; {}]", a.element, a.length)?;
        }
        for (fid, function) in self.functions.iter().enumerate() {
            write!(f, "fn #{} {}(", fid, function.name)?;
            for (i, ty) in function.parameters.iter().enumerate() {
                if i > 0 {
                    write!(f, ", ")?;
                }
                write!(f, "arg{i}: {ty}")?;
            }
            write!(f, ") -> {}", function.result)?;
            if let Some(contract) = function.borrowed_return {
                match contract.origin {
                    crate::semantic::ReturnOrigin::Parameter(p) => write!(f, " from arg{p}")?,
                    crate::semantic::ReturnOrigin::Static(s) => write!(f, " from static#{}", s.0)?,
                }
                if !contract.field.is_empty() {
                    write!(f, "{}", contract.field)?;
                }
            }
            writeln!(f, " {{ // entry bb{}", function.entry.0)?;
            for (id, scope) in function.scopes.iter().enumerate() {
                writeln!(
                    f,
                    "    scope {id}: parent {:?}, {}..{}",
                    scope.parent, scope.span.start, scope.span.end
                )?;
            }
            for (id, place) in function.places.iter().enumerate() {
                writeln!(
                    f,
                    "    place @{id}: {} {:?} {:?} mutable={} scope={}",
                    place.ty, place.kind, place.name, place.mutable, place.scope
                )?;
            }
            for (bid, block) in function.blocks.iter().enumerate() {
                writeln!(f, "  bb{bid}:")?;
                for instruction in &block.instructions {
                    write!(f, "    ")?;
                    if let Some(value) = instruction.result {
                        write!(f, "%{}: {} = ", value.id.0, value.ty)?;
                    }
                    let text = match &instruction.kind {
                        InstructionKind::MatchCapture(c) => format!("match.capture {c:?}"),
                        InstructionKind::MatchProbe { capture, candidate } => {
                            format!("match.probe {} {candidate}", capture.0)
                        }
                        InstructionKind::MatchGuard {
                            capture,
                            candidate,
                            condition,
                        } => format!("match.guard {} {candidate} {}", capture.0, condition.0),
                        InstructionKind::MatchBind {
                            capture,
                            candidate,
                            tentative,
                            bindings,
                        } => format!(
                            "match.bind {} {candidate} tentative={tentative} {bindings:?}",
                            capture.0
                        ),
                        InstructionKind::MatchFail(c) => format!("match.exhausted {}", c.0),
                        InstructionKind::EnumSelect { source, consuming } => {
                            format!("enum_select {source:?} consuming={consuming}")
                        }
                        InstructionKind::EnumBind {
                            selection,
                            variant,
                            bindings,
                        } => format!("enum_bind {selection:?} {variant:?} {bindings:?}"),
                        InstructionKind::EnumConstruct { variant, fields } => {
                            format!("enum_construct {variant:?} {fields:?}")
                        }
                        InstructionKind::EnumObserve(source) => format!("enum_observe {source:?}"),
                        InstructionKind::BeginIndexed(id) => {
                            format!("begin_indexed #{} {:?}", id.0, function.accesses[id.0])
                        }
                        InstructionKind::CheckIndex {
                            access,
                            step,
                            value,
                        } => format!("check_index #{} step {step} %{}", access.0, value.0),
                        InstructionKind::ReadIndexed(id) => format!("read_indexed #{}", id.0),
                        InstructionKind::ProtectIndexed(id) => format!("protect_indexed #{}", id.0),
                        InstructionKind::WriteIndexed { access, value } => {
                            format!("write_indexed #{} %{}", access.0, value.0)
                        }
                        InstructionKind::Length(p) => format!("type_length @{}", p.0),
                        InstructionKind::Array { array, elements } => {
                            format!("array#{array} {elements:?}")
                        }
                        InstructionKind::Borrow {
                            field,
                            place,
                            mutable,
                        } => {
                            format!(
                                "borrow{} @{} field={field:?}",
                                if *mutable { "_mut" } else { "" },
                                place.0
                            )
                        }
                        InstructionKind::StaticRef { storage, field } => {
                            format!("static_ref #{}{}", storage.0, field)
                        }
                        InstructionKind::Reborrow {
                            field,
                            parent,
                            mutable,
                        } => format!(
                            "reborrow{} @{} field={field:?}",
                            if *mutable { "_mut" } else { "" },
                            parent.0
                        ),
                        InstructionKind::ReadRef { reference, field } => {
                            format!("read_ref @{} {field:?}", reference.0)
                        }
                        InstructionKind::WriteRef {
                            reference,
                            field,
                            value,
                        } => format!("write_ref @{} {field:?}, %{}", reference.0, value.0),
                        InstructionKind::ProtectField { place, field } => {
                            format!("protect_field @{}{}", place.0, field)
                        }
                        InstructionKind::ProtectRefField { reference, field } => {
                            format!("protect_ref_field @{}{}", reference.0, field)
                        }
                        InstructionKind::WriteField {
                            owner,
                            field,
                            value,
                        } => format!("write_field @{}{}, %{}", owner.0, field, value.0),
                        InstructionKind::ProtectRef(p) => format!("protect_ref @{}", p.0),
                        InstructionKind::EndExpression => "end_expression".into(),
                        InstructionKind::Receiver(p) => format!("receiver @{}", p.0),
                        InstructionKind::Destroy(p) => format!("destroy @{}", p.0),
                        InstructionKind::Cleanup(p) => format!("cleanup @{}", p.0),
                        InstructionKind::CleanupIf(p) => {
                            format!("cleanup_if flag(@{}) @{}", p.0, p.0)
                        }
                        InstructionKind::Replace {
                            place,
                            value,
                            conditional,
                        } => format!(
                            "replace{} @{}, %{}",
                            if *conditional { "_if_occupied" } else { "" },
                            place.0,
                            value.0
                        ),
                        InstructionKind::Initialize { place, value } => {
                            format!("initialize @{}, %{}", place.0, value.0)
                        }
                        #[cfg(test)]
                        InstructionKind::Trace(v) => format!("test_trace %{}", v.0),
                        InstructionKind::Construct { nominal, fields } => {
                            format!("construct struct#{nominal} {fields:?}")
                        }
                        InstructionKind::Field { owner, field } => {
                            format!("field @{}.{}", owner.0, field)
                        }
                        InstructionKind::Protect(p) => format!("protect @{}", p.0),
                        InstructionKind::Move(p) => format!("move @{}", p.0),
                        InstructionKind::Declare(p) => format!("declare @{}", p.0),
                        InstructionKind::ExitScope(scope) => format!("exit_scope {scope}"),
                        InstructionKind::EnterScope(scope) => format!("enter_scope {scope}"),
                        InstructionKind::Parameter(i) => format!("param {i}"),
                        InstructionKind::Const(c) => match c {
                            Constant::Enum(v) => format!("enum #{}::{}", v.nominal, v.index),
                            Constant::Integer(n) => format!("const {n}"),
                            Constant::Boolean(b) => format!("const {b}"),
                            Constant::Unit => "const unit".into(),
                        },
                        InstructionKind::Load(p) => format!("load @{}", p.0),
                        InstructionKind::Store { place, value } => {
                            format!("store @{}, %{}", place.0, value.0)
                        }
                        InstructionKind::Convert {
                            value,
                            destination,
                            policy,
                        } => format!("{destination}.{policy} %{}", value.0),
                        InstructionKind::Widen(v) => format!("widen %{}", v.0),
                        InstructionKind::Unary { op, value } => {
                            format!("{op:?} %{}", value.0).to_lowercase()
                        }
                        InstructionKind::Binary { op, left, right } => {
                            format!("{op:?} %{}, %{}", left.0, right.0).to_lowercase()
                        }
                        InstructionKind::Call {
                            function,
                            arguments,
                        } => {
                            let mut text = format!("call #{}(", function.0);
                            for (i, arg) in arguments.iter().enumerate() {
                                if i > 0 {
                                    text.push_str(", ");
                                }
                                write!(text, "%{}", arg.0)?;
                            }
                            text.push(')');
                            text
                        }
                    };
                    writeln!(
                        f,
                        "{text} // scope {} {}..{}",
                        instruction.scope, instruction.span.start, instruction.span.end
                    )?;
                }
                if let Some(term) = &block.terminator {
                    let text = match term.kind {
                        TerminatorKind::EnumSwitch {
                            selection,
                            ref targets,
                        } => format!("enum.switch %{}, {:?}", selection.0, targets),
                        TerminatorKind::Return(Some(v)) => format!("return %{}", v.0),
                        TerminatorKind::Return(None) => "return unit".into(),
                        TerminatorKind::Jump(b) => format!("jump bb{}", b.0),
                        TerminatorKind::Branch {
                            condition,
                            then_block,
                            else_block,
                        } => format!(
                            "branch %{}, bb{}, bb{}",
                            condition.0, then_block.0, else_block.0
                        ),
                    };
                    writeln!(
                        f,
                        "    {text} // scope {} {}..{}",
                        term.scope, term.span.start, term.span.end
                    )?;
                } else {
                    writeln!(f, "    <missing terminator>")?;
                }
            }
            writeln!(f, "}}")?;
        }
        Ok(())
    }
}
